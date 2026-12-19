//! Exact-port linking for the live monitor and receiver diagnostics.
use super::common::{
    CaptureData, CaptureMode, STOP_NONE, STOP_SOURCE_GONE, STOP_STREAM_ERROR, pipewire_unavailable,
};
use super::common::{SharedControl, event_capacity, finish_capture};
use super::filter_capture::with_filter;
#[cfg(feature = "gui")]
use crate::CapturedEvent;
use crate::{
    AppError, CaptureFile,
    backend::{CaptureRequest, CaptureTermination, MidiSource},
    diagnostics::Cycle,
};
use pipewire as pw;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const REFRESH: Duration = Duration::from_millis(100);

#[cfg(feature = "gui")]
pub(crate) fn monitor(
    source: Option<MidiSource>,
    stop: &AtomicBool,
    mut refresh: impl FnMut(&mut rtrb::Consumer<Option<CapturedEvent>>) -> Result<(), AppError>,
) -> Result<(), AppError> {
    let (sender, mut receiver) = rtrb::RingBuffer::new(4096);
    let data = CaptureData::new(
        CaptureMode::Monitor {
            sender,
            clock: None,
        },
        4096,
    );
    let (_, control) = linked(data, "midijitter-monitor", source, stop, || {
        refresh(&mut receiver)
    })?;
    if control.stop_reason() == STOP_NONE {
        Ok(())
    } else {
        super::common::check_stop(&control)
    }
}

pub(crate) fn diagnose(
    request: &CaptureRequest,
    stop: &AtomicBool,
) -> Result<(CaptureFile, Vec<Cycle>), AppError> {
    let CaptureTermination::DurationSeconds(seconds) = request.termination else {
        return Err(AppError::InvalidCapture(
            "diagnostics require a duration".into(),
        ));
    };
    let mut data = CaptureData::new(
        CaptureMode::Record(request.termination.clone()),
        event_capacity(&request.termination)?,
    );
    // At most 2,000 callbacks/s on average. Never grow this buffer in process().
    data.cycles = Some(Vec::with_capacity((seconds as usize + 1) * 2000));
    let deadline = Instant::now() + Duration::from_secs(seconds + 6);
    let (mut data, control) = linked(
        data,
        "midijitter-diagnose",
        Some(request.source.clone()),
        stop,
        || {
            if Instant::now() >= deadline {
                return Err(AppError::PipeWireNegotiationFailed {
                    detail: "timed out waiting for graph cycles".into(),
                });
            }
            Ok(())
        },
    )?;
    let capture = finish_capture(&mut data, &control, stop.load(Ordering::Acquire), request)?;
    Ok((capture, data.cycles.take().unwrap_or_default()))
}

fn linked(
    data: CaptureData,
    name: &str,
    source: Option<MidiSource>,
    stop: &AtomicBool,
    mut refresh: impl FnMut() -> Result<(), AppError>,
) -> Result<(Box<CaptureData>, Arc<SharedControl>), AppError> {
    with_filter(data, name, None, |main_loop, core, control, filter| {
        let errors = control.clone();
        let version = control.clone();
        let _errors = core
            .add_listener_local()
            .info(move |info| {
                let _ = version.server_version.set(info.version().to_owned());
            })
            .error(move |_, _, _, message| {
                errors.set_error(message.to_owned());
                errors.request_stop(STOP_STREAM_ERROR);
            })
            .register();

        // Ports can be announced before the filter knows its global node id.
        // Resolve the exact output port, including its serial if available.
        let registry = core.get_registry_rc().map_err(pipewire_unavailable)?;
        let inputs = Rc::new(RefCell::new(HashMap::new()));
        let present = Rc::new(Cell::new(false));
        let _ports = source.as_ref().map(|source| {
            let source = source.clone();
            let output = source.port_id;
            let removed = control.clone();
            let ports = inputs.clone();
            let old_ports = inputs.clone();
            let found = present.clone();
            registry
                .add_listener_local()
                .global(move |global| {
                    if global.type_ != pw::types::ObjectType::Port {
                        return;
                    }
                    let Some(props) = global.props else { return };
                    let Some(node) = props.get("node.id").and_then(|id| id.parse::<u32>().ok())
                    else {
                        return;
                    };
                    if global.id == output
                        && node == source.node_id
                        && props.get("object.serial") == source.object_serial.as_deref()
                        && props.get("port.direction") == Some("out")
                    {
                        found.set(true);
                    }
                    if props.get("port.direction") == Some("in")
                        && props.get("port.name") == Some("input_1")
                    {
                        ports.borrow_mut().insert(node, global.id);
                    }
                })
                .global_remove(move |id| {
                    if id == output {
                        removed.request_stop(STOP_SOURCE_GONE);
                    }
                    old_ports.borrow_mut().retain(|_, port| *port != id);
                })
                .register()
        });

        let started = Instant::now();
        let mut updated = started;
        // The non-lingering link proxy lives exactly as long as this session.
        let mut link = None;
        while !stop.load(Ordering::Acquire) && control.stop_reason() == STOP_NONE {
            let rc = main_loop
                .loop_()
                .iterate(pw::loop_::Timeout::Finite(Duration::from_millis(25)));
            if rc < 0 && rc != -libc::EINTR {
                return Err(AppError::PipeWireUnavailable {
                    detail: std::io::Error::from_raw_os_error(-rc).to_string(),
                });
            }
            if let Some(source) = &source {
                if link.is_none() && present.get() {
                    // SAFETY: with_filter owns this filter throughout the driver call.
                    let node = unsafe { pw::sys::pw_filter_get_node_id(filter) };
                    if let Some(port) = inputs.borrow().get(&node) {
                        link = Some(
                            core.create_object::<pw::link::Link>(
                                "link-factory",
                                &pw::properties::properties! {
                                    "link.output.node" => source.node_id.to_string(),
                                    "link.output.port" => source.port_id.to_string(),
                                    "link.input.node" => node.to_string(),
                                    "link.input.port" => port.to_string()
                                },
                            )
                            .map_err(pipewire_unavailable)?,
                        );
                    }
                }
                if !control.is_streamed() && started.elapsed() > Duration::from_secs(5) {
                    let detail =
                        "Could not link the selected port. Refresh sources or try manual routing.";
                    return Err(AppError::PipeWireNegotiationFailed {
                        detail: detail.into(),
                    });
                }
            }
            if updated.elapsed() >= REFRESH {
                refresh()?;
                updated = Instant::now();
            }
        }
        Ok(())
    })
}
