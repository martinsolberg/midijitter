mod ui;
mod window;

use crate::backend::{CaptureBackend, MidiSource, alsa, pipewire};
use crate::simulate::{SimulateConfig, generate};
use crate::{AppError, CapturedEvent, TimestampMetadata};
use eframe::egui;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use window::{Reading, Window};

#[derive(Clone, PartialEq)]
enum Input {
    Port(MidiSource),
    Manual,
    Demo,
}

impl Input {
    fn label(&self) -> String {
        match self {
            Self::Demo => "Demo clock  ·  120 BPM".into(),
            Self::Manual => "Manual routing  ·  PipeWire".into(),
            Self::Port(port) => match &port.alsa_device {
                Some(id) => format!("ALSA RawMIDI  ·  {id}  ·  {}", port.display_name),
                None => format!(
                    "PipeWire  ·  {}  ·  port {}",
                    port.display_name, port.port_id
                ),
            },
        }
    }
}

type Latest = Arc<Mutex<Arc<Reading>>>;

struct Session {
    latest: Latest,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Session {
    fn start(input: Input, seconds: u32) -> Self {
        let latest = Latest::default();
        let stop = Arc::new(AtomicBool::new(false));
        let output = latest.clone();
        let cancel = stop.clone();
        let worker = thread::spawn(move || {
            let mut window = Window::default();
            let publish = |reading| *output.lock().unwrap() = Arc::new(reading);
            let result = if input == Input::Demo {
                demo(&cancel, seconds, publish)
            } else if let Input::Port(MidiSource {
                alsa_device: Some(device),
                ..
            }) = &input
            {
                alsa::monitor(device, &cancel, |events| {
                    let now = Instant::now();
                    for event in events.drain(..) {
                        window.push(event, now, seconds)?;
                    }
                    publish(window.reading(now));
                    Ok(())
                })
            } else {
                let source = match input {
                    Input::Port(source) => Some(source),
                    _ => None,
                };
                pipewire::monitor(source, &cancel, |receiver| {
                    let now = Instant::now();
                    while let Ok(message) = receiver.pop() {
                        match message {
                            None => window = Window::default(),
                            Some(event) => window.push(event, now, seconds)?,
                        }
                    }
                    publish(window.reading(now));
                    Ok(())
                })
            };
            if let Err(error) = result {
                let message = match error {
                    AppError::AlsaTimestampUnsupported => {
                        "This device does not support kernel timestamps. Choose another input."
                            .into()
                    }
                    AppError::AlsaBusy { .. } => format!(
                        "{error}. Another client may own this port. Try its PipeWire input."
                    ),
                    _ => error.to_string(),
                };
                publish(Reading::Error(message));
            }
        });
        Self {
            latest,
            stop,
            worker: Some(worker),
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn demo_events() -> Result<Vec<CapturedEvent>, AppError> {
    let mut events = generate(SimulateConfig {
        bpm: 120.0,
        duration_s: 60,
        jitter_std_ns: 180_000.0,
        periodic_jitter_ns: 360_000.0,
        periodic_hz: 0.75,
        missing_rate: 0.0,
        duplicate_rate: 0.0,
        drift_per_second: 0.0,
        seed: 42,
    })?
    .events;
    // Displace an existing clock by 5 ms every ten seconds at 48 kHz.
    // The next clock remains on schedule, illustrating both populations.
    for event in events.iter_mut().skip(120).step_by(480) {
        if let TimestampMetadata::PipeWire(stamp) = &mut event.timestamp_metadata {
            stamp.event_position += 240;
            stamp.cycle_position += 240;
            event.timestamp_ns += 5_000_000;
        }
    }
    Ok(events)
}

fn demo(stop: &AtomicBool, seconds: u32, publish: impl Fn(Reading)) -> Result<(), AppError> {
    let events = demo_events()?;
    let mut window = Window::default();
    let started = Instant::now();
    let mut tick = 0_u64;
    while !stop.load(Ordering::Acquire) {
        let now = Instant::now();
        let due = (now.duration_since(started).as_secs_f64() * 48.0) as u64;
        // Replay the simulated graph in real time. Scheduling never changes the timestamps.
        for n in tick.max(due.saturating_sub(48 * u64::from(seconds)))..=due {
            let mut event = events[(n % events.len() as u64) as usize].clone();
            if let TimestampMetadata::PipeWire(stamp) = &mut event.timestamp_metadata {
                let offset = (n / events.len() as u64) as i64 * 60 * 48_000;
                stamp.cycle_position += offset;
                stamp.event_position += offset;
            }
            window.push(event, now, seconds)?;
        }
        tick = due + 1;
        publish(window.reading(now));
        thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

struct Monitor {
    ports: Vec<MidiSource>,
    input: Input,
    seconds: u32,
    session: Option<Session>,
    reading: Arc<Reading>,
    period: bool,
    raw: bool,
    discovery_error: Option<String>,
}

impl Monitor {
    fn new(demo: bool) -> Self {
        let mut monitor = Self {
            ports: Vec::new(),
            input: Input::Manual,
            seconds: 5,
            session: None,
            reading: Arc::default(),
            period: false,
            raw: true,
            discovery_error: None,
        };
        if demo {
            monitor.input = Input::Demo;
            monitor.start();
        } else {
            monitor.refresh();
        }
        monitor
    }

    fn refresh(&mut self) {
        self.ports.clear();
        let mut errors = Vec::new();
        for result in [
            pipewire::PipeWireBackend.enumerate(),
            alsa::AlsaRawBackend.enumerate(),
        ] {
            match result {
                Ok(ports) => self.ports.extend(ports),
                Err(error) => errors.push(error.to_string()),
            }
        }
        self.discovery_error = (!errors.is_empty()).then(|| errors.join(" · "));
        if let Input::Port(selected) = &self.input
            && !self.ports.contains(selected)
        {
            self.input = Input::Manual;
        }
    }

    fn start(&mut self) {
        self.reading = Arc::default();
        self.session = Some(Session::start(self.input.clone(), self.seconds));
    }
}

impl eframe::App for Monitor {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if let Some(session) = &self.session {
            self.reading = session.latest.lock().unwrap().clone();
            if matches!(*self.reading, Reading::Error(_)) {
                self.session = None;
            }
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        self.show(ctx);
    }
}

pub(crate) fn run(demo: bool) -> Result<(), AppError> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([940.0, 570.0])
            .with_min_inner_size([740.0, 460.0]),
        ..Default::default()
    };
    eframe::run_native(
        "midijitter  ·  MIDI Clock monitor",
        options,
        Box::new(move |_cc| Ok(Box::new(Monitor::new(demo)))),
    )
    .map_err(|err| AppError::Monitor(err.to_string()))
}

#[cfg(test)]
mod tests;
