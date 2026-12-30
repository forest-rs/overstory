// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use alloc::format;
use core::fmt;

use imaging::record::Scene;
use overstory::diagnostics::UiRendererTimings;
use web_time::Instant;

use crate::blit::BlitState;
use crate::renderer::SceneRenderer;
#[cfg(feature = "gpu-profiling")]
use crate::{GpuFrameProfile, profiling::GpuCapture};
use crate::{RendererBackend, WgpuPresenterDescriptor, WgpuPresenterError};
#[cfg(feature = "footfall")]
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

/// Stable identity supplied by the host for asynchronous renderer measurements.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RenderFrameId {
    /// Host/window frame stream.
    pub stream: u32,
    /// Stream generation after its numbering was reset.
    pub generation: u32,
    /// Frame index within the stream and generation.
    pub index: u64,
}

#[cfg(feature = "footfall")]
impl From<footfall_core::FrameNumber> for RenderFrameId {
    fn from(number: footfall_core::FrameNumber) -> Self {
        Self {
            stream: number.stream().id(),
            generation: number.stream().generation(),
            index: number.number(),
        }
    }
}

/// Result of attempting to present one prepared scene.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WgpuPresentResult {
    /// The frame was submitted to the presentation surface.
    Presented(UiRendererTimings),
    /// The presentation surface was lost or outdated and has been reconfigured.
    SurfaceReconfigured,
    /// The presentation surface was unavailable, occluded, or timed out.
    Skipped,
}

/// `wgpu` presentation state for one native host surface.
pub struct WgpuPresenter {
    surface: wgpu::Surface<'static>,
    surface_config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: SceneRenderer,
    #[cfg(feature = "gpu-profiling")]
    capture: Option<GpuCapture>,
    #[cfg(feature = "gpu-profiling")]
    last_gpu_profile: Option<GpuFrameProfile>,
    #[cfg(feature = "footfall")]
    profiling_requested: bool,
    #[cfg(feature = "footfall")]
    completions: Arc<AtomicUsize>,
    blit: BlitState,
}

impl WgpuPresenter {
    /// Creates a presenter for an already-created native `wgpu` surface.
    ///
    /// The platform host owns surface creation. This method selects an adapter,
    /// creates the device and queue, configures the surface, and initializes the
    /// Vello renderer and blit pipeline.
    pub fn new(
        instance: &wgpu::Instance,
        surface: wgpu::Surface<'static>,
        width: u32,
        height: u32,
        descriptor: WgpuPresenterDescriptor<'_>,
    ) -> Result<Self, WgpuPresenterError> {
        let width = width.max(1);
        let height = height.max(1);
        let (adapter, device, queue) = pollster::block_on(async {
            let adapter = instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: descriptor.power_preference,
                    force_fallback_adapter: descriptor.force_fallback_adapter,
                    compatible_surface: Some(&surface),
                    ..Default::default()
                })
                .await
                .map_err(WgpuPresenterError::RequestAdapter)?;
            let device_label = format!("{} device", descriptor.label);
            let adapter_limits = adapter.limits();
            let (device, queue) = adapter
                .request_device(&wgpu::DeviceDescriptor {
                    label: Some(device_label.as_str()),
                    required_features: profiling_features(
                        adapter.features(),
                        descriptor.gpu_profiling,
                    ),
                    required_limits: presenter_required_limits(&adapter_limits),
                    memory_hints: wgpu::MemoryHints::default(),
                    trace: wgpu::Trace::Off,
                    experimental_features: wgpu::ExperimentalFeatures::default(),
                })
                .await
                .map_err(WgpuPresenterError::RequestDevice)?;
            Ok::<_, WgpuPresenterError>((adapter, device, queue))
        })?;

        let mut surface_config = surface
            .get_default_config(&adapter, width, height)
            .ok_or(WgpuPresenterError::SurfaceIncompatible)?;
        surface_config.format = preferred_surface_format(&surface, &adapter, surface_config.format);
        surface_config.usage |= wgpu::TextureUsages::RENDER_ATTACHMENT;
        surface.configure(&device, &surface_config);

        let renderer = SceneRenderer::new(descriptor.renderer, &device, &queue)?;
        #[cfg(feature = "gpu-profiling")]
        let capture = if descriptor.gpu_profiling
            && device.features().contains(wgpu::Features::TIMESTAMP_QUERY)
        {
            Some(GpuCapture::new(&device).map_err(WgpuPresenterError::GpuProfilerCreation)?)
        } else {
            None
        };
        let blit = BlitState::new(&device, surface_config.format);
        Ok(Self {
            surface,
            surface_config,
            device,
            queue,
            renderer,
            #[cfg(feature = "gpu-profiling")]
            capture,
            #[cfg(feature = "gpu-profiling")]
            last_gpu_profile: None,
            #[cfg(feature = "footfall")]
            profiling_requested: descriptor.gpu_profiling,
            #[cfg(feature = "footfall")]
            completions: Arc::new(AtomicUsize::new(0)),
            blit,
        })
    }

    /// Borrows the configured surface for native presentation statistics.
    /// The presenter owns configuration, acquisition and presentation.
    #[cfg(target_os = "windows")]
    #[must_use]
    pub fn surface(&self) -> &wgpu::Surface<'static> {
        &self.surface
    }

    /// Returns the configured physical surface size in pixels.
    #[must_use]
    pub const fn size(&self) -> (u32, u32) {
        (self.surface_config.width, self.surface_config.height)
    }

    /// Resizes and reconfigures the presentation surface.
    pub fn resize(&mut self, width: u32, height: u32) {
        let width = width.max(1);
        let height = height.max(1);
        if self.surface_config.width == width && self.surface_config.height == height {
            return;
        }
        self.surface_config.width = width;
        self.surface_config.height = height;
        self.surface.configure(&self.device, &self.surface_config);
        self.blit.invalidate_offscreen();
    }

    /// Returns the selected renderer backend.
    #[must_use]
    pub const fn renderer_backend(&self) -> RendererBackend {
        self.renderer.backend()
    }

    /// Presents a scene without attaching a host frame identity.
    pub fn present_scene(
        &mut self,
        scene: &Scene,
    ) -> Result<WgpuPresentResult, WgpuPresenterError> {
        self.present_scene_inner(scene, None)
    }

    /// Presents a scene and attributes delayed GPU measurements to `frame`.
    pub fn present_scene_for_frame(
        &mut self,
        scene: &Scene,
        frame: RenderFrameId,
    ) -> Result<WgpuPresentResult, WgpuPresenterError> {
        self.present_scene_inner(scene, Some(frame))
    }

    /// Returns whether a host should keep polling for asynchronous GPU results.
    /// Polling does not create UI frame demand.
    #[must_use]
    pub fn needs_gpu_poll(&self) -> bool {
        #[cfg(feature = "footfall")]
        if self.completions.load(Ordering::Relaxed) > 0 {
            return true;
        }
        #[cfg(feature = "gpu-profiling")]
        {
            self.capture.as_ref().is_some_and(GpuCapture::needs_poll)
        }
        #[cfg(not(feature = "gpu-profiling"))]
        {
            false
        }
    }

    /// Polls without waiting for GPU work and returns newly available profiles.
    ///
    /// Presentation also polls automatically and retains its latest result in
    /// [`Self::last_gpu_profile`]. This method returns only results collected
    /// during this call. With `footfall` enabled both paths emit all collected
    /// durations with their original frame identities.
    #[cfg(feature = "gpu-profiling")]
    pub fn poll_gpu_profiles(&mut self) -> Result<Vec<GpuFrameProfile>, WgpuPresenterError> {
        if self.needs_gpu_poll() {
            self.device
                .poll(wgpu::PollType::Poll)
                .map_err(WgpuPresenterError::DevicePoll)?;
        }
        let profiles = match self.capture.as_mut() {
            Some(capture) => capture
                .collect(&self.queue)
                .map_err(WgpuPresenterError::GpuProfilerFrame)?,
            None => Vec::new(),
        };
        #[cfg(feature = "footfall")]
        for profile in &profiles {
            crate::telemetry::profile(profile);
        }
        if let Some(profile) = profiles.last() {
            self.last_gpu_profile = Some(*profile);
        }
        Ok(profiles)
    }

    /// Returns the latest read-back profile, which may belong to an earlier frame.
    #[cfg(feature = "gpu-profiling")]
    #[must_use]
    pub const fn last_gpu_profile(&self) -> Option<GpuFrameProfile> {
        self.last_gpu_profile
    }

    fn present_scene_inner(
        &mut self,
        scene: &Scene,
        _frame: Option<RenderFrameId>,
    ) -> Result<WgpuPresentResult, WgpuPresenterError> {
        #[cfg(feature = "gpu-profiling")]
        let _ = self.poll_gpu_profiles()?;
        let total_start = Instant::now();
        let (width, height) = self.size();
        if width == 0 || height == 0 {
            return Ok(WgpuPresentResult::Skipped);
        }

        // Acquire before encoding GPU work: occluded and unavailable surfaces
        // must not leave a half-recorded query frame or submit unused rendering.
        #[cfg(feature = "footfall")]
        let scope = crate::telemetry::scope(&crate::telemetry::ACQUIRE);
        let phase_start = Instant::now();
        let output = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(output)
            | wgpu::CurrentSurfaceTexture::Suboptimal(output) => output,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.reconfigure_surface();
                return Ok(WgpuPresentResult::SurfaceReconfigured);
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return Ok(WgpuPresentResult::Skipped);
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                return Err(WgpuPresenterError::SurfaceValidation);
            }
        };
        let surface_acquire = phase_start.elapsed();
        #[cfg(feature = "footfall")]
        drop(scope);

        self.blit.ensure_offscreen(&self.device, width, height);
        let offscreen_view = self
            .blit
            .offscreen_view()
            .expect("offscreen target exists after ensure_offscreen");
        let scene_start = Instant::now();
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("overstory renderer and blit"),
            });
        #[cfg(feature = "gpu-profiling")]
        let capture = self.capture.as_mut().filter(|capture| {
            let available = capture.can_record();
            #[cfg(feature = "footfall")]
            if !available {
                crate::telemetry::query_skipped();
            }
            available
        });
        let render = self.renderer.render(
            scene,
            offscreen_view,
            &mut encoder,
            #[cfg(feature = "gpu-profiling")]
            capture.as_ref().map(|capture| &capture.profiler),
        );
        if let Err(error) = render {
            // Abandon any unsubmitted queries along with this encoder. A fresh
            // profiler keeps the next successful frame independent of the error.
            #[cfg(feature = "gpu-profiling")]
            if let Some(capture) = capture {
                *capture = GpuCapture::new(&self.device)
                    .map_err(WgpuPresenterError::GpuProfilerCreation)?;
            }
            return Err(WgpuPresenterError::Texture(error));
        }
        let scene_to_texture = scene_start.elapsed();

        let output_view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        #[cfg(feature = "gpu-profiling")]
        let query = capture
            .as_ref()
            .map(|capture| capture.profiler.begin_pass_query("blit", &mut encoder));
        #[cfg(feature = "gpu-profiling")]
        let timestamp_writes = query
            .as_ref()
            .and_then(wgpu_profiler::GpuProfilerQuery::render_pass_timestamp_writes);
        #[cfg(not(feature = "gpu-profiling"))]
        let timestamp_writes = None;
        #[cfg(feature = "footfall")]
        let scope = crate::telemetry::scope(&crate::telemetry::BLIT);
        let phase_start = Instant::now();
        self.blit.blit(&mut encoder, &output_view, timestamp_writes);
        let blit = phase_start.elapsed();
        #[cfg(feature = "footfall")]
        drop(scope);
        #[cfg(feature = "gpu-profiling")]
        if let Some((capture, query)) = capture.as_ref().zip(query) {
            capture.profiler.end_query(&mut encoder, query);
        }
        #[cfg(feature = "footfall")]
        let scope = crate::telemetry::scope(&crate::telemetry::SUBMIT);
        self.queue.submit([encoder.finish()]);
        #[cfg(feature = "footfall")]
        drop(scope);
        #[cfg(feature = "footfall")]
        if self.profiling_requested {
            let submitted = Instant::now();
            let completions = self.completions.clone();
            completions.fetch_add(1, Ordering::Relaxed);
            self.queue.on_submitted_work_done(move || {
                crate::telemetry::queue_done(_frame, submitted.elapsed());
                completions.fetch_sub(1, Ordering::Relaxed);
            });
        }

        #[cfg(feature = "gpu-profiling")]
        if let Some(capture) = capture {
            capture.defer_frame(_frame, &self.device, &self.queue);
        }

        #[cfg(feature = "footfall")]
        let scope = crate::telemetry::scope(&crate::telemetry::PRESENT);
        let phase_start = Instant::now();
        self.queue.present(output);
        let present = phase_start.elapsed();
        #[cfg(feature = "footfall")]
        drop(scope);
        Ok(WgpuPresentResult::Presented(UiRendererTimings {
            scene_to_texture,
            surface_acquire,
            blit,
            present,
            total: total_start.elapsed(),
        }))
    }

    fn reconfigure_surface(&mut self) {
        self.surface.configure(&self.device, &self.surface_config);
    }
}

impl fmt::Debug for WgpuPresenter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WgpuPresenter")
            .field("size", &self.size())
            .field("surface_format", &self.surface_config.format)
            .field("backend", &self.renderer_backend())
            .finish_non_exhaustive()
    }
}

fn profiling_features(_supported: wgpu::Features, _enabled: bool) -> wgpu::Features {
    #[cfg(feature = "gpu-profiling")]
    if _enabled && _supported.contains(wgpu::Features::TIMESTAMP_QUERY) {
        return _supported
            & (wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS);
    }
    wgpu::Features::empty()
}

fn preferred_surface_format(
    surface: &wgpu::Surface<'_>,
    adapter: &wgpu::Adapter,
    fallback: wgpu::TextureFormat,
) -> wgpu::TextureFormat {
    let caps = surface.get_capabilities(adapter);
    caps.formats
        .iter()
        .copied()
        .find(|format| {
            matches!(
                *format,
                wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm
            )
        })
        .unwrap_or(fallback)
}

fn presenter_required_limits(adapter_limits: &wgpu::Limits) -> wgpu::Limits {
    let mut limits = wgpu::Limits::default()
        .using_resolution(adapter_limits.clone())
        .using_alignment(adapter_limits.clone());
    limits.max_inter_stage_shader_variables = limits
        .max_inter_stage_shader_variables
        .min(adapter_limits.max_inter_stage_shader_variables);
    limits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiling_requests_only_supported_timestamp_features() {
        let pass = wgpu::Features::TIMESTAMP_QUERY;
        let encoder = wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS;
        let supported = pass | encoder | wgpu::Features::TIMESTAMP_QUERY_INSIDE_PASSES;
        assert!(profiling_features(supported, false).is_empty());
        assert!(profiling_features(wgpu::Features::empty(), true).is_empty());
        #[cfg(feature = "gpu-profiling")]
        {
            assert_eq!(profiling_features(pass, true), pass);
            assert_eq!(profiling_features(supported, true), pass | encoder);
        }
        #[cfg(not(feature = "gpu-profiling"))]
        assert!(profiling_features(supported, true).is_empty());
    }

    #[cfg(feature = "footfall")]
    #[test]
    fn frame_identity_preserves_stream_generation_and_full_index() {
        let stream = footfall_core::FrameStream::new(7).with_generation(3);
        assert_eq!(
            RenderFrameId::from(stream.frame(u64::MAX)),
            RenderFrameId {
                stream: 7,
                generation: 3,
                index: u64::MAX
            }
        );
    }

    #[test]
    fn presenter_limits_allow_stricter_inter_stage_shader_variables() {
        let adapter_limits = wgpu::Limits {
            max_inter_stage_shader_variables: 15,
            ..wgpu::Limits::default()
        };

        let limits = presenter_required_limits(&adapter_limits);

        assert_eq!(limits.max_inter_stage_shader_variables, 15);
    }

    #[test]
    fn presenter_limits_keep_modern_defaults_for_unrelated_limits() {
        let adapter_limits = wgpu::Limits {
            max_inter_stage_shader_variables: 15,
            ..wgpu::Limits::default()
        };

        let limits = presenter_required_limits(&adapter_limits);

        assert_eq!(
            limits.max_color_attachments,
            wgpu::Limits::default().max_color_attachments
        );
        assert_eq!(
            limits.max_uniform_buffer_binding_size,
            wgpu::Limits::default().max_uniform_buffer_binding_size
        );
    }

    #[test]
    fn presenter_limits_preserve_adapter_texture_resolution() {
        let adapter_limits = wgpu::Limits {
            max_texture_dimension_2d: 16_384,
            ..wgpu::Limits::default()
        };

        let limits = presenter_required_limits(&adapter_limits);

        assert_eq!(limits.max_texture_dimension_2d, 16_384);
    }

    #[test]
    fn presenter_limits_use_adapter_buffer_alignment() {
        let adapter_limits = wgpu::Limits {
            min_uniform_buffer_offset_alignment: 512,
            ..wgpu::Limits::default()
        };

        let limits = presenter_required_limits(&adapter_limits);

        assert_eq!(limits.min_uniform_buffer_offset_alignment, 512);
    }
}
