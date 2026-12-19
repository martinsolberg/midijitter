use crate::{AnalysisOptions, AppError, CaptureFile, ExclusionCounts, SourceMetadata, analyze};
use serde::Serialize;

#[derive(Serialize)]
pub(super) struct Tail {
    pub median_ms: f64,
    pub p99_ms: f64,
    pub p999_ms: f64,
    pub p9999_ms: f64,
    pub peak_ms: f64,
}

impl Tail {
    // Use the same nearest-rank convention as the jitter summaries.
    pub fn new(mut values: Vec<f64>) -> Self {
        values.sort_by(f64::total_cmp);
        let at = |p: f64| values[((values.len() - 1) as f64 * p).round() as usize];
        Self {
            median_ms: at(0.5),
            p99_ms: at(0.99),
            p999_ms: at(0.999),
            p9999_ms: at(0.9999),
            peak_ms: at(1.0),
        }
    }
}

#[derive(Serialize)]
struct Threshold {
    above_ms: f64,
    clocks: usize,
    per_minute: f64,
}

#[derive(Serialize)]
struct Spike {
    sequence: u64,
    timestamp_ns: i128,
    phase_ms: f64,
    #[serde(flatten)]
    observation: Option<Observation>,
}

#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum Observation {
    Alsa {
        observed_raw_ns: i128,
        read_minus_kernel_ms: f64,
    },
    Graph {
        observed_raw_ns: i128,
        cycle_index: usize,
        callback_minus_driver_ms: Option<f64>,
        previous_callback_minus_driver_ms: Option<f64>,
        event_offset: u32,
    },
}

#[derive(Serialize)]
pub(super) struct Report {
    backend: String,
    source: SourceMetadata,
    timestamp_method: String,
    bpm: f64,
    clocks: usize,
    span_s: f64,
    exclusions: ExclusionCounts,
    phase_rms_ms: f64,
    absolute_phase: Tail,
    absolute_period_error: Tail,
    thresholds: Vec<Threshold>,
    history: Vec<Spike>,
}

pub(super) fn validate(mut thresholds: Vec<f64>) -> Result<Vec<f64>, AppError> {
    if thresholds.is_empty() || thresholds.iter().any(|t| !t.is_finite() || *t <= 0.0) {
        return Err(AppError::InvalidCapture(
            "thresholds must be finite, positive milliseconds".into(),
        ));
    }
    thresholds.sort_by(f64::total_cmp);
    thresholds.dedup();
    Ok(thresholds)
}

pub(super) fn report(
    capture: &CaptureFile,
    opts: AnalysisOptions,
    thresholds: &[f64],
    observation: impl Fn(u64) -> Option<Observation>,
) -> Result<Report, AppError> {
    let fit = analyze(capture, opts)?;
    let live = &fit.rows[fit.startup.transient_events..];
    let span_s = (live.last().unwrap().timestamp_ns - live[0].timestamp_ns) as f64 / 1e9;
    if span_s <= 0.0 {
        return Err(AppError::InvalidCapture("empty analysis window".into()));
    }
    let phase: Vec<_> = live.iter().map(|r| r.phase_error_ns.abs() / 1e6).collect();
    let period: Vec<_> = live
        .windows(2)
        .map(|p| {
            ((p[1].timestamp_ns - p[0].timestamp_ns) as f64 - fit.fitted_period_ns).abs() / 1e6
        })
        .collect();
    let history = live
        .iter()
        .zip(&phase)
        .filter(|(_, ms)| **ms > thresholds[0])
        .map(|(row, _)| Spike {
            sequence: row.sequence,
            timestamp_ns: row.timestamp_ns,
            phase_ms: row.phase_error_ns / 1e6,
            observation: observation(row.sequence),
        })
        .collect();
    let thresholds = thresholds
        .iter()
        .map(|&above_ms| {
            let clocks = phase.iter().filter(|ms| **ms > above_ms).count();
            Threshold {
                above_ms,
                clocks,
                per_minute: clocks as f64 * 60.0 / span_s,
            }
        })
        .collect();
    Ok(Report {
        backend: capture.backend.clone(),
        source: capture.source.clone(),
        timestamp_method: capture.timestamp_method.clone(),
        bpm: fit.measured_bpm,
        clocks: live.len(),
        span_s,
        exclusions: fit.exclusions,
        phase_rms_ms: fit.raw_phase.rms_ns / 1e6,
        absolute_phase: Tail::new(phase),
        absolute_period_error: Tail::new(period),
        thresholds,
        history,
    })
}

impl Report {
    pub fn print(&self) {
        println!(
            "{}  {} clocks  {:.2} BPM  phase P99.9 {:.3} ms  peak {:.3} ms",
            self.backend,
            self.clocks,
            self.bpm,
            self.absolute_phase.p999_ms,
            self.absolute_phase.peak_ms
        );
        for t in &self.thresholds {
            println!(
                "  > {} ms   {} clocks ({:.2}/min)",
                t.above_ms, t.clocks, t.per_minute
            );
        }
    }
}
