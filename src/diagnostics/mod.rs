//! The backend clocks stay native. Only application observations share an epoch.
mod spikes;
#[cfg(test)]
mod tests;

use crate::backend::{
    CaptureBackend, CaptureRequest, CaptureTermination, alsa, pipewire as pw, select_source,
};
use crate::{AnalysisOptions, AppError, CaptureFile, MidiEvent, TimestampMetadata};
use serde::Serialize;
use serde_json::{Value, json};
use std::fs;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Serialize)]
#[cfg_attr(test, derive(Default))]
pub(crate) struct Cycle {
    first_event_index: usize,
    clock_id: u32,
    position: u64,
    quantum: u64,
    rate_num: u32,
    rate_denom: u32,
    flags: u32,
    driver_mono_ns: u64,
    next_mono_ns: u64,
    observed_mono_ns: u64,
    observed_raw_ns: u64,
    sample_span_ns: u64,
}

fn now(clock: libc::clockid_t) -> Option<u64> {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: t is writable for the call and only read after success.
    if unsafe { libc::clock_gettime(clock, &mut t) } != 0 {
        return None;
    }
    Some(t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64)
}

impl Cycle {
    fn offset_ms(&self) -> Option<f64> {
        (self.driver_mono_ns != 0).then(|| {
            (i128::from(self.observed_mono_ns) - i128::from(self.driver_mono_ns)) as f64 / 1e6
        })
    }

    // Bracket MONOTONIC to expose preemption during the clock comparison.
    pub(crate) fn sample(clock: &pipewire::spa::sys::spa_io_clock, index: usize) -> Option<Self> {
        let before = now(libc::CLOCK_MONOTONIC_RAW)?;
        let mono = now(libc::CLOCK_MONOTONIC)?;
        let after = now(libc::CLOCK_MONOTONIC_RAW)?;
        Some(Self {
            first_event_index: index,
            clock_id: clock.id,
            position: clock.position,
            quantum: clock.duration,
            rate_num: clock.rate.num,
            rate_denom: clock.rate.denom,
            flags: clock.flags,
            driver_mono_ns: clock.nsec,
            next_mono_ns: clock.next_nsec,
            observed_mono_ns: mono,
            observed_raw_ns: before.midpoint(after),
            sample_span_ns: after.checked_sub(before)?,
        })
    }
}

#[derive(Serialize)]
struct Trace {
    alsa_observed_raw_ns: Vec<i128>,
    pipewire_cycles: Vec<Cycle>,
}

impl Trace {
    // Empty cycles can repeat the first-event index. The last such cycle
    // owns the event, including when a buffer contains several messages.
    fn cycle_for(&self, sequence: u64) -> usize {
        self.pipewire_cycles
            .partition_point(|c| c.first_event_index <= sequence as usize)
            - 1
    }
}

pub(crate) fn replay(path: &Path, settle_ns: i128, thresholds: Vec<f64>) -> Result<(), AppError> {
    let thresholds = spikes::validate(thresholds)?;
    let capture = CaptureFile::read_from_file(path)?;
    let options = AnalysisOptions {
        settle_ns,
        startup_cadence: Some(8),
        ..Default::default()
    };
    let report = spikes::report(&capture, options, &thresholds, |_| None)?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

fn file_error(path: &Path, error: std::io::Error) -> AppError {
    AppError::FileWrite {
        path: path.display().to_string(),
        message: error.to_string(),
    }
}

fn save(path: &Path, value: &impl Serialize) -> Result<(), AppError> {
    let mut stream = BufWriter::new(fs::File::create_new(path).map_err(|e| file_error(path, e))?);
    serde_json::to_writer(&mut stream, value)?;
    stream.flush().map_err(|e| file_error(path, e))
}

fn system() -> Value {
    let read = |path: &str| fs::read_to_string(path).ok().map(|s| s.trim().to_owned());
    // SAFETY: the linked PipeWire library returns a static version string.
    let version = unsafe { std::ffi::CStr::from_ptr(pipewire::sys::pw_get_library_version()) }
        .to_string_lossy();
    json!({
        "os": std::env::consts::OS,
        "kernel": read("/proc/sys/kernel/osrelease"),
        "pipewire_library": version,
        "alsa": read("/proc/asound/version"),
        "cpu0_governor":read("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor"),
        "midijitter":env!("CARGO_PKG_VERSION"),
        "started_unix_ms":std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok().map(|d|d.as_millis()),
    })
}

pub(crate) fn run(
    alsa_name: &str,
    pw_name: &str,
    duration: u64,
    warmup: u64,
    dir: &Path,
    thresholds: Vec<f64>,
) -> Result<(), AppError> {
    let thresholds = spikes::validate(thresholds)?;
    let seconds = warmup + duration;
    let raw = select_source(&alsa::AlsaRawBackend.enumerate()?, alsa_name)?;
    let graph = select_source(&pw::PipeWireBackend.enumerate()?, pw_name)?;
    println!(
        "ALSA {}   PipeWire {}   {duration}s after {warmup}s warmup",
        raw.display_name, graph.display_name
    );
    // The ALSA worker has its own backstop if graph setup or processing fails.
    let raw = CaptureRequest::new(raw, CaptureTermination::DurationSeconds(seconds + 10))?;
    let graph = CaptureRequest::new(graph, CaptureTermination::DurationSeconds(seconds))?;
    let stop = Arc::new(AtomicBool::new(false));
    for signal in [signal_hook::consts::SIGINT, signal_hook::consts::SIGTERM] {
        signal_hook::flag::register(signal, stop.clone())
            .map_err(|e| AppError::SignalHandler(e.to_string()))?;
    }
    let input = alsa::capture::open(&raw)?;
    if let Some(parent) = dir.parent() {
        fs::create_dir_all(parent).map_err(|e| file_error(parent, e))?;
    }
    fs::create_dir(dir).map_err(|e| file_error(dir, e))?;
    let config = json!({
        "format_version": 1,
        "system": system(),
        "duration_s": duration,
        "warmup_s": warmup,
        "alsa": raw.source.stable_identity(),
        "pipewire": graph.source.stable_identity(),
        "thresholds_ms": thresholds
    });
    save(&dir.join("session.json"), &config)?;
    let mut observations = Vec::with_capacity(seconds as usize * 128);
    let (a, p, interrupted) = std::thread::scope(|scope| {
        let flag = &stop;
        let times = &mut observations;
        let reader = scope.spawn(move || {
            let result = alsa::capture::read_input(raw, input, flag, Some(times));
            if result.is_err() {
                flag.store(true, Ordering::Release);
            }
            result
        });
        let p = pw::diagnose(&graph, &stop);
        let interrupted = stop.swap(true, Ordering::AcqRel);
        (reader.join().expect("ALSA reader panicked"), p, interrupted)
    });
    // Retain valid single streams even if the other port was silent or failed.
    if let Ok(c) = &a {
        c.write_to_file(&dir.join("alsa.json"))?;
    }
    if let Ok((c, _)) = &p {
        c.write_to_file(&dir.join("pipewire.json"))?;
    }
    if interrupted && let Err(e) = a {
        return Err(e);
    }
    let (mut graph, cycles) = p?;
    let mut raw = a?;
    let trace = Trace {
        alsa_observed_raw_ns: observations,
        pipewire_cycles: cycles,
    };
    save(&dir.join("trace.json"), &trace)?;
    if interrupted {
        return Err(AppError::InvalidCapture(
            "interrupted session; partial captures retained".into(),
        ));
    }
    let summary = summarize(&mut raw, &mut graph, &trace, warmup, &thresholds)?;
    save(&dir.join("report.json"), &summary)?;
    println!("Saved {}", dir.display());
    Ok(())
}

fn summarize(
    raw: &mut CaptureFile,
    graph: &mut CaptureFile,
    trace: &Trace,
    warmup: u64,
    thresholds: &[f64],
) -> Result<Value, AppError> {
    let cycles = &trace.pipewire_cycles;
    let first = cycles.first().ok_or(AppError::NoClockEvents)?;
    if cycles.iter().any(|c| c.clock_id != first.clock_id) {
        return Err(AppError::InvalidCapture(
            "PipeWire graph clock changed; recordings retained".into(),
        ));
    }
    // Keep the original sequence numbers when trimming. The trace and the
    // on-disk captures still include every event before and after this window.
    let start = first.observed_raw_ns + warmup * 1_000_000_000;
    let end = cycles.last().unwrap().observed_raw_ns;
    if end <= start {
        return Err(AppError::InvalidCapture(
            "no shared observations after warmup".into(),
        ));
    }
    let window = i128::from(start)..i128::from(end);
    let alsa_time = |seq: u64| trace.alsa_observed_raw_ns[seq as usize];
    let graph_time = |seq: u64| i128::from(cycles[trace.cycle_for(seq)].observed_raw_ns);
    raw.events
        .retain(|e| window.contains(&alsa_time(e.sequence)));
    graph
        .events
        .retain(|e| window.contains(&graph_time(e.sequence)));
    for capture in [&*raw, &*graph] {
        if !capture.events.iter().any(|e| e.event == MidiEvent::Clock) {
            return Err(AppError::InvalidCapture(format!(
                "{} had no clocks in the shared window",
                capture.backend
            )));
        }
    }
    let a = spikes::report(raw, AnalysisOptions::default(), thresholds, |seq| {
        let event = &raw.events[raw.events.binary_search_by_key(&seq, |e| e.sequence).ok()?];
        let TimestampMetadata::Alsa(t) = &event.timestamp_metadata else {
            return None;
        };
        Some(spikes::Observation::Alsa {
            observed_raw_ns: alsa_time(seq),
            read_minus_kernel_ms: (alsa_time(seq) - t.absolute_ns) as f64 / 1e6,
        })
    })?;
    let p = spikes::report(graph, AnalysisOptions::default(), thresholds, |seq| {
        let event = &graph.events[graph
            .events
            .binary_search_by_key(&seq, |e| e.sequence)
            .ok()?];
        let TimestampMetadata::PipeWire(t) = &event.timestamp_metadata else {
            return None;
        };
        let i = trace.cycle_for(seq);
        Some(spikes::Observation::Graph {
            observed_raw_ns: graph_time(seq),
            cycle_index: i,
            callback_minus_driver_ms: cycles[i].offset_ms(),
            previous_callback_minus_driver_ms: i
                .checked_sub(1)
                .and_then(|prev| cycles[prev].offset_ms()),
            event_offset: t.event_offset,
        })
    })?;
    let delays: Vec<_> = raw
        .events
        .iter()
        .filter_map(|e| {
            let TimestampMetadata::Alsa(t) = &e.timestamp_metadata else {
                return None;
            };
            (e.event == MidiEvent::Clock)
                .then(|| (alsa_time(e.sequence) - t.absolute_ns) as f64 / 1e6)
        })
        .collect();
    let live = &cycles[cycles.partition_point(|c| c.observed_raw_ns < start)..cycles.len() - 1];
    let offsets: Vec<_> = live.iter().filter_map(Cycle::offset_ms).collect();
    let gaps = live
        .windows(2)
        .filter(|p| p[0].position.checked_add(p[0].quantum) != Some(p[1].position))
        .count();
    a.print();
    p.print();
    println!(
        "Graph {:.0} Hz / {} frames   position discontinuities {gaps}",
        first.rate_denom as f64 / first.rate_num as f64,
        first.quantum
    );
    let late = live
        .iter()
        .filter(|c| c.next_mono_ns != 0 && c.observed_mono_ns > c.next_mono_ns)
        .count();
    Ok(json!({
        "start_raw_ns": start,
        "end_raw_ns": end,
        "alsa": a,
        "pipewire": p,
        "alsa_read_minus_kernel": spikes::Tail::new(delays),
        "graph": {
            "rate_num": first.rate_num,
            "rate_denom": first.rate_denom,
            "quantum": first.quantum,
            "cycles": live.len(),
            "position_discontinuities": gaps,
            "callback_minus_driver": (!offsets.is_empty()).then(|| spikes::Tail::new(offsets)),
            "past_next_wakeup": late
        }
    }))
}
