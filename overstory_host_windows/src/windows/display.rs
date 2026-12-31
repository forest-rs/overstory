// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Match a DXGI present count to the Frameclock frame that produced it.
//! Never retain a swap chain across a surface reconfiguration.

#![expect(
    unsafe_code,
    reason = "Read-only DXGI queries on the presenting thread"
)]

use alloc::collections::VecDeque;
use frameclock::{
    DisplayTiming, Duration, FrameOpportunity, FrameReport, FrameTick, HostTime, PresentOutcome,
    PresentationObservation, REPORTED_FRAME_CAPACITY,
};
use overstory_host::UiHost;
use overstory_presenter_wgpu::WgpuPresenter;
use windows::Win32::Graphics::Dxgi::{DXGI_FRAME_STATISTICS, IDXGISwapChain3};

use super::time::TimeMap;

fn swap_chain(presenter: &WgpuPresenter) -> Option<IDXGISwapChain3> {
    // SAFETY: only take a temporary COM reference for read-only queries.
    // We never mutate, present or destroy wgpu's swap chain.
    unsafe { presenter.surface().as_hal::<wgpu::hal::api::Dx12>() }?.swap_chain()
}

struct Pending {
    count: u32,
    index: u64,
    submitted: HostTime,
}

#[derive(Default)]
pub(super) struct Display {
    pending: VecDeque<Pending>,
    poll_at: Option<HostTime>,
    phase: Option<HostTime>,
}

impl Display {
    pub(super) fn next_poll(&self) -> Option<HostTime> {
        self.poll_at
    }

    pub(super) fn reset(&mut self, host: &mut UiHost) {
        self.phase = None;
        self.poll_at = None;
        for frame in self.pending.drain(..) {
            report(host, frame, PresentOutcome::Unknown);
        }
    }

    pub(super) fn opportunity(&self, now: HostTime, interval: Duration) -> FrameOpportunity {
        let mut opportunity =
            FrameOpportunity::pacing_only(now, interval, super::state::DEFAULT_OUTPUT);
        // A recent measured vblank provides a grid, not proof that a
        // particular frame was shown. Don't extrapolate through idle gaps.
        if let Some(phase) = self.phase
            && phase <= now
            && now.saturating_duration_since(phase) <= interval.saturating_mul(4)
        {
            let tick = FrameTick {
                predicted_present: frameclock::timing::next_refresh(phase, interval, now),
                ..opportunity.tick
            };
            opportunity =
                frameclock_windows::frame_opportunity(tick, DisplayTiming::fixed(interval));
            // Overstory has its own timer. All tick fields and the commit
            // lead are already in normalized host nanoseconds.
            opportunity.hints = opportunity.hints.starting_when_planned();
        }
        opportunity
    }

    pub(super) fn presentation(
        &mut self,
        presenter: &WgpuPresenter,
        host: &mut UiHost,
        index: u64,
        now: HostTime,
        interval: Duration,
    ) -> PresentationObservation {
        // SAFETY: called immediately after Present on this surface's UI thread.
        let count =
            swap_chain(presenter).and_then(|chain| unsafe { chain.GetLastPresentCount() }.ok());
        self.track(host, count, index, now, interval)
    }

    fn track(
        &mut self,
        host: &mut UiHost,
        count: Option<u32>,
        index: u64,
        now: HostTime,
        interval: Duration,
    ) -> PresentationObservation {
        let Some(count) = count else {
            self.reset(host);
            return PresentationObservation::Unavailable;
        };
        if self.pending.back().is_some_and(|p| p.count == count) {
            self.reset(host);
            return PresentationObservation::Unavailable;
        }
        if self.pending.len() == REPORTED_FRAME_CAPACITY
            && let Some(oldest) = self.pending.pop_front()
        {
            report(host, oldest, PresentOutcome::Unknown);
        }
        self.pending.push_back(Pending {
            count,
            index,
            submitted: now,
        });
        self.poll_at = self.poll_at.or_else(|| now.checked_add(interval));
        PresentationObservation::Reported
    }

    pub(super) fn poll(
        &mut self,
        presenter: &WgpuPresenter,
        host: &mut UiHost,
        clock: TimeMap,
        interval: Duration,
    ) {
        let mut stats = DXGI_FRAME_STATISTICS::default();
        // SAFETY: the output is live for this call. A disjoint or
        // unsupported statistics stream invalidates all count associations.
        if !swap_chain(presenter)
            .is_some_and(|chain| unsafe { chain.GetFrameStatistics(&mut stats) }.is_ok())
        {
            self.reset(host);
            return;
        }
        let now = clock.now();
        let sample = u64::try_from(stats.SyncQPCTime)
            .ok()
            .map(|t| clock.map_host_time(HostTime(t)))
            .filter(|t| *t > HostTime(0) && *t <= now);
        self.resolve(host, stats, sample, now, interval);
    }

    fn resolve(
        &mut self,
        host: &mut UiHost,
        stats: DXGI_FRAME_STATISTICS,
        sample: Option<HostTime>,
        now: HostTime,
        interval: Duration,
    ) {
        self.phase = sample;
        // Match by equality rather than ordering wrapping DXGI counters.
        if let Some(position) = self
            .pending
            .iter()
            .position(|p| p.count == stats.PresentCount)
        {
            for (i, frame) in self.pending.drain(..=position).enumerate() {
                // DXGI doesn't identify variable-refresh outputs. Without a
                // verified fixed interval, a different sync vblank cannot
                // establish the actual presentation time of this frame.
                let at = sample.filter(|t| {
                    i == position
                        && stats.PresentRefreshCount == stats.SyncRefreshCount
                        && *t >= frame.submitted
                });
                report(
                    host,
                    frame,
                    at.map_or(PresentOutcome::Unknown, PresentOutcome::Presented),
                );
            }
        }
        // The last frame might never appear in the statistics. Bound idle
        // polling and retire skipped frames without inventing a drop.
        while self.pending.front().is_some_and(|p| {
            now.saturating_duration_since(p.submitted) >= interval.saturating_mul(4)
        }) {
            if let Some(frame) = self.pending.pop_front() {
                report(host, frame, PresentOutcome::Unknown);
            }
        }
        self.poll_at = if self.pending.is_empty() {
            None
        } else {
            now.checked_add(interval)
        };
    }
}

fn report(host: &mut UiHost, frame: Pending, outcome: PresentOutcome) {
    host.report_frame(
        frame.index,
        FrameReport {
            work: None,
            outcome,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use frameclock::FrameDemand;
    use overstory::Ui;
    use overstory_host::FrameViewport;

    const PERIOD: Duration = Duration(16_666_667);

    fn submit(display: &mut Display, host: &mut UiHost, count: Option<u32>, at: u64) -> u64 {
        host.request_frame(FrameDemand::INPUT);
        let viewport = FrameViewport::from_physical_size(100, 100, 1.0);
        let prepared = host
            .prepare_requested_frame(viewport, display.opportunity(HostTime(at), PERIOD))
            .unwrap();
        let index = prepared.plan().unwrap().frame_index;
        let mut submission = frameclock::FrameSubmission::new(HostTime(at + 10), None);
        submission.presentation =
            display.track(host, count, index, submission.submitted_at, PERIOD);
        host.record_frame_submission(
            overstory::diagnostics::UiRendererTimings::default(),
            submission,
        );
        index
    }

    #[test]
    fn matching_present_count_retires_skipped_frames_across_wrap() {
        let mut host = super::super::input::create_host(Ui::new());
        let mut display = Display::default();
        submit(&mut display, &mut host, Some(u32::MAX), 0);
        let index = submit(&mut display, &mut host, Some(0), 17_000_000);
        submit(&mut display, &mut host, Some(1), 34_000_000);
        let stats = DXGI_FRAME_STATISTICS {
            PresentCount: 0,
            PresentRefreshCount: 42,
            SyncRefreshCount: 42,
            ..DXGI_FRAME_STATISTICS::default()
        };
        let at = HostTime(33_333_334);
        display.resolve(&mut host, stats, Some(at), HostTime(35_000_000), PERIOD);
        let summary = host.last_frame_timing_summary().unwrap();
        assert_eq!(summary.frame_index, index);
        assert_eq!(summary.actual_present, Some(at));
        assert_eq!(display.pending.len(), 1);
        assert_eq!(display.pending[0].count, 1);
        assert_eq!(
            display
                .opportunity(HostTime(35_000_000), PERIOD)
                .tick
                .predicted_present,
            Some(at + PERIOD)
        );
        display.reset(&mut host);
        assert!(display.next_poll().is_none());
        assert!(
            display
                .opportunity(HostTime(35_000_000), PERIOD)
                .tick
                .predicted_present
                .is_none()
        );
    }

    #[test]
    fn unmatched_sync_vblank_is_only_a_prediction_anchor() {
        let mut host = UiHost::new(Ui::new());
        let mut display = Display::default();
        submit(&mut display, &mut host, Some(7), 0);
        let stats = DXGI_FRAME_STATISTICS {
            PresentCount: 7,
            PresentRefreshCount: 9,
            SyncRefreshCount: 10,
            ..DXGI_FRAME_STATISTICS::default()
        };
        display.resolve(
            &mut host,
            stats,
            Some(HostTime(30_000_000)),
            HostTime(31_000_000),
            PERIOD,
        );
        let summary = host.last_frame_timing_summary().unwrap();
        assert_eq!(summary.actual_present, None);
        assert_eq!(summary.drop_reason, None);
        assert!(display.next_poll().is_none());
        assert_eq!(
            display
                .opportunity(HostTime(31_000_000), PERIOD)
                .tick
                .predicted_present,
            Some(HostTime(46_666_667))
        );
        assert_eq!(
            display
                .opportunity(HostTime(150_000_000), PERIOD)
                .tick
                .predicted_present,
            None
        );
    }

    #[test]
    fn an_idle_or_unsupported_swap_chain_cannot_keep_the_loop_awake() {
        let mut host = UiHost::new(Ui::new());
        let mut display = Display::default();
        submit(&mut display, &mut host, Some(7), 0);
        assert!(display.next_poll().is_some());
        display.resolve(
            &mut host,
            DXGI_FRAME_STATISTICS::default(),
            None,
            HostTime(100_000_000),
            PERIOD,
        );
        assert!(display.next_poll().is_none());
        assert!(
            host.last_frame_timing_summary()
                .unwrap()
                .actual_present
                .is_none()
        );
        let index = submit(&mut display, &mut host, None, 120_000_000);
        assert!(display.next_poll().is_none());
        assert_eq!(host.last_frame_timing_summary().unwrap().frame_index, index);
    }
}
