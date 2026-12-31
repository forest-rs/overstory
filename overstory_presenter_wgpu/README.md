<div align="center">

# Overstory Presenter WGPU

**Shared `wgpu` and Vello presentation helpers for Overstory host crates.**

[![Latest published version.](https://img.shields.io/crates/v/overstory_presenter_wgpu.svg)](https://crates.io/crates/overstory_presenter_wgpu)
[![Documentation build status.](https://img.shields.io/docsrs/overstory_presenter_wgpu.svg)](https://docs.rs/overstory_presenter_wgpu)
[![Apache 2.0 or MIT license.](https://img.shields.io/badge/license-Apache--2.0_OR_MIT-blue.svg)](#license)

</div>

<!-- We use cargo-rdme to update the README with the contents of lib.rs.
To edit the following section, update it in lib.rs, then run:
cargo rdme --workspace-project=overstory_presenter_wgpu --heading-base-level=0
Full documentation at https://github.com/orium/cargo-rdme -->

<!-- Intra-doc links used in lib.rs may be evaluated here. -->

<!-- cargo-rdme start -->

`wgpu` and Vello presentation helpers for Overstory host crates.

This crate owns the backend work that starts after a native host has created
a [`wgpu::Surface`]: adapter/device selection, surface configuration,
rendering a prepared Overstory scene through `imaging_vello_gpu` (the
default) or `imaging_vello`, blitting that offscreen texture into the
presentation surface, and reporting CPU and optional GPU timings.

It explicitly does not own native windows, event loops, input translation,
accessibility, timers, frame scheduling, or platform-specific surface
creation.

<!-- cargo-rdme end -->

## What It Owns

- adapter and device selection for a host-created `wgpu::Surface`;
- surface configuration and resize handling;
- rendering prepared Overstory scenes through either imaging backend;
- blitting the offscreen render target into the presentation surface;
- renderer timing collection for host diagnostics.

## Renderer migration

This workspace uses Imaging 0.0.3 and its 0.0.4 adapters with wgpu 30.0.2.
The default renderer, `RendererBackend::VelloGpu`, uses Vello GPU 0.5 and
supports isolated-group filter chains including blur and drop shadow.
The `classic-vello` feature switches the default to
`RendererBackend::VelloResearch` (Vello 0.12). This also applies to
`--all-features`. An explicit `descriptor.renderer` overrides the default.

The `renderer` and `gpu_profiling` fields on `WgpuPresenterDescriptor` can
be set explicitly or inherited with `..WgpuPresenterDescriptor::new(label)`.

Replace `present_scene(scene)` and `present_scene_for_frame(scene, id)` with
`present_scene(scene, now, id)`. Pass a clock in the same time domain as the
frame opportunity, for example `host.frame_clock()` obtained before preparing
the frame. Use `prepared.render_id()` for attribution or `None` without it.

Forward both values from `Presented(timings, submission)` to
`UiHost::record_frame_submission`. The submission carries the measured buffer
wait. Hosts with presentation feedback can set `submission.presentation`
while preserving the timing. Handle `Occluded` alongside `Skipped` and
`SurfaceReconfigured` when scheduling retries.

Vello GPU rendering and the final blit share one command encoder and
submission. Vello Research submits its own rendering commands before the
blit. `UiRendererTimings::blit` measures CPU time encoding the blit.
The total includes submission and presentation overhead.

## GPU profiling

Enable the `gpu-profiling` feature and set `descriptor.gpu_profiling = true`.
Pass the render ID to associate delayed measurements with a host frame. The native hosts do this automatically with their `footfall` feature.

The presenter measures the final blit on devices with pass timestamps.
Vello GPU rendering gets a separate interval when encoder timestamps are
available. Metal on the tested Mac supports only the blit measurement.
Vello Research submits internally, so its rendering time is unavailable.
Missing measurements stay absent. GPU clock intervals have no calibrated
offset to the CPU timeline and do not tell us when the drawable appeared.

The presenter polls automatically before rendering. An idle host should call
`poll_gpu_profiles` while `needs_gpu_poll()` is true. The presenter resolves
queries in a separate submission after queue completion to avoid stale
end-of-fragment timestamps on Metal. Up to eight frames can be pending,
including at most one waiting for queue completion. A busy profiler skips
queries and lets rendering proceed.

Footfall records CPU phase scopes, GPU duration histograms and messages with
the original frame stream, generation and index. `renderer.gpu_query_skipped`
counts skipped measurements. Queue completion latency includes polling delay.

On a GPU machine, check rendered pixels and frame attribution with

```sh
cargo test -p overstory_presenter_wgpu --features gpu-profiling --lib -- --include-ignored
```

## Minimum Supported Rust Version (MSRV)

This crate has been verified to compile with **Rust 1.96** and later.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE] or <http://www.apache.org/licenses/LICENSE-2.0>), or
- MIT license ([LICENSE-MIT] or <http://opensource.org/licenses/MIT>),

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you,
as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.

## Contribution

Contributions are welcome by pull request. The [Rust code of conduct] applies.
Please feel free to add your name to the [AUTHORS] file in any substantive pull request.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you,
as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.

[LICENSE-APACHE]: https://github.com/forest-rs/overstory/blob/main/LICENSE-APACHE
[LICENSE-MIT]: https://github.com/forest-rs/overstory/blob/main/LICENSE-MIT
[Rust code of conduct]: https://www.rust-lang.org/policies/code-of-conduct
[AUTHORS]: https://github.com/forest-rs/overstory/blob/main/AUTHORS
