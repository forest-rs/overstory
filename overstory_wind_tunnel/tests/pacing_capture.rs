// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Exercises the host, recorder, capture codec, and consumer as one boundary.

#![cfg(feature = "footfall")]

use std::time::Duration;

use footfall_analysis::Trace;
use footfall_core::FramePointKind;
use footfall_runtime::Runtime;
use footfall_session::{
    Chunking, OwnedObservation, OwnedSnapshot,
    capture::{CaptureReader, CaptureRecorder},
};
use frameclock::{
    Duration as FrameDuration, FrameDemand, FrameOpportunity, FrameSubmission, HostTime, OutputId,
};
use overstory::{Ui, diagnostics::UiRendererTimings};
use overstory_devtools::DevtoolsSession;
use overstory_host::{FrameViewport, UiHost};

#[test]
fn host_frames_survive_incremental_capture_and_inspection_attachment() {
    let runtime = Runtime::builder()
        .process_name("host capture test")
        .install_global()
        .expect("this integration test owns its process backend");
    let mut capture = CaptureRecorder::new(runtime, Vec::new()).unwrap();
    let viewport = FrameViewport::from_physical_size(100, 50, 1.0);
    let now = HostTime(1_000_000_000);
    let refresh = FrameDuration(16_666_667);

    let mut host = UiHost::new(Ui::new());
    host.request_frame(FrameDemand::INPUT);
    assert!(
        host.prepare_requested_frame(
            viewport,
            FrameOpportunity::pacing_only(now, refresh, OutputId(0))
        )
        .is_some()
    );
    host.record_frame_submission(
        UiRendererTimings::default(),
        FrameSubmission::deferred(HostTime(now.0 + 1_000_000))
            .with_buffer_wait(HostTime(now.0 + 100_000), HostTime(now.0 + 350_000)),
    );
    assert!(
        host.needs_frame_tick(),
        "deferred feedback keeps the source alive"
    );
    capture.write().unwrap();

    let mut feedback =
        FrameOpportunity::pacing_only(HostTime(now.0 + refresh.0), refresh, OutputId(0));
    feedback.tick.prev_actual_present = Some(HostTime(now.0 + refresh.0));
    assert!(host.prepare_requested_frame(viewport, feedback).is_none());
    assert_eq!(
        host.last_frame_timing_summary().unwrap().actual_present,
        feedback.tick.prev_actual_present
    );
    assert!(!host.needs_frame_tick());
    capture.write().unwrap();

    // A new host starts frame numbering again, but owns another stream and
    // can use an unrelated normalized clock origin.
    let mut second = UiHost::new(Ui::new());
    second.request_frame(FrameDemand::INPUT);
    assert!(
        second
            .prepare_requested_frame(
                viewport,
                FrameOpportunity::pacing_only(HostTime(9_000_000_000), refresh, OutputId(0))
            )
            .is_some()
    );
    second.discard_prepared_frame();
    let finished = capture.finish().unwrap();
    assert_eq!(finished.missed(), 0);
    let bytes = finished.into_inner();
    let joined = CaptureReader::new(bytes.as_slice())
        .unwrap()
        .join()
        .unwrap();
    assert!(joined.complete());
    let trace = Trace::from_snapshot(joined.snapshot());
    let pacing = trace.pacing(Duration::from_millis(1));
    assert_eq!(pacing.unplaced_points(), 0);
    assert_eq!(
        pacing.opportunities().recorded,
        3,
        "include the feedback-only tick"
    );
    assert_eq!(pacing.opportunities().unplaced, 0);
    assert_eq!(pacing.planned(), 2);
    assert!(
        pacing
            .frames()
            .iter()
            .all(|frame| frame.scheduled().is_some())
    );
    let presented = pacing
        .frames()
        .iter()
        .find(|frame| frame.presented().is_some())
        .unwrap();
    assert!(presented.buffer_wait().is_some());
    // The simulated clock advances independently of wall time. Check
    // exact offsets in recorded ticks, before runtime interpolation.
    let ticks = |point| {
        joined
            .snapshot()
            .events()
            .iter()
            .find_map(|event| match event.observation() {
                OwnedObservation::FramePoint {
                    number,
                    kind,
                    time: Some(time),
                    ..
                } if *number == presented.number() && *kind == point => Some(time.ticks()),
                _ => None,
            })
            .expect("recorded frame point")
    };
    let submitted = ticks(FramePointKind::Submitted);
    assert_eq!(submitted - ticks(FramePointKind::BufferRequested), 900_000);
    assert_eq!(submitted - ticks(FramePointKind::BufferAcquired), 650_000);
    assert_eq!(pacing.streams().len(), 2);
    assert_eq!(pacing.frames().len(), 2);
    assert!(
        pacing.frames().iter().all(|frame| frame.frame().is_some()),
        "every summary belongs to delimited CPU work"
    );
    assert_eq!(pacing.presentation_basis().observed, 1);
    assert_eq!(pacing.wasted().frames, 1);

    let mut session = DevtoolsSession::capture(&Ui::new());
    session
        .replace_footfall_envelopes(joined.snapshot().to_envelopes(Chunking::default()))
        .unwrap();
    assert_eq!(session.footfall_snapshot(), Some(joined.snapshot()));
    assert!(session.replace_footfall_envelopes(Vec::new()).is_err());
    assert_eq!(
        session.footfall_snapshot(),
        Some(joined.snapshot()),
        "invalid publication preserves the attached snapshot"
    );
    let owned = OwnedSnapshot::from(runtime.snapshot());
    assert!(!owned.events().is_empty());
}
