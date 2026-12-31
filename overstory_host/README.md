<div align="center">

# Overstory Host

**Platform-neutral runtime helpers for driving an Overstory `Ui`.**

[![Latest published version.](https://img.shields.io/crates/v/overstory_host.svg)](https://crates.io/crates/overstory_host)
[![Documentation build status.](https://img.shields.io/docsrs/overstory_host.svg)](https://docs.rs/overstory_host)
[![Apache 2.0 or MIT license.](https://img.shields.io/badge/license-Apache--2.0_OR_MIT-blue.svg)](#license)

</div>

<!-- We use cargo-rdme to update the README with the contents of lib.rs.
To edit the following section, update it in lib.rs, then run:
cargo rdme --workspace-project=overstory_host --heading-base-level=0
Full documentation at https://github.com/orium/cargo-rdme -->

<!-- Intra-doc links used in lib.rs may be evaluated here. -->

<!-- cargo-rdme start -->

Runtime helpers for driving an [`overstory::Ui`] outside of a
particular platform windowing backend.

This crate owns the reusable mechanics that every native Overstory
host needs: monotonic timer time, timer wakeup calculation, normalized
pointer/key dispatch, cursor intent tracking, layout, and preparation of
an `imaging` scene for a physical render target. Window creation, event
loop ownership, and GPU presentation are intentionally left to backend
crates such as `overstory_host_winit`.

<!-- cargo-rdme end -->

## When To Use It

Use `overstory_host` when you are building a backend host and want one place for
the shared mechanics every host needs:

- pump retained UI timers from a monotonic host clock;
- dispatch normalized `ui-events` pointer and keyboard input;
- track cursor intent reported by the UI tree;
- compute layout and refresh the UI's dirty surfaces;
- compose the UI's retained scenes into an `imaging` scene for a physical target.

If you want to run a native desktop app directly, use
[`overstory_host_winit`](../overstory_host_winit/) instead.

## Example

```rust
use overstory::Ui;
use overstory_host::{FrameViewport, UiHost};

let mut host = UiHost::new(Ui::new());
let viewport = FrameViewport::from_physical_size(1280, 720, 2.0);
let _scene = host.prepare_frame(viewport);
```

## Frame timing and capture

Use `UiHost::prepare_synchronous_frame` when the platform needs a buffer
before it can send a callback, such as the first Wayland commit or a resize.
Pass real display opportunities to `prepare_requested_frame`. When
`next_frame_wake()` returns `FrameWait::Until`, wake at the deadline and
call `prepare_pending_frame` with the current host time. Check the next wake
again after an expired plan so the restored demand gets a fresh tick.

The optional `footfall` feature connects `frameclock_footfall`. Install a
Footfall 0.2 backend in the application to record every frame opportunity,
including ticks that only deliver feedback. Captures include numbered CPU
frames, scheduler plans and resolved timing summaries, including expiry,
discards and any buffer waits reported by the host.

Each host gets a distinct frame stream. At the first frame or opportunity, Overstory
aligns the window's local clock to the shared capture clock with
`Recorder::with_clock_anchor`. Frameclock applies that offset to later ticks
and delayed reports. The first alignment uses the host dispatch time, so
it cannot recover any delay before that first dispatch.

Upgrade the application backend and analysis tools together to Footfall 0.2.
The application and recorder must share one copy of `footfall_core`.

When migrating to the pinned Frameclock revision, construct scheduler configs
with `Timebase::NANOS`. `pending_frame_start()` now reports timer wakes only;
use `needs_frame_tick()` to keep native callbacks alive for tick-started cadence
waits and deferred feedback. Display-link hosts use the adapter's explicit
start-at-tick hints instead of a one-refresh artificial start margin.

For a callback-driven host, `render_requested_frame` pairs preparation with
submission or discard. Return `Ok(None)` when the surface is unavailable and
schedule a retry. The host restores the original demand. A renderer error
discards the frame and propagates to the caller.

Pass `PreparedFrame::render_id()` to the renderer in place of converting
`frame_number()`. It carries the stream, generation and index when `footfall`
is enabled and the frame has a scheduler plan. Otherwise it returns `None`.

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
