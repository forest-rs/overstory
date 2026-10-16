// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Maps each host's normalized nanosecond clock into one process capture clock.

use core::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;

use footfall_core::{ContextHandle, FrameStream, ScopeDesc, ScopeGuard};
use frameclock::{ActiveFrame, FrameTimingSummary, HostTime, time::Timebase};
use frameclock_footfall::Recorder;
use web_time::Instant;

pub(crate) static SET_NOW: ScopeDesc = ScopeDesc::new("overstory.set_now");
pub(crate) static LAYOUT: ScopeDesc = ScopeDesc::new("overstory.layout");
pub(crate) static SURFACE_REFRESH: ScopeDesc = ScopeDesc::new("overstory.surface_refresh");
pub(crate) static SYNC_SURFACES: ScopeDesc = ScopeDesc::new("overstory.sync_surfaces");
pub(crate) static COMPOSE: ScopeDesc = ScopeDesc::new("overstory.compose");
pub(crate) static SCALE: ScopeDesc = ScopeDesc::new("overstory.scale");

pub(crate) fn scope(desc: &'static ScopeDesc) -> ScopeGuard {
    footfall_core::scope(desc, ContextHandle::ROOT)
}

static NEXT_STREAM: AtomicU32 = AtomicU32::new(1);
static CAPTURE_START: OnceLock<Instant> = OnceLock::new();

#[derive(Debug)]
pub(crate) struct FrameCapture {
    recorder: Recorder,
    origin: Option<ClockOrigin>,
}

#[derive(Clone, Copy, Debug)]
struct ClockOrigin {
    host: HostTime,
    capture: HostTime,
}

impl ClockOrigin {
    fn map(self, time: HostTime) -> HostTime {
        if time >= self.host {
            HostTime(self.capture.0.saturating_add(time.0 - self.host.0))
        } else {
            HostTime(self.capture.0.saturating_sub(self.host.0 - time.0))
        }
    }
}

impl FrameCapture {
    pub(crate) fn new() -> Self {
        // Keep the epoch older than this host's first tick, including when
        // several hosts use different local clock anchors.
        CAPTURE_START.get_or_init(Instant::now);
        Self {
            recorder: Recorder::new(Timebase::NANOS).with_stream(FrameStream::new(
                NEXT_STREAM.fetch_add(1, Ordering::Relaxed),
            )),
            origin: None,
        }
    }

    pub(crate) fn sync(&mut self, now: HostTime) {
        let origin = *self.origin.get_or_insert_with(|| ClockOrigin {
            host: now,
            capture: HostTime(
                u64::try_from(
                    CAPTURE_START
                        .get()
                        .expect("capture epoch initialized")
                        .elapsed()
                        .as_nanos(),
                )
                .unwrap_or(u64::MAX),
            ),
        });
        self.recorder.sync(origin.map(now));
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
        let Some(origin) = self.origin else {
            return;
        };
        let mut summary = *summary;
        summary.tick_time = origin.map(summary.tick_time);
        summary.predicted_present = summary.predicted_present.map(|time| origin.map(time));
        summary.frame_start = origin.map(summary.frame_start);
        summary.build_start = summary.build_start.map(|time| origin.map(time));
        summary.sample_time = origin.map(summary.sample_time);
        summary.target_present = summary.target_present.map(|time| origin.map(time));
        summary.commit_deadline = origin.map(summary.commit_deadline);
        summary.submitted_at = summary.submitted_at.map(|time| origin.map(time));
        summary.expected_present = summary.expected_present.map(|time| origin.map(time));
        summary.actual_present = summary.actual_present.map(|time| origin.map(time));
        self.recorder.record(&summary);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unrelated_host_epochs_map_into_the_same_capture_clock() {
        let first = ClockOrigin {
            host: HostTime(50),
            capture: HostTime(100),
        };
        let second = ClockOrigin {
            host: HostTime(1_000),
            capture: HostTime(200),
        };
        assert_eq!(first.map(HostTime(175)), second.map(HostTime(1_025)));
        assert_eq!(first.map(HostTime(25)), HostTime(75));
    }

    #[test]
    fn recreated_hosts_have_distinct_frame_streams() {
        let first = FrameCapture::new();
        let second = FrameCapture::new();
        assert_ne!(first.recorder.stream(), second.recorder.stream());
    }
}
