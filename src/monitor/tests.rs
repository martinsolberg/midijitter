use super::*;

fn sample(n: i64) -> CapturedEvent {
    CapturedEvent {
        sequence: 0,
        timestamp_ns: 0,
        event: crate::MidiEvent::Clock,
        timestamp_metadata: TimestampMetadata::PipeWire(crate::PipeWireTimestamp {
            cycle_position: n * 1000,
            event_offset: 15,
            event_position: n * 1000 + 15,
            rate_num: 1,
            rate_denom: 48000,
            quantum: 128,
        }),
    }
}

#[test]
fn startup_sliding_window_and_silence() {
    let mut window = Window::default();
    let now = Instant::now();
    assert!(matches!(window.reading(now), Reading::Waiting));
    for n in 0..8 {
        window.push(sample(n), now, 5).unwrap();
    }
    assert!(matches!(window.reading(now), Reading::Acquiring));
    for n in 8..10000 {
        window.push(sample(n), now, 5).unwrap();
    }
    let Reading::Live(r) = window.reading(now) else {
        panic!("no fit")
    };
    assert_eq!(r.rows.len(), 241);
    assert_eq!(r.rows[0].sequence, 9759);
    assert!((r.measured_bpm - 120.).abs() < 1e-5);
    assert!(r.phase.rms_ns < 1.);
    let later = now + Duration::from_secs(1);
    assert!(matches!(window.reading(later), Reading::Silent));
    window.push(sample(11000), later, 5).unwrap();
    assert!(matches!(window.reading(later), Reading::Acquiring));
    for n in 11001..11010 {
        window.push(sample(n), later, 5).unwrap();
    }
    let Reading::Live(r) = window.reading(later) else {
        panic!("no fit")
    };
    assert_eq!(r.exclusions.inferred_missing_ticks, 0);
    assert_eq!(r.rows.len(), 10);
}

#[test]
fn graph_gap_starts_a_fresh_fit_even_with_batched_delivery() {
    let now = Instant::now();
    let mut window = Window::default();
    for n in (0..20).chain(200..220) {
        window.push(sample(n), now, 5).unwrap();
    }
    let Reading::Live(r) = window.reading(now) else {
        panic!("no fit")
    };
    assert_eq!(r.rows.len(), 20);
    assert_eq!(r.exclusions.inferred_missing_ticks, 0);
}

#[test]
fn live_fit_matches_offline_analysis_with_dropped_and_duplicate_clocks() {
    let now = Instant::now();
    let mut window = Window::default();
    let mut capture = generate(SimulateConfig {
        bpm: 120.,
        duration_s: 3,
        jitter_std_ns: 100000.,
        periodic_jitter_ns: 0.,
        periodic_hz: 0.,
        missing_rate: 0.,
        duplicate_rate: 0.,
        drift_per_second: 0.,
        seed: 80,
    })
    .unwrap();
    capture.backend = "pipewire".into();
    capture.events.remove(33);
    capture.events.insert(50, capture.events[49].clone());
    for (i, event) in capture.events.iter_mut().enumerate() {
        event.sequence = i as u64;
        window.push(event.clone(), now, 5).unwrap();
    }
    pipewire::timing::normalize_pipewire_event_timestamps(&mut capture.events).unwrap();
    let Reading::Live(report) = window.reading(now) else {
        panic!("no fit")
    };
    assert_eq!(report.exclusions.duplicate_events, 1);
    assert_eq!(report.exclusions.inferred_missing_ticks, 1);
    assert_eq!(
        *report,
        crate::analyze(&capture, crate::AnalysisOptions::default()).unwrap()
    );
}

#[test]
fn headless_demo_renders_both_views() {
    let mut app = Monitor::new(true);
    let now = Instant::now();
    let mut window = Window::default();
    for event in demo_events().unwrap().into_iter().take(241) {
        window.push(event, now, 5).unwrap();
    }
    app.reading = Arc::new(window.reading(now));
    assert!(matches!(app.reading.as_ref(), Reading::Live(_)));
    for (period, width, height) in [(false, 940., 570.), (true, 740., 460.)] {
        app.period = period;
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, height),
            )),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| app.show(ctx));
        assert!(!output.shapes.is_empty());
        let meshes = ctx.tessellate(output.shapes, output.pixels_per_point);
        let trace = if period { ui::BLUE } else { ui::GREEN };
        let vertices = meshes
            .iter()
            .filter_map(|mesh| match &mesh.primitive {
                egui::epaint::Primitive::Mesh(m) => Some(&m.vertices),
                _ => None,
            })
            .flatten()
            .filter(|v| v.color == trace)
            .count();
        assert!(vertices >= 240, "expected a trace in the selected color");
    }
}

#[test]
fn demo_worker_publishes_successive_snapshots_and_stops() {
    let session = Session::start(Input::Demo, 5);
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut first = None;
    loop {
        let reading = session.latest.lock().unwrap().clone();
        if let Reading::Live(r) = reading.as_ref() {
            assert!((r.measured_bpm - 120.).abs() < 1.);
            if r.rows.last().unwrap().sequence
                > *first.get_or_insert(r.rows.last().unwrap().sequence)
            {
                break;
            }
        }
        assert!(Instant::now() < deadline, "demo clock did not advance");
        thread::sleep(Duration::from_millis(20));
    }
    let latest = session.latest.clone();
    drop(session);
    assert_eq!(Arc::strong_count(&latest), 1);
}
