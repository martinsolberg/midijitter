use super::*;
use crate::AlsaTimestamp;
use crate::simulate::{SimulateConfig, generate};

fn fixture() -> (CaptureFile, CaptureFile, Trace) {
    let mut graph = generate(SimulateConfig {
        bpm: 125.0,
        duration_s: 3,
        jitter_std_ns: 0.0,
        periodic_jitter_ns: 0.0,
        periodic_hz: 1.0,
        missing_rate: 0.0,
        duplicate_rate: 0.0,
        drift_per_second: 0.0,
        seed: 1,
    })
    .unwrap();
    graph.backend = "pipewire".into();
    let mut raw = graph.clone();
    raw.backend = "alsa-raw".into();
    let mut times = vec![];
    for e in &mut raw.events {
        let absolute_ns = 9_000_000_000 + e.timestamp_ns;
        times.push(absolute_ns + 100_000);
        e.timestamp_metadata = TimestampMetadata::Alsa(AlsaTimestamp {
            absolute_ns,
            clock: "monotonic-raw".into(),
            timestamped_read: true,
        });
    }
    // Every other callback has no MIDI. MONOTONIC and RAW have different epochs.
    let cycles = (0..=300_u64)
        .map(|i| {
            let driver = 14_000_000_000 + i * 10_000_000;
            Cycle {
                first_event_index: i.div_ceil(2) as usize,
                position: i * 480,
                quantum: 480,
                rate_num: 1,
                rate_denom: 48000,
                driver_mono_ns: driver,
                next_mono_ns: driver + 10_000_000,
                observed_mono_ns: driver + 200_000,
                observed_raw_ns: driver - 5_000_000_000,
                ..Default::default()
            }
        })
        .collect();
    (
        raw,
        graph,
        Trace {
            alsa_observed_raw_ns: times,
            pipewire_cycles: cycles,
        },
    )
}

#[test]
fn common_window_preserves_native_phase_and_correlates_callback_times() {
    let (mut raw, mut pw, mut trace) = fixture();
    pw.events[20].timestamp_ns += 3_000_000; // warmup
    pw.events[75].timestamp_ns -= 1_500_000;
    trace.pipewire_cycles[150].observed_mono_ns += 1_000_000;
    trace.pipewire_cycles[150].observed_raw_ns += 1_000_000;
    // A delayed read with no backend spike.
    trace.alsa_observed_raw_ns[75] += 2_000_000;
    let report = summarize(&mut raw, &mut pw, &trace, 1, &[0.5, 1., 2.]).unwrap();
    assert_eq!(report["alsa"]["clocks"], 100);
    assert_eq!(report["pipewire"]["clocks"], 100);
    assert_eq!(report["alsa"]["history"], json!([]));
    assert_eq!(report["alsa_read_minus_kernel"]["peak_ms"], 2.1);
    let p = &report["pipewire"];
    assert_eq!(p["history"].as_array().unwrap().len(), 1);
    let spike = &p["history"][0];
    assert_eq!(spike["sequence"], 75);
    assert_eq!(spike["cycle_index"], 150);
    assert_eq!(spike["observed_raw_ns"], 10_501_000_000u64);
    assert_eq!(spike["callback_minus_driver_ms"], 1.2);
    assert_eq!(spike["previous_callback_minus_driver_ms"], 0.2);
    assert!(spike["phase_ms"].as_f64().unwrap() < -1.4);
    assert_eq!(p["thresholds"][1]["clocks"], 1);
    assert_eq!(p["thresholds"][2]["clocks"], 0);
    assert_eq!(p["thresholds"][0]["per_minute"], 60.0 / 1.98);
    assert_eq!(
        p["absolute_phase"]["p9999_ms"],
        p["absolute_phase"]["peak_ms"]
    );
    assert_eq!(report["graph"]["cycles"], 200);
    assert_eq!(report["graph"]["position_discontinuities"], 0);
}

#[test]
fn cycle_lookup_handles_batches_and_empty_buffers() {
    let (_, _, mut trace) = fixture();
    trace.pipewire_cycles[1].first_event_index = 0;
    trace.pipewire_cycles[2].first_event_index = 0;
    assert_eq!(trace.cycle_for(0), 2);
    assert_eq!(trace.cycle_for(1), 2);
    assert_eq!(trace.cycle_for(2), 4);
}

#[test]
fn rejects_clock_changes_and_silence() {
    let (mut raw, mut pw, mut trace) = fixture();
    trace.pipewire_cycles[100].clock_id = 1;
    assert!(summarize(&mut raw, &mut pw, &trace, 1, &[1.]).is_err());
    trace.pipewire_cycles[100].clock_id = 0;
    raw.events.clear();
    assert!(summarize(&mut raw, &mut pw, &trace, 1, &[1.]).is_err());
}

#[test]
fn rawmidi_discards_a_startup_burst_by_default() {
    let (mut raw, _, _) = fixture();
    for e in &mut raw.events[..12] {
        e.timestamp_ns = i128::from(e.sequence) * 100;
    }
    let analysis = crate::analyze(&raw, AnalysisOptions::default()).unwrap();
    assert_eq!(analysis.startup.transient_events, 12);
    assert_eq!(analysis.startup.cadence_confirmation, 8);
}

#[test]
fn thresholds_must_be_positive_finite_and_are_deduplicated() {
    for value in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(spikes::validate(vec![value]).is_err());
    }
    assert_eq!(spikes::validate(vec![2., 0.5, 2.]).unwrap(), [0.5, 2.]);
}
