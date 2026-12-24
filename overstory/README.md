<div align="center">

# Overstory

**Retained UI toolkit core for forest-rs.**

[![Latest published version.](https://img.shields.io/crates/v/overstory.svg)](https://crates.io/crates/overstory)
[![Documentation build status.](https://img.shields.io/docsrs/overstory.svg)](https://docs.rs/overstory)
[![Apache 2.0 or MIT license.](https://img.shields.io/badge/license-Apache--2.0_OR_MIT-blue.svg)](#license)

</div>

<!-- We use cargo-rdme to update the README with the contents of lib.rs.
To edit the following section, update it in lib.rs, then run:
cargo rdme --workspace-project=overstory --heading-base-level=0
Full documentation at https://github.com/orium/cargo-rdme -->

<!-- Intra-doc links used in lib.rs may be evaluated here. -->

<!-- cargo-rdme start -->

Build retained interfaces with controls, scoped children and typed state.

Start with [`prelude`]. Build the tree once and bind values that change.
A [`View`] can build a reusable section and return handles to its controls.

```rust
use overstory::prelude::*;

let mut ui = Ui::new();
let count = ui.local_state(0_u32);
ui.children(ui.root()).with_child(Panel::column(12.0), |column| {
    column.add(Text::new("").bind_text(count.map(|n| format!("Clicks: {n}"))));
    column.add(Button::new("Click me").on_activate(move |ui, _| {
        count.update(ui, |n| *n += 1);
    }));
});
```

[`Ui::children`] scopes a builder to an existing parent. Use [`ChildUi::add`]
for one control, [`ChildUi::with_child`] for a nested group and
[`ChildUi::content`] for a control's content slot. Return [`ChildUi::parent`]
from a group to keep its [`ElementId`].

# Focused imports

- [`controls`] groups events, operations and template parts by control.
- [`binding`] connects local state and external data to properties.
- [`style`], [`theme`] and [`template`] customize control appearance.
- [`layouts`] and [`motion`] provide layout and animation details.
- [`inspection`] and [`diagnostics`] expose retained state and frame work.

Implement [`AppendSpec`] for a new builder and [`Widget`] for custom
retained behavior. [`Ui::append`] accepts an explicit parent.

# Semantic callback ordering

Control callbacks run after the emitting widget has been restored to its
retained element. For callbacks caused by routed input, Overstory first
completes the route and its toolkit behavior. Delivery is still synchronous:
callbacks and any nested semantic changes settle before the outer dispatch or
direct mutation returns.

Nested callbacks are delivered in FIFO order. A pending callback is discarded
if its emitting element is removed or no longer has a widget before delivery.
Reparenting does not cancel it. Repeated callbacks that do not converge panic
at a bounded dispatch budget instead of leaving a synchronous operation only
partially settled.

<!-- cargo-rdme end -->

## Minimum supported Rust Version (MSRV)

This crate has been verified to compile with **Rust 1.92** and later.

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
