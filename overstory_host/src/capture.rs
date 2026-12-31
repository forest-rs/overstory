// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Maps each host's normalized nanosecond clock into one process capture clock.

use core::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;

use footfall_core::{ContextHandle, FrameStream, ScopeDesc, ScopeGuard};
use frameclock::{ActiveFrame, FrameOpportunity, FrameTimingSummary, HostTime, time::Timebase};
use frameclock_footfall::Recorder;
use web_time::Instant;

pub(crate) static SET_NOW: ScopeDesc = ScopeDesc::new("overstory.set_now");
pub(crate) static LAYOUT: ScopeDesc = ScopeDesc::new("overstory.layout");
pub(crate) static SURFACE_REFRESH: ScopeDesc = ScopeDesc::new("overstory.surface_refresh");
pub(crate) static COMPOSE: ScopeDesc = ScopeDesc::new("overstory.compose");
pub(crate) static SCALE: ScopeDesc = ScopeDesc::new("overstory.scale");

pub(crate) fn scope(desc: &'static ScopeDesc) -> ScopeGuard {
    footfall_core::scope(desc, ContextHandle::ROOT)
}

static NEXT_STREAM: AtomicU32 = AtomicU32::new(1);
static CAPTURE_START: OnceLock<Instant> = OnceLock::new();

// The unanchored recorder reads the shared epoch directly. Each window
// records its local frame times through a separately anchored recorder.
const CAPTURE_CLOCK: Recorder = Recorder::new(Timebase::NANOS);

#[derive(Debug)]
pub(crate) struct FrameCapture {
    recorder: Recorder,
    anchored: bool,
}

impl FrameCapture {
    pub(crate) fn new() -> Self {
        CAPTURE_START.get_or_init(Instant::now);
        Self {
            recorder: CAPTURE_CLOCK.with_stream(FrameStream::new(
                NEXT_STREAM.fetch_add(1, Ordering::Relaxed),
            )),
            anchored: false,
        }
    }

    pub(crate) fn opportunity(&mut self, opportunity: &FrameOpportunity) {
        // A tick may have waited for dispatch. Sync at dispatch, then report
        // the original tick in the same coordinates as any later feedback.
        self.sync(opportunity.tick.now);
        self.recorder.opportunity(opportunity);
    }

    // A synchronous first buffer can precede the first display callback.
    pub(crate) fn sync(&mut self, now: HostTime) {
        let elapsed = CAPTURE_START
            .get()
            .expect("capture epoch initialized")
            .elapsed();
        let shared = HostTime(u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX));
        CAPTURE_CLOCK.sync(shared);
        if !self.anchored {
            self.recorder = self.recorder.with_clock_anchor(now, shared);
            self.anchored = true;
        }
    }

    pub(crate) fn number(&self, index: u64) -> footfall_core::FrameNumber {
        self.recorder.stream().frame(index)
    }

    pub(crate) fn begin_frame(&self, frame: &ActiveFrame) {
        self.recorder.begin_frame(frame);
    }

    pub(crate) fn end_frame(&self, frame: &ActiveFrame) {
        self.recorder.end_frame(frame);
    }

    pub(crate) fn record(&self, summary: &FrameTimingSummary) {
        self.recorder.record(summary);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use frameclock::{Duration, OutputId};

    #[test]
    fn first_display_callback_preserves_the_synchronous_clock_anchor() {
        let mut capture = FrameCapture::new();
        let start = HostTime(1_000_000_000_000);
        capture.sync(start);
        let first = capture.recorder.reading(start).unwrap().ticks();
        let interval = Duration(16_666_667);
        capture.opportunity(&FrameOpportunity::pacing_only(
            start + interval,
            interval,
            OutputId(0),
        ));
        assert_eq!(capture.recorder.reading(start).unwrap().ticks(), first);
    }

    #[test]
    fn later_opportunities_keep_the_first_clock_anchor() {
        let mut capture = FrameCapture::new();
        let start = HostTime(9_000_000_000);
        let interval = Duration(16_666_667);
        let tick = |now| FrameOpportunity::pacing_only(now, interval, OutputId(0));
        capture.opportunity(&tick(start));
        let first = capture.recorder.reading(start).unwrap().ticks();
        capture.opportunity(&tick(start + interval));
        assert_eq!(capture.recorder.reading(start).unwrap().ticks(), first);
        assert_eq!(
            capture.recorder.reading(start + interval).unwrap().ticks(),
            first + interval.ticks()
        );
    }

    #[test]
    fn recreated_hosts_have_distinct_frame_streams() {
        let first = FrameCapture::new();
        let second = FrameCapture::new();
        assert_ne!(first.recorder.stream(), second.recorder.stream());
    }
}
