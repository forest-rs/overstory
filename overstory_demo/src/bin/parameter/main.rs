// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! One application model for a custom knob and a stock slider.
//! Run with `cargo run -p overstory_demo --bin parameter`.

mod knob;
#[cfg(test)]
mod tests;

use knob::{DEFAULT_HZ, Knob};
use overstory::controls::button::TYPE_BUTTON;
use overstory::controls::edit::{EditPhase, ValueEdit};
use overstory::controls::slider::set_slider_value;
use overstory::controls::text_input::{
    TextInputSubmitAction, set_text_input_text, text_input_text,
};
use overstory::motion::Transitions;
use overstory::prelude::*;
use overstory::style::{StyleBuilder, StyleCascadeBuilder, StyleOrigin, SurfaceStyleExt};
use overstory::{ActionSender, selectors, theme};

const MINT: Color = Color::from_rgb8(103, 235, 192);
const GOLD: Color = Color::from_rgb8(255, 181, 99);
const MUTED: Color = Color::from_rgb8(172, 186, 198);
const DEPTH: f64 = 0.18;

fn main() -> overstory_app::HostResult<()> {
    overstory_app::run(
        overstory_app::WindowOptions::new("Overstory · Filter").initial_size(480, 640),
        || build().0,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Parameter {
    Cutoff,
    Depth,
}

enum Action {
    Edit(Parameter, ValueEdit<f64>),
    SetCutoff(Option<f64>),
    Undo,
    Redo,
    Recall,
}

struct Change {
    parameter: Parameter,
    before: f64,
    after: f64,
}

struct Patch {
    hz: f64,
    depth: f64,
    preview: Option<Parameter>,
    undo: Vec<Change>,
    redo: Vec<Change>,
}

// The patch owns the values. These handles project them into the retained UI.
#[derive(Clone)]
struct View {
    knob: ElementRef<Knob>,
    depth: ElementRef<Slider>,
    entry: ElementRef<TextInput>,
    set: ElementRef<Button>,
    undo: ElementRef<Button>,
    redo: ElementRef<Button>,
    amount: LocalState<String>,
    status: LocalState<String>,
}

impl Patch {
    fn record(&mut self, parameter: Parameter, before: f64, after: f64) {
        if before != after {
            self.undo.push(Change {
                parameter,
                before,
                after,
            });
            self.redo.clear();
        }
    }

    fn update(&mut self, ui: &mut Ui, view: &View, action: Action) {
        let status = match action {
            Action::Edit(parameter, edit) => {
                let status = match edit.phase {
                    EditPhase::Began => return,
                    EditPhase::Preview => {
                        self.project(ui, view, parameter, edit.value);
                        if self.preview.replace(parameter) == Some(parameter) {
                            return;
                        }
                        view.status.set(ui, "Editing".into());
                        self.sync_controls(ui, view);
                        return;
                    }
                    EditPhase::Committed => {
                        self.record(parameter, edit.initial_value, edit.value);
                        "Ready"
                    }
                    EditPhase::Cancelled => "Cancelled",
                    EditPhase::Superseded => "External change",
                };
                if self.preview == Some(parameter) {
                    self.preview = None;
                }
                if edit.phase != EditPhase::Superseded {
                    self.project(ui, view, parameter, edit.value);
                }
                status
            }
            Action::Undo | Action::Redo | Action::SetCutoff(_) if self.preview.is_some() => return,
            Action::SetCutoff(Some(hz)) => {
                self.record(Parameter::Cutoff, self.hz, hz);
                self.project(ui, view, Parameter::Cutoff, hz);
                if let Some(id) = view.entry.resolve(ui) {
                    set_text_input_text(ui, id, "");
                }
                ui.set_focus(view.knob.resolve(ui));
                "Ready"
            }
            Action::SetCutoff(None) => {
                ui.set_focus(view.entry.resolve(ui));
                "Enter 20 Hz to 20 kHz"
            }
            Action::Undo => {
                let Some(change) = self.undo.pop() else {
                    return;
                };
                self.project(ui, view, change.parameter, change.before);
                self.redo.push(change);
                "Undone"
            }
            Action::Redo => {
                let Some(change) = self.redo.pop() else {
                    return;
                };
                self.project(ui, view, change.parameter, change.after);
                self.undo.push(change);
                "Redone"
            }
            Action::Recall => {
                // Host automation replaces cutoff history, leaving modulation alone.
                self.undo.retain(|c| c.parameter != Parameter::Cutoff);
                self.redo.retain(|c| c.parameter != Parameter::Cutoff);
                let target = if self.hz < 2_000. { 4_800. } else { 240. };
                self.project(ui, view, Parameter::Cutoff, target);
                "External change"
            }
        };
        view.status.set(ui, status.into());
        self.sync_controls(ui, view);
    }

    fn sync_controls(&self, ui: &mut Ui, view: &View) {
        let idle = self.preview.is_none();
        for (control, enabled) in [
            (view.undo.resolve(ui), idle && !self.undo.is_empty()),
            (view.redo.resolve(ui), idle && !self.redo.is_empty()),
            (view.entry.resolve(ui), idle),
            (view.set.resolve(ui), idle),
        ] {
            if let Some(id) = control
                && ui.is_enabled(id) != enabled
            {
                ui.set_enabled(id, enabled);
            }
        }
    }

    fn project(&mut self, ui: &mut Ui, view: &View, parameter: Parameter, value: f64) {
        match parameter {
            Parameter::Cutoff if self.hz != value => {
                self.hz = value;
                let prop = ui.properties().value;
                if let Some(id) = view.knob.resolve(ui)
                    && ui.resolved_value(id, prop) != Some(value)
                {
                    ui.set_local(id, prop, value);
                }
            }
            Parameter::Depth if self.depth != value => {
                self.depth = value;
                view.amount.set(ui, amount(value));
                if let Some(id) = view.depth.resolve(ui)
                    && ui.resolved_value(id, ui.properties().value) != Some(value)
                {
                    set_slider_value(ui, id, value);
                }
            }
            _ => {}
        }
    }
}

fn parse_frequency(text: &str) -> Option<f64> {
    let text = text.trim().to_ascii_lowercase();
    let hz = if let Some(khz) = text.strip_suffix("khz") {
        khz.trim_end().parse::<f64>().ok()? * 1_000.
    } else {
        text.strip_suffix("hz")
            .unwrap_or(&text)
            .trim_end()
            .parse()
            .ok()?
    };
    (knob::MIN..=knob::MAX).contains(&hz).then_some(hz)
}

fn frequency(hz: f64) -> String {
    if hz >= 1_000. {
        format!("{:.4} kHz", hz / 1_000.)
    } else {
        format!("{hz:.1} Hz")
    }
}

fn amount(depth: f64) -> String {
    format!("Modulation    ± {:.0}%", depth * 100.)
}

fn build() -> (Ui, View, ActionSender<Action>) {
    let mut ui = Ui::new();
    ui.set_theme(theme::default_theme());
    let props = ui.properties();
    // Keep button state changes instantaneous so a drag only repaints the dial
    // once the controls have switched into editing mode.
    let buttons = StyleBuilder::new()
        .set(props.transitions, Transitions::new())
        .set(props.font_size, 15.)
        .padding_xy(props, 22., 11.)
        .corner_radius(props, 8.)
        .build();
    ui.set_cascade(
        StyleCascadeBuilder::new()
            .push_rule(StyleOrigin::Base, selectors::type_tag(TYPE_BUTTON), buttons)
            .build(),
    );
    let mut patch = Patch {
        hz: DEFAULT_HZ,
        depth: DEPTH,
        preview: None,
        undo: Vec::new(),
        redo: Vec::new(),
    };
    let view = View {
        knob: ElementRef::new(),
        depth: ElementRef::new(),
        entry: ElementRef::new(),
        set: ElementRef::new(),
        undo: ElementRef::new(),
        redo: ElementRef::new(),
        amount: ui.local_state(amount(patch.depth)),
        status: ui.local_state("Ready".to_string()),
    };
    let target = view.clone();
    let actions = ui.action_handler(move |ui, action, _| patch.update(ui, &target, action));
    let root = ui.root();
    ui.set_layout(
        root,
        Layout::column(0.)
            .percent_size(1., 1.)
            .align_center()
            .justify_center(),
    );
    ui.children(root).with_child(
        Panel::column(10.)
            .align_center()
            .padding_xy(32., 24.)
            .background(overstory::Brush::from(Color::from_rgb8(24, 30, 40)))
            .border_brush(overstory::Brush::from(Color::from_rgb8(60, 71, 87)))
            .border_width(1.)
            .corner_radius(20.),
        |card| {
            card.add(Text::new("FILTER CUTOFF").font_size(14.).foreground(MUTED));
            card.add(
                Knob::new(
                    view.depth.clone(),
                    actions.callback(|edit| Action::Edit(Parameter::Cutoff, edit)),
                )
                .reference(view.knob.clone()),
            );
            card.with_child(Panel::row(10.).align_center(), |row| {
                let enter = actions.clone();
                let status = view.status;
                let input = row.add(
                    TextInput::new()
                        .width(165.)
                        .placeholder("Hz or kHz")
                        .on_submit(move |ui, event| {
                            let hz = parse_frequency(event.text());
                            enter.send(ui, Action::SetCutoff(hz));
                            if hz.is_some() {
                                TextInputSubmitAction::Keep
                            } else {
                                TextInputSubmitAction::Retry
                            }
                        })
                        .on_edit_rejected(move |ui, _| {
                            status.set(ui, "Ready".into());
                        })
                        .reference(view.entry.clone()),
                );
                let set = actions.clone();
                row.add(
                    Button::new("Set cutoff")
                        .on_activate(move |ui, _| {
                            let hz = text_input_text(ui, input)
                                .as_deref()
                                .and_then(parse_frequency);
                            set.send(ui, Action::SetCutoff(hz));
                        })
                        .reference(view.set.clone()),
                );
            });
            card.add(
                Text::new("")
                    .font_size(14.)
                    .foreground(GOLD)
                    .bind_text(view.amount.binding()),
            );
            card.add(
                Slider::new()
                    .range(0., 1.)
                    .value(DEPTH)
                    .fill_width()
                    .on_edit(actions.callback(|edit| Action::Edit(Parameter::Depth, edit)))
                    .reference(view.depth.clone()),
            );
            card.with_child(Panel::row(10.).align_center(), |buttons| {
                buttons.add(
                    Button::new("Undo")
                        .on_activate(actions.callback(|_| Action::Undo))
                        .reference(view.undo.clone()),
                );
                buttons.add(
                    Button::new("Redo")
                        .on_activate(actions.callback(|_| Action::Redo))
                        .reference(view.redo.clone()),
                );
                buttons
                    .add(Button::new("Recall").on_activate(actions.callback(|_| Action::Recall)));
            });
            card.add(
                Text::new("")
                    .font_size(13.)
                    .foreground(MUTED)
                    .bind_text(view.status.binding()),
            );
            card.add(
                Text::new("Drag up or down   ·   Shift for fine adjustment")
                    .font_size(13.)
                    .foreground(MUTED),
            );
            card.add(
                Text::new("Double-click to reset   ·   Esc to cancel")
                    .font_size(13.)
                    .foreground(MUTED),
            );
        },
    );
    for button in [&view.undo, &view.redo] {
        if let Some(id) = button.resolve(&ui) {
            ui.set_enabled(id, false);
        }
    }
    (ui, view, actions)
}
