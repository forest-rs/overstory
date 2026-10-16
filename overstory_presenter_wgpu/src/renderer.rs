// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Scene encoding and rasterization for the selectable imaging backends.

use imaging::record::Scene;
use imaging_vello::VelloRenderer;
use imaging_vello_gpu::VelloGpuRenderer;
use imaging_wgpu::TextureRendererError;

use crate::{RendererBackend, WgpuPresenterError};

pub(crate) enum SceneRenderer {
    VelloGpu(Box<VelloGpuRenderer>),
    VelloResearch(Box<VelloRenderer>),
}

impl SceneRenderer {
    pub(crate) fn new(
        backend: RendererBackend,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Result<Self, WgpuPresenterError> {
        match backend {
            RendererBackend::VelloGpu => Ok(Self::VelloGpu(Box::new(VelloGpuRenderer::new(
                device.clone(),
                queue.clone(),
            )))),
            RendererBackend::VelloResearch => VelloRenderer::new(device.clone(), queue.clone())
                .map(|renderer| Self::VelloResearch(Box::new(renderer)))
                .map_err(WgpuPresenterError::Renderer),
        }
    }

    pub(crate) const fn backend(&self) -> RendererBackend {
        match self {
            Self::VelloGpu(_) => RendererBackend::VelloGpu,
            Self::VelloResearch(_) => RendererBackend::VelloResearch,
        }
    }

    /// Render to the presenter's full-size offscreen view. Vello GPU records
    /// into the blit encoder, while Vello Research submits to the same queue
    /// internally. Discard the encoder on failure.
    pub(crate) fn render(
        &mut self,
        scene: &Scene,
        view: &wgpu::TextureView,
        encoder: &mut wgpu::CommandEncoder,
        #[cfg(feature = "gpu-profiling")] profiler: Option<&wgpu_profiler::GpuProfiler>,
    ) -> Result<(), TextureRendererError> {
        let width = view.texture().width();
        let height = view.texture().height();
        #[cfg(feature = "footfall")]
        let encode = crate::telemetry::scope(&crate::telemetry::ENCODE);
        match self {
            Self::VelloGpu(renderer) => {
                let encoded = renderer
                    .encode_scene(scene, width, height)
                    .map_err(TextureRendererError::backend)?;
                #[cfg(feature = "footfall")]
                drop(encode);
                #[cfg(feature = "footfall")]
                let _render = crate::telemetry::scope(&crate::telemetry::RENDER);
                #[cfg(feature = "gpu-profiling")]
                if let Some(profiler) = profiler {
                    let mut scope = profiler.scope("vello_gpu", encoder);
                    return renderer
                        .encode_to_texture_view(&encoded, view, width, height, &mut scope)
                        .map_err(TextureRendererError::backend);
                }
                renderer
                    .encode_to_texture_view(&encoded, view, width, height, encoder)
                    .map_err(TextureRendererError::backend)
            }
            Self::VelloResearch(renderer) => {
                let encoded = renderer
                    .encode_scene(scene, width, height)
                    .map_err(TextureRendererError::backend)?;
                #[cfg(feature = "footfall")]
                drop(encode);
                #[cfg(feature = "footfall")]
                let _render = crate::telemetry::scope(&crate::telemetry::RENDER);
                renderer
                    .render_to_texture_view(&encoded, view, width, height)
                    .map_err(TextureRendererError::backend)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blit::BlitState;
    use imaging::{
        Filter, Painter, filter::FilterEffects, kurbo::Rect, peniko::Color, record::Group,
    };

    #[test]
    #[ignore = "requires a GPU for offscreen rendering and readback"]
    fn both_backends_blit_and_vello_gpu_preserves_filters() {
        let (device, queue) = pollster::block_on(async {
            let adapter = wgpu::Instance::default()
                .request_adapter(&wgpu::RequestAdapterOptions::default())
                .await
                .unwrap();
            adapter
                .request_device(&wgpu::DeviceDescriptor::default())
                .await
                .unwrap()
        });
        let mut blit = BlitState::new(&device, wgpu::TextureFormat::Rgba8Unorm);
        blit.ensure_offscreen(&device, 64, 64);
        let render = |renderer: &mut SceneRenderer, filters| {
            let mut scene = Scene::new();
            scene.push_group(Group {
                filters: FilterEffects::Chain(filters),
                ..Default::default()
            });
            Painter::new(&mut scene)
                .fill(
                    Rect::new(16.0, 16.0, 32.0, 32.0),
                    Color::from_rgb8(255, 0, 0),
                )
                .draw();
            scene.pop_group();
            let texture = device.create_texture(&wgpu::TextureDescriptor {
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
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let readback = device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: 64 * 256,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let mut encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            renderer
                .render(
                    &scene,
                    blit.offscreen_view().unwrap(),
                    &mut encoder,
                    #[cfg(feature = "gpu-profiling")]
                    None,
                )
                .unwrap();
            blit.blit(
                &mut encoder,
                &texture.create_view(&wgpu::TextureViewDescriptor::default()),
                None,
            );
            encoder.copy_texture_to_buffer(
                texture.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &readback,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(256),
                        rows_per_image: Some(64),
                    },
                },
                texture.size(),
            );
            queue.submit([encoder.finish()]);
            let (sender, receiver) = std::sync::mpsc::channel();
            readback.map_async(wgpu::MapMode::Read, .., move |result| {
                sender.send(result).unwrap();
            });
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            receiver.recv().unwrap().unwrap();
            readback.get_mapped_range(..).unwrap().to_vec()
        };
        let pixel = |data: &[u8], x: usize, y: usize| -> [u8; 4] {
            data[(y * 64 + x) * 4..(y * 64 + x + 1) * 4]
                .try_into()
                .unwrap()
        };
        for backend in [RendererBackend::VelloResearch, RendererBackend::VelloGpu] {
            let mut renderer = SceneRenderer::new(backend, &device, &queue).unwrap();
            assert_eq!(renderer.backend(), backend);
            let plain = render(&mut renderer, vec![]);
            assert_eq!(pixel(&plain, 24, 24), [255, 0, 0, 255]);
            assert_eq!(pixel(&plain, 14, 24), [0; 4]);
        }
        let mut renderer = SceneRenderer::new(RendererBackend::VelloGpu, &device, &queue).unwrap();
        let blurred = render(&mut renderer, vec![Filter::blur(3.0)]);
        let halo = pixel(&blurred, 14, 24);
        assert!(
            halo[0] > 0 && halo[3] > 0 && halo[3] < 255,
            "blur must spread partial coverage outside the source: {halo:?}"
        );
        let shadow = render(
            &mut renderer,
            vec![Filter::DropShadow {
                dx: 20.0,
                dy: 0.0,
                std_deviation_x: 2.0,
                std_deviation_y: 2.0,
                color: Color::from_rgb8(0, 0, 255),
            }],
        );
        assert_eq!(pixel(&shadow, 24, 24), [255, 0, 0, 255]);
        let shade = pixel(&shadow, 44, 24);
        assert!(
            shade[2] > 200 && shade[3] > 200 && shade[0] == 0,
            "shadow must appear at its offset under the unchanged source: {shade:?}"
        );
    }
}
