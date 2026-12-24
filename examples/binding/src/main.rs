// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! One source value, fanned out to several bound views.
//!
//! The slider reads and updates a single [`LocalState`]. The progress bar
//! reads the same value, and both text labels format it with [`LocalState::map`].
//!
//! Installing the default theme colors the window and text (see the `hello`
//! example), so this file has no literal colors.
//!
//! Run it with:
//!
//! ```sh
//! cargo run --bin binding
//! ```

use overstory::prelude::*;
use overstory::theme;
use overstory_app::WindowOptions;

fn main() -> overstory_app::HostResult<()> {
    overstory_app::run(
        WindowOptions::new("Overstory — Binding").initial_size(380, 360),
        build_ui,
    )
}

fn build_ui() -> Ui {
    let mut ui = Ui::new();
    ui.set_theme(theme::default_theme());

    let root = ui.root();
    ui.set_layout(
        root,
        Layout::column(0.0)
            .percent_size(1.0, 1.0)
            .align_center()
            .justify_center(),
    );

    ui.children(root).with_child(
        Panel::column(20.0).align_center().padding_all(24.0),
        |stack| {
            let amount = stack.local_state(40.0_f64);
            stack.add(Text::new("Reactive value").font_size(22.0));
            stack.add(
                Slider::new()
                    .range(0.0, 100.0)
                    .fill_width()
                    .bind_value_two_way(amount),
            );
            stack.add(
                Text::new("")
                    .font_size(15.0)
                    .bind_text(amount.map(|value| format!("{value:.0} / 100"))),
            );
            stack.add(
                ProgressBar::new()
                    .range(0.0, 100.0)
                    .bind_value(amount.binding()),
            );
            stack.add(
                Text::new("")
                    .font_size(13.0)
                    .bind_text(amount.map(|value| level_label(*value).to_string())),
            );
        },
    );

    ui
}

/// Buckets the 0–100 value into a coarse label, purely to show a binding whose
/// mapped output is a different shape than its source.
fn level_label(value: f64) -> &'static str {
    match value {
        v if v < 33.0 => "Low",
        v if v < 66.0 => "Medium",
        _ => "High",
    }
}
