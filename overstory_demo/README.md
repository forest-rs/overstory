# overstory_demo

`overstory_demo` is a native control-gallery app for exercising the current
Overstory control set. It is intentionally practical rather than minimal: the
demo uses real controls, default templates, styled parts, routed input, timers,
focus, popups, tooltips, scrolling, overlays, and presentation transitions
together.

Run it with:

```sh
cargo run -p overstory_demo
```

The demo currently shows:

- external `overstory_controls` with interactive semantic-state scenarios;
- text input, buttons, checkboxes, toggle switches, sliders, progress bars, and
  spinners;
- list selection and scrolling;
- splitter-driven resizing;
- style-authored color, opacity, border, retargeting, and layer-offset motion;
- routed click, pointer, key, focus, drag, and timer behavior;
- popup and tooltip overlays through the native host.

This crate is not a stable example API. It is a working surface for proving that
the public control-building path feels coherent.

## Frameclock release exercise

The workspace pins Frameclock to `forest-rs/frameclock` revision `f12fbc0`
and uses published Footfall 0.1.0. Rendering uses Imaging 0.0.3 with its
0.0.4 adapters and wgpu 30.0.2. The default renderer is `imaging_vello_gpu`.
Add `classic-vello` to compare Vello Research against Vello GPU with the
same application.

On macOS, exercise the native display-link path with:

```sh
OVERSTORY_CAPTURE=/tmp/overstory-appkit.footfall cargo run -p overstory_demo --no-default-features --features appkit-host,footfall
```

For the winit pacing-only path:

```sh
OVERSTORY_CAPTURE=/tmp/overstory-winit.footfall cargo run -p overstory_demo --features footfall
```

The capture path must be new. Exercise Motion, scrolling, resizing, controls,
and the in-process inspector, then close the window to finish the capture.
The worker writes newer events every 250 ms and reports events missed by its
bounded runtime buffer. Without `OVERSTORY_CAPTURE`, no backend is installed.

Analyze the file with the Footfall CLI (`footfall analyze pacing <path>`). Apple/wgpu
currently supplies commit timing, so these captures can diagnose frame work,
submission deadlines, and scheduler decisions. The `footfall` feature also
records renderer CPU scopes, supported GPU timestamp durations, and messages
attributed to their original frames. GPU durations appear in
`footfall analyze summary`. Their clock has no calibration to the CPU timeline.
On Metal, only the final blit currently has GPU timestamps. Queue completion
observation includes polling delay. Actual Metal drawable presentation feedback
is still unavailable.

## License

Licensed under either Apache-2.0 or MIT, at your option. See the repository root
for license details.
