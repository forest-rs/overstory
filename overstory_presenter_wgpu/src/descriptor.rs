// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

/// Construction options for [`crate::WgpuPresenter`].
#[derive(Clone, Copy, Debug)]
pub struct WgpuPresenterDescriptor<'a> {
    /// Label prefix used for the `wgpu` device request.
    pub label: &'a str,
    /// Adapter power preference passed to `wgpu`.
    pub power_preference: wgpu::PowerPreference,
    /// Whether `wgpu` should force a fallback adapter.
    pub force_fallback_adapter: bool,
    /// Scene renderer. Defaults to [`RendererBackend::VelloGpu`], or
    /// [`RendererBackend::VelloResearch`] when `classic-vello` is enabled.
    pub renderer: RendererBackend,
}

impl<'a> WgpuPresenterDescriptor<'a> {
    /// Creates a descriptor with Overstory's default adapter preferences.
    #[must_use]
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            power_preference: wgpu::PowerPreference::default(),
            force_fallback_adapter: false,
            renderer: RendererBackend::default(),
        }
    }
}

impl Default for WgpuPresenterDescriptor<'static> {
    fn default() -> Self {
        Self::new("overstory_presenter_wgpu")
    }
}

/// Renderer used to lower and rasterize prepared scenes.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum RendererBackend {
    /// CPU path preprocessing with GPU rasterization, compositing, and filters.
    #[cfg_attr(not(feature = "classic-vello"), default)]
    VelloGpu,
    /// The classic compute-centric Vello renderer.
    #[cfg_attr(feature = "classic-vello", default)]
    VelloResearch,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presenter_defaults_follow_the_renderer_feature() {
        let expected = if cfg!(feature = "classic-vello") {
            RendererBackend::VelloResearch
        } else {
            RendererBackend::VelloGpu
        };
        assert_eq!(WgpuPresenterDescriptor::new("test").renderer, expected);
        assert_eq!(WgpuPresenterDescriptor::default().renderer, expected);
    }
}
