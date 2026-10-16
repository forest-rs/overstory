// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Bounded asynchronous GPU queries. The FIFO is never allowed to exceed the
//! profiler's capacity, so dropped profiler frames cannot shift frame identity.

use std::collections::VecDeque;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

use wgpu_profiler::{GpuProfiler, GpuProfilerSettings};

use crate::RenderFrameId;

const MAX_PENDING: usize = 8;

/// GPU durations read back for an earlier renderer submission.
///
/// These are timestamp differences on the GPU clock. They are not CPU clock
/// timestamps, display times, or time spent waiting for query readback.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GpuFrameProfile {
    /// Original host frame identity, when supplied by the caller.
    pub frame: Option<RenderFrameId>,
    /// GPU interval for Vello GPU rendering commands. Unavailable for
    /// Vello Research, or when encoder timestamp writes are unsupported.
    pub vello_gpu: Option<Duration>,
    /// GPU interval for the final surface blit render pass.
    pub blit: Option<Duration>,
}

pub(crate) struct GpuCapture {
    pub(crate) profiler: GpuProfiler,
    pending: VecDeque<Option<RenderFrameId>>,
    resolve: Option<PendingResolve>,
}

struct PendingResolve {
    commands: wgpu::CommandBuffer,
    frame: Option<RenderFrameId>,
    ready: Arc<AtomicBool>,
}

impl GpuCapture {
    pub(crate) fn new(device: &wgpu::Device) -> Result<Self, wgpu_profiler::CreationError> {
        Ok(Self {
            profiler: GpuProfiler::new(
                device,
                GpuProfilerSettings {
                    max_num_pending_frames: MAX_PENDING,
                    ..Default::default()
                },
            )?,
            pending: VecDeque::with_capacity(MAX_PENDING),
            resolve: None,
        })
    }

    pub(crate) fn can_record(&self) -> bool {
        self.resolve.is_none() && self.pending.len() < MAX_PENDING
    }

    pub(crate) fn needs_poll(&self) -> bool {
        self.resolve.is_some() || !self.pending.is_empty()
    }

    pub(crate) fn defer_frame(
        &mut self,
        frame: Option<RenderFrameId>,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) {
        assert!(self.can_record(), "at most one unresolved query frame");
        let mut resolve = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("overstory GPU query readback"),
        });
        self.profiler.resolve_queries(&mut resolve);
        let ready = Arc::new(AtomicBool::new(false));
        let signal = ready.clone();
        queue.on_submitted_work_done(move || signal.store(true, Ordering::Release));
        self.resolve = Some(PendingResolve {
            commands: resolve.finish(),
            frame,
            ready,
        });
    }

    fn resolve_ready(&mut self, queue: &wgpu::Queue) -> Result<(), wgpu_profiler::EndFrameError> {
        if self
            .resolve
            .as_ref()
            .is_some_and(|resolve| resolve.ready.load(Ordering::Acquire))
        {
            let resolve = self.resolve.take().expect("completed query frame exists");
            // End-of-fragment counters on Metal can remain stale until the
            // rendering command buffer has completed. This is a second,
            // asynchronous submission, never a wait in the render loop.
            queue.submit([resolve.commands]);
            self.profiler.end_frame()?;
            self.pending.push_back(resolve.frame);
        }
        Ok(())
    }

    pub(crate) fn collect(
        &mut self,
        queue: &wgpu::Queue,
    ) -> Result<Vec<GpuFrameProfile>, wgpu_profiler::EndFrameError> {
        self.resolve_ready(queue)?;
        let mut profiles = Vec::new();
        while let Some(queries) = self
            .profiler
            .process_finished_frame(queue.get_timestamp_period())
        {
            let frame = self
                .pending
                .pop_front()
                .expect("each profiler frame has an identity slot");
            let mut profile = GpuFrameProfile {
                frame,
                vello_gpu: None,
                blit: None,
            };
            for query in queries {
                let duration = query
                    .time
                    .and_then(|time| gpu_duration(time.start, time.end));
                match query.label.as_str() {
                    "vello_gpu" => profile.vello_gpu = duration,
                    "blit" => profile.blit = duration,
                    _ => {}
                }
            }
            profiles.push(profile);
        }
        Ok(profiles)
    }
}

fn gpu_duration(begin: f64, end: f64) -> Option<Duration> {
    if !begin.is_finite() || !end.is_finite() || end < begin {
        return None;
    }
    Duration::try_from_secs_f64(end - begin).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_or_wrapped_gpu_timestamps_do_not_become_zero_durations() {
        assert_eq!(gpu_duration(2.0, 1.0), None);
        assert_eq!(gpu_duration(f64::NAN, 1.0), None);
        assert_eq!(gpu_duration(0.0, f64::INFINITY), None);
        assert_eq!(gpu_duration(1.0, 1.125), Some(Duration::from_millis(125)));
    }

    #[test]
    #[ignore = "requires a GPU with pass timestamp queries"]
    fn saturated_readback_preserves_frame_identity_and_recovers() {
        let (device, queue) = pollster::block_on(async {
            let adapter = wgpu::Instance::default()
                .request_adapter(&wgpu::RequestAdapterOptions::default())
                .await
                .unwrap();
            adapter
                .request_device(&wgpu::DeviceDescriptor {
                    required_features: wgpu::Features::TIMESTAMP_QUERY,
                    ..Default::default()
                })
                .await
                .unwrap()
        });
        let mut capture = GpuCapture::new(&device).unwrap();
        let mut blit = crate::blit::BlitState::new(&device, wgpu::TextureFormat::Rgba8Unorm);
        blit.ensure_offscreen(&device, 64, 64);
        let target = device
            .create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: 64,
                    height: 64,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());
        let frame = |index| {
            Some(RenderFrameId {
                stream: 7,
                generation: 3,
                index,
            })
        };
        let mut renderer =
            crate::renderer::SceneRenderer::new(crate::RendererBackend::VelloGpu, &device, &queue)
                .unwrap();
        let scene = imaging::record::Scene::new();
        let mut record = |capture: &mut GpuCapture, index| {
            assert!(capture.can_record());
            let mut encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            renderer
                .render(
                    &scene,
                    blit.offscreen_view().unwrap(),
                    &mut encoder,
                    Some(&capture.profiler),
                )
                .unwrap();
            let query = capture.profiler.begin_pass_query("blit", &mut encoder);
            blit.blit(&mut encoder, &target, query.render_pass_timestamp_writes());
            capture.profiler.end_query(&mut encoder, query);
            queue.submit([encoder.finish()]);
            capture.defer_frame(frame(index), &device, &queue);
            assert!(
                !capture.can_record(),
                "query pools must stay owned until resolution"
            );
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            capture.resolve_ready(&queue).unwrap();
        };
        for index in 0..MAX_PENDING as u64 {
            record(&mut capture, index);
        }
        assert!(!capture.can_record());
        assert!(capture.needs_poll());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let profiles = capture.collect(&queue).unwrap();
        assert_eq!(profiles.len(), MAX_PENDING);
        for (index, profile) in profiles.iter().enumerate() {
            assert_eq!(profile.frame, frame(index as u64));
            assert!(profile.blit.is_some());
            assert_eq!(
                profile.vello_gpu, None,
                "pass-only devices have no encoder interval"
            );
        }
        assert!(!capture.needs_poll());
        // Frames skipped while saturated do not shift the next attribution.
        record(&mut capture, 100);
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        assert_eq!(capture.collect(&queue).unwrap()[0].frame, frame(100));
    }
}
