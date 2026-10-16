// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Renderer measurements, keeping GPU durations separate from host timestamps.

use footfall_core::{Args, ContextHandle, CounterDesc, EventDesc, ScopeDesc, Unit};

use crate::{GpuFrameProfile, RenderFrameId};

pub(crate) static ACQUIRE: ScopeDesc = ScopeDesc::new("renderer.surface_acquire");
pub(crate) static ENCODE: ScopeDesc = ScopeDesc::new("renderer.scene_encode");
pub(crate) static RENDER: ScopeDesc = ScopeDesc::new("renderer.render_encode");
pub(crate) static BLIT: ScopeDesc = ScopeDesc::new("renderer.blit_encode");
pub(crate) static SUBMIT: ScopeDesc = ScopeDesc::new("renderer.queue_submit");
pub(crate) static PRESENT: ScopeDesc = ScopeDesc::new("renderer.present");
static VELLO_GPU: CounterDesc = CounterDesc::new("renderer.vello_gpu", Unit::Nanos);
static BLIT_GPU: CounterDesc = CounterDesc::new("renderer.blit_gpu", Unit::Nanos);
static GPU_RESULT: EventDesc = EventDesc::new("renderer.gpu_duration");
static QUEUE_DONE: EventDesc = EventDesc::new("renderer.queue_completion_observed");
static QUERY_SKIPPED: CounterDesc = CounterDesc::new("renderer.gpu_query_skipped", Unit::Count);

pub(crate) fn scope(desc: &'static ScopeDesc) -> footfall_core::ScopeGuard {
    footfall_core::scope(desc, ContextHandle::ROOT)
}

fn args(frame: Option<RenderFrameId>, duration: std::time::Duration) -> Args {
    let args = Args::none().with(
        "duration_ns",
        u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX),
    );
    match frame {
        Some(frame) => args
            .with("frame_stream", u64::from(frame.stream))
            .with("frame_generation", u64::from(frame.generation))
            .with("frame_index", frame.index),
        None => args,
    }
}

pub(crate) fn profile(profile: &GpuFrameProfile) {
    for (name, desc, duration) in [
        ("vello_gpu", &VELLO_GPU, profile.vello_gpu),
        ("blit", &BLIT_GPU, profile.blit),
    ] {
        if let Some(duration) = duration {
            footfall_core::histogram_record(
                desc,
                ContextHandle::ROOT,
                u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX),
            );
            footfall_core::message_with(
                &GPU_RESULT,
                ContextHandle::ROOT,
                name,
                &args(profile.frame, duration),
            );
        }
    }
}

pub(crate) fn queue_done(frame: Option<RenderFrameId>, elapsed: std::time::Duration) {
    footfall_core::message_with(
        &QUEUE_DONE,
        ContextHandle::ROOT,
        "submission to callback observation, including polling delay",
        &args(frame, elapsed),
    );
}

pub(crate) fn query_skipped() {
    footfall_core::counter_add(&QUERY_SKIPPED, ContextHandle::ROOT, 1);
}
