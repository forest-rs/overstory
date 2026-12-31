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

The workspace pins Frameclock to `forest-rs/frameclock` revision `d0a7521`
and uses published Footfall 0.2.0. Rendering uses Imaging 0.0.3 with its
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

Use `footfall analyze pacing <path>` from Footfall 0.2 to inspect the
opportunities offered by the host, scheduler plans and submission deadlines.
Apple/wgpu supplies commit timing. The `footfall` feature also
records renderer CPU scopes, supported GPU timestamp durations, and messages
attributed to their original frames. GPU durations appear in
`footfall analyze summary`. Their clock has no calibration to the CPU timeline.
On Metal, only the final blit currently has GPU timestamps. Queue completion
observation includes polling delay. Actual Metal drawable presentation feedback
is still unavailable.

## Parameter editing

Run `cargo run -p overstory_demo --bin parameter` for a filter control built
with the public widget API. Drag vertically to change cutoff, hold Shift for
fine adjustments, press Escape to cancel or double-click to reset. The orange
arc shows the modulation range set by the slider. Arrow keys and accessibility
actions edit the same parameter. Type a value from 20 Hz to 20 kHz and press
Enter or click Set cutoff. A bare number means Hz. Invalid submissions leave
the draft available for correction and the cutoff unchanged.

One action handler owns the values and history. Undo and Redo operate on
whole gestures. Cancelling a preview preserves redo. Recall simulates a host
update that replaces cutoff history while preserving modulation edits.

The knob shapes its readout with `PaintContext::shape_text` and draws it on
the dial surface. Its accessible value uses the same formatter. The modulation
arc reads the slider's value during paint. To inspect why changing that value
repaints the knob, call `ui.input_readers(slider, ui.properties().value)`
after the first frame. The demo tests verify the slider's arrangement dependency,
the knob's paint dependency and the surfaces updated during a drag.

## License

Licensed under either Apache-2.0 or MIT, at your option. See the repository root
for license details.
