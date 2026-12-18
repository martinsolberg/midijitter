use crate::analysis::analyze_events;
use crate::backend::pipewire::timing::relative_ns;
use crate::{AnalysisOptions, AnalysisResult, AppError, CapturedEvent, TimestampMetadata};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const MAX_CLOCKS: usize = 4096;
const IDLE: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(super) enum Reading {
    #[default]
    Waiting,
    Acquiring,
    Silent,
    Live(Box<AnalysisResult>),
    Error(String),
}

#[derive(Default)]
pub(super) struct Window {
    events: VecDeque<CapturedEvent>,
    origin: Option<i64>,
    last_arrival: Option<Instant>,
    locked: bool,
    sequence: u64,
}

impl Window {
    /// Wall time is only used for the idle indicator. All measurements use
    /// the sample position (including the MIDI control's intra-cycle offset).
    pub fn push(
        &mut self,
        mut event: CapturedEvent,
        now: Instant,
        seconds: u32,
    ) -> Result<(), AppError> {
        let TimestampMetadata::PipeWire(stamp) = &event.timestamp_metadata else {
            return Err(AppError::InvalidCapture("expected graph timestamps".into()));
        };
        let origin = *self.origin.get_or_insert(stamp.event_position);
        let ns = relative_ns(
            stamp.event_position,
            origin,
            stamp.rate_num,
            stamp.rate_denom,
        )?;
        if self
            .events
            .back()
            .is_some_and(|last| (ns - last.timestamp_ns).abs() >= IDLE.as_nanos() as i128)
        {
            *self = Self::default();
            self.origin = Some(stamp.event_position);
            event.timestamp_ns = 0;
        } else {
            event.timestamp_ns = ns;
        }
        event.sequence = self.sequence;
        self.sequence += 1;
        self.last_arrival = Some(now);
        let cutoff = event.timestamp_ns - i128::from(seconds) * 1_000_000_000;
        while self
            .events
            .front()
            .is_some_and(|old| old.timestamp_ns < cutoff)
        {
            self.events.pop_front();
        }
        if self.events.len() == MAX_CLOCKS {
            return Err(AppError::CaptureOverflow);
        }
        self.events.push_back(event);
        Ok(())
    }

    pub fn reading(&mut self, now: Instant) -> Reading {
        let Some(last) = self.last_arrival else {
            return Reading::Waiting;
        };
        if now.duration_since(last) >= IDLE {
            self.events.clear();
            self.locked = false;
            self.origin = None;
            return Reading::Silent;
        }
        // Confirm startup once per continuous run. Reapplying startup to
        // every sliding window would hide anomalies at its left edge.
        let cadence = if self.locked { 0 } else { 8 };
        match analyze_events(
            self.events.make_contiguous(),
            AnalysisOptions::default(),
            cadence,
        ) {
            Ok(result) => {
                self.locked = true;
                self.events.drain(..result.startup.transient_events);
                Reading::Live(Box::new(result))
            }
            Err(_) => Reading::Acquiring,
        }
    }
}
