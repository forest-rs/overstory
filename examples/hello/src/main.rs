// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The smallest end-to-end Overstory app.
//!
//! [`overstory_app::run`] opens the window and calls `build_ui` once. Each
//! [`Button::on_activate`] updates the count. The label reads that same
//! state through [`BindingSpecExt::bind_text`].
//!
//! Installing the default theme is enough to color the window and text: the
//! default cascade gives the root the themed `SURFACE_BG` and seeds the
//! inherited `ON_SURFACE_FG`, so neither the window background nor the labels
//! need a literal color. The card still names its own brushes — referencing
//! theme tokens from a control spec is a separate piece of work.
//!
//! Run it with:
//!
//! ```sh
//! cargo run --bin hello
//! ```

use overstory::prelude::*;
use overstory::{Brush, theme};
use overstory_app::WindowOptions;

// The card chrome is still authored as explicit brushes; everything else
// (window surface, heading, label) comes from the installed theme.
const CARD_BG: Color = Color::from_rgba8(0x1d, 0x20, 0x2a, 0xff);
const CARD_BORDER: Color = Color::from_rgba8(0x3a, 0x3f, 0x52, 0xff);

fn main() -> overstory_app::HostResult<()> {
    overstory_app::run(
        WindowOptions::new("Overstory — Hello").initial_size(420, 320),
        build_ui,
    )
}

/// Builds the retained UI tree. Called once, after the window and GPU surface
/// exist.
fn build_ui() -> Ui {
    let mut ui = Ui::new();
    // Installs the default palette. The default cascade resolves the root's
    // window background and the inherited text foreground from it.
    ui.set_theme(theme::default_theme());

    // The root fills the window; center its single child on both axes.
    let root = ui.root();
    ui.set_layout(
        root,
        Layout::column(0.0)
            .percent_size(1.0, 1.0)
            .align_center()
            .justify_center(),
    );

    // A content-sized card stacking the heading, the live count, and a button.
    ui.children(root).with_child(
        Panel::column(16.0)
            .align_center()
            .padding_all(28.0)
            .background(Brush::from(CARD_BG))
            .border_brush(Brush::from(CARD_BORDER))
            .border_width(1.0)
            .corner_radius(16.0),
        |card| {
            let count = card.local_state(0_u32);
            card.add(Text::new("Hello, Overstory").font_size(24.0));
            card.add(
                Text::new("")
                    .font_size(15.0)
                    .bind_text(count.map(|n| format!("Clicks: {n}"))),
            );
            card.add(
                Button::new("Click me")
                    .font_size(15.0)
                    .layout(Layout::new().logical_size(160.0, 36.0))
                    .on_activate(move |ui, _| {
                        count.update(ui, |n| *n += 1);
                    }),
            );
        },
    );

    ui
}
