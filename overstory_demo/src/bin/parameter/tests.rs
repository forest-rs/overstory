// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use overstory::accesskit::{Action as AccessAction, ActionData, ActionRequest, Role, TreeId};
use peniko::kurbo::Point;
use ui_events::keyboard::{Code, Key, KeyboardEvent, Modifiers, NamedKey};
use ui_events::pointer::{
    PointerButton, PointerButtonEvent, PointerButtons, PointerEvent, PointerId, PointerInfo,
    PointerState, PointerType, PointerUpdate,
};

use ui_events::text::TextInputEvent;

use super::*;

struct Rig {
    ui: Ui,
    view: View,
    actions: ActionSender<Action>,
    id: ElementId,
    origin: Point,
    time: u64,
}

const MOUSE: PointerInfo = PointerInfo {
    pointer_id: Some(PointerId::PRIMARY),
    persistent_device_id: None,
    pointer_type: PointerType::Mouse,
};

impl Rig {
    fn new() -> Self {
        let (mut ui, view, actions) = build();
        ui.compute_layout(Size::new(480., 640.));
        ui.refresh_presentation_surfaces();
        let id = view.knob.resolve(&ui).unwrap();
        let origin = ui.effective_bounds(id).center();
        Self {
            ui,
            view,
            actions,
            id,
            origin,
            time: 0,
        }
    }

    fn state(&mut self, dy: f64, pressed: bool) -> PointerState {
        self.time += 10_000_000;
        let mut buttons = PointerButtons::new();
        if pressed {
            buttons.insert(PointerButton::Primary);
        }
        let mut state = PointerState {
            time: self.time,
            buttons,
            ..PointerState::default()
        };
        state.position.x = self.origin.x;
        state.position.y = self.origin.y + dy;
        state
    }

    fn button(&mut self, dy: f64, down: bool, count: u8) {
        let mut state = self.state(dy, down);
        state.count = count;
        let event = PointerButtonEvent {
            pointer: MOUSE,
            button: Some(PointerButton::Primary),
            state,
        };
        let result = self.ui.dispatch_pointer_event(&if down {
            PointerEvent::Down(event)
        } else {
            PointerEvent::Up(event)
        });
        if down {
            assert!(result.press_changed);
        }
    }

    fn drag(&mut self, dy: f64, fine: bool) {
        let mut current = self.state(dy, true);
        if fine {
            current.modifiers = Modifiers::SHIFT;
        }
        self.ui
            .dispatch_pointer_event(&PointerEvent::Move(PointerUpdate {
                pointer: MOUSE,
                current,
                coalesced: Vec::new(),
                predicted: Vec::new(),
            }));
    }

    fn hz(&self) -> f64 {
        self.ui
            .resolved_value(self.id, self.ui.properties().value)
            .unwrap()
    }

    fn accessible_frequency(&self) -> String {
        self.ui
            .accesskit_tree_update()
            .nodes
            .into_iter()
            .find(|(_, node)| node.role() == Role::Slider)
            .unwrap()
            .1
            .value()
            .unwrap()
            .to_owned()
    }

    fn undo_enabled(&self) -> bool {
        self.ui
            .is_enabled(self.view.undo.resolve(&self.ui).unwrap())
    }

    fn action(&mut self, action: Action) {
        self.actions.send(&mut self.ui, action);
    }
}

#[test]
fn fine_adjustment_changes_sensitivity_mid_drag_and_commits_one_undo() {
    let mut r = Rig::new();
    r.button(0., true, 1);
    r.drag(-18., false);
    let coarse = r.hz();
    assert!((coarse / DEFAULT_HZ - 10_f64.powf(0.3)).abs() < 1e-9);
    r.drag(-36., true);
    assert!((r.hz() / coarse - 10_f64.powf(0.03)).abs() < 1e-9);
    assert_eq!(r.accessible_frequency(), frequency(r.hz()));
    assert!(!r.undo_enabled());
    r.button(-36., false, 1);
    assert!(r.undo_enabled());
    assert!(r.ui.pointer_capture().is_none());
    let undo = r.view.undo.resolve(&r.ui).unwrap();
    r.ui.synthesize_click(undo, r.ui.effective_bounds(undo).center());
    assert_eq!(r.hz(), DEFAULT_HZ);
    assert!(!r.undo_enabled());
}

#[test]
fn escape_and_contact_loss_cancel_but_external_updates_win() {
    let mut r = Rig::new();
    r.button(0., true, 1);
    r.drag(25., false);
    assert!(
        r.ui.dispatch_key(&KeyboardEvent::key_down(
            Key::Named(NamedKey::Escape),
            Code::Escape
        ))
        .handled
    );
    r.button(25., false, 1);
    assert_eq!(r.hz(), DEFAULT_HZ);
    assert!(!r.undo_enabled());

    r.button(0., true, 1);
    r.drag(-20., false);
    r.ui.dispatch_pointer_event(&PointerEvent::Cancel(MOUSE));
    assert_eq!(r.hz(), DEFAULT_HZ);
    assert!(!r.undo_enabled());

    r.button(0., true, 1);
    r.drag(20., false);
    r.action(Action::Recall);
    r.drag(25., false);
    r.button(25., false, 1);
    assert_eq!(r.hz(), 4_800.);
    assert_eq!(r.accessible_frequency(), frequency(4_800.));
    assert!(!r.undo_enabled());
}

#[test]
fn keyboard_and_double_click_are_independent_edits() {
    let mut r = Rig::new();
    r.ui.set_focus(Some(r.id));
    assert!(
        r.ui.dispatch_key(&KeyboardEvent::key_down(
            Key::Named(NamedKey::End),
            Code::End
        ))
        .handled
    );
    assert_eq!(r.hz(), 20_000.);
    for count in [1, 2] {
        r.button(0., true, count);
        r.button(0., false, count);
    }
    assert_eq!(r.hz(), DEFAULT_HZ);
    r.action(Action::Undo);
    assert_eq!(r.hz(), 20_000.);
    r.action(Action::Undo);
    assert_eq!(r.hz(), DEFAULT_HZ);
    assert!(!r.undo_enabled());
}

#[test]
fn accesskit_edits_hertz_and_the_stock_slider_changes_only_modulation() {
    let mut r = Rig::new();
    let tree = r.ui.accesskit_tree_update();
    let mut sliders = tree
        .nodes
        .iter()
        .filter(|(_, node)| node.role() == Role::Slider);
    let (cutoff, node) = sliders.next().unwrap();
    let (depth, _) = sliders.next().unwrap();
    assert_eq!(node.numeric_value(), Some(DEFAULT_HZ));
    assert_eq!(node.min_numeric_value(), Some(20.));
    assert_eq!(node.max_numeric_value(), Some(20_000.));
    let set = |target_node, value| ActionRequest {
        target_tree: TreeId::ROOT,
        target_node,
        action: AccessAction::SetValue,
        data: Some(ActionData::NumericValue(value)),
    };
    assert!(!r.ui.handle_accesskit_action(&set(*cutoff, f64::NAN)));
    assert!(r.ui.handle_accesskit_action(&set(*cutoff, 660.)));
    assert_eq!(r.hz(), 660.);
    let slider = r.view.depth.resolve(&r.ui).unwrap();
    let value = r.ui.properties().value;
    let readers = r.ui.input_readers(slider, value);
    use overstory::inspection::WidgetPhase;
    assert!(readers.contains(&(r.id, WidgetPhase::Paint)));
    assert!(readers.contains(&(slider, WidgetPhase::Arrange)));
    r.ui.compute_layout(Size::new(480., 640.));
    r.ui.refresh_presentation_surfaces();
    assert!(r.ui.handle_accesskit_action(&set(*depth, 0.4)));
    assert!(
        r.ui.invalidation()
            .is_invalidated(r.id, overstory::channels::PAINT)
    );
    assert_eq!(r.ui.resolved_value(slider, value), Some(0.4));
    assert_eq!(r.hz(), 660.);
    r.action(Action::Undo);
    assert_eq!(r.ui.resolved_value(slider, value), Some(DEPTH));
    assert_eq!(r.hz(), 660.);
    r.action(Action::Undo);
    assert_eq!(r.hz(), DEFAULT_HZ);
}

#[test]
fn previews_repaint_the_same_knob_surface_and_leave_the_slider_clean() {
    let mut r = Rig::new();
    let slider = r.view.depth.resolve(&r.ui).unwrap();
    let before = r.ui.inspection_snapshot().composition;
    let surface = |id| {
        before
            .layers
            .iter()
            .find(|layer| layer.element == Some(id))
            .and_then(|layer| layer.surface)
            .unwrap()
    };
    let knob_surface = surface(r.id);
    let thumb =
        r.ui.slot(slider, overstory::controls::slider::SLOT_SLIDER_THUMB)
            .unwrap();
    let thumb_surface = surface(thumb);
    r.button(0., true, 1);
    for dy in [-5., -10., -15.] {
        r.ui.reset_frame_stats();
        r.drag(dy, false);
        r.ui.compute_layout(Size::new(480., 640.));
        r.ui.refresh_presentation_surfaces();
        let after = r.ui.inspection_snapshot().composition;
        // The first preview changes the editing status and focus too.
        if dy != -5. {
            assert_eq!(r.ui.frame_stats().layout_passes, 0);
            assert_eq!(after.updated_surfaces, [knob_surface]);
        }
        assert_eq!(before.surfaces, after.surfaces);
        assert!(after.updated_surfaces.contains(&knob_surface));
        assert!(!after.updated_surfaces.contains(&thumb_surface));
        assert!(after.updated_surfaces.len() < after.surfaces.len());
    }
    r.button(-15., false, 1);
    r.ui.compute_layout(Size::new(480., 640.));
    r.ui.refresh_presentation_surfaces();
    r.ui.refresh_presentation_surfaces();
    assert_eq!(r.ui.composition_surface_updates().count(), 0);
}

#[test]
fn accesskit_during_a_drag_closes_the_preview_before_the_discrete_edit() {
    let mut r = Rig::new();
    let tree = r.ui.accesskit_tree_update();
    let (cutoff, _) = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::Slider)
        .unwrap();
    r.button(0., true, 1);
    r.drag(-24., false);
    let preview = r.hz();
    assert_ne!(preview, DEFAULT_HZ);
    assert!(r.ui.handle_accesskit_action(&ActionRequest {
        target_tree: TreeId::ROOT,
        target_node: *cutoff,
        action: AccessAction::SetValue,
        data: Some(ActionData::NumericValue(500.)),
    }));
    assert!(r.ui.pointer_capture().is_none());
    r.drag(-32., false);
    r.button(-32., false, 1);
    assert_eq!(r.hz(), 500.);
    r.action(Action::Undo);
    assert_eq!(r.hz(), preview);
    r.action(Action::Undo);
    assert_eq!(r.hz(), DEFAULT_HZ);
    assert!(!r.undo_enabled());
}

#[test]
fn returning_to_the_start_at_fine_speed_does_not_create_undo_history() {
    let mut r = Rig::new();
    r.button(0., true, 1);
    r.drag(-12., false);
    assert!(r.hz() > DEFAULT_HZ);
    // Fine adjustment needs ten times as much travel to undo the coarse move.
    r.drag(108., true);
    r.button(108., false, 1);
    assert_eq!(r.hz(), DEFAULT_HZ);
    assert_eq!(r.view.status.get(&r.ui).unwrap(), "Ready");
    assert!(!r.undo_enabled());
}

#[test]
fn an_intercepted_release_rolls_back_the_preview() {
    let mut r = Rig::new();
    r.ui.events(r.id)
        .pointer(overstory::PointerEventKind::Up, |_, event| {
            event.mark_handled();
        });
    r.button(0., true, 1);
    r.drag(-20., false);
    assert!(r.hz() > DEFAULT_HZ);
    r.button(-20., false, 1);
    assert_eq!(r.hz(), DEFAULT_HZ);
    assert_eq!(r.view.status.get(&r.ui).unwrap(), "Cancelled");
    assert!(r.ui.pointer_capture().is_none());
    assert!(!r.undo_enabled());
}

#[test]
fn cancelled_previews_keep_redo_and_new_commits_replace_it() {
    let mut r = Rig::new();
    r.button(0., true, 1);
    r.drag(-12., false);
    r.button(-12., false, 1);
    let committed = r.hz();
    r.action(Action::Undo);
    let redo = r.view.redo.resolve(&r.ui).unwrap();
    assert!(r.ui.is_enabled(redo));

    r.button(0., true, 1);
    r.drag(15., false);
    let preview = r.hz();
    assert!(!r.ui.is_enabled(redo));
    r.action(Action::Redo);
    assert_eq!(r.hz(), preview);
    r.ui.dispatch_pointer_event(&PointerEvent::Cancel(MOUSE));
    assert_eq!(r.hz(), DEFAULT_HZ);
    assert!(r.ui.is_enabled(redo));
    r.ui.synthesize_click(redo, r.ui.effective_bounds(redo).center());
    assert_eq!(r.hz(), committed);

    r.action(Action::Undo);
    r.button(0., true, 1);
    r.drag(10., false);
    r.button(10., false, 1);
    assert!(r.hz() < DEFAULT_HZ);
    assert!(!r.ui.is_enabled(redo));
}

#[test]
fn automation_discards_only_cutoff_history_in_both_directions() {
    let mut r = Rig::new();
    let depth = r.view.depth.resolve(&r.ui).unwrap();
    let value = r.ui.properties().value;
    for id in [r.id, depth, r.id] {
        r.ui.set_focus(Some(id));
        assert!(
            r.ui.dispatch_key(&KeyboardEvent::key_down(
                Key::Named(NamedKey::ArrowUp),
                Code::ArrowUp,
            ))
            .handled
        );
    }
    let changed = r.ui.resolved_value(depth, value).unwrap();
    assert_ne!(changed, DEPTH);
    r.action(Action::Undo);
    r.action(Action::Recall);
    assert_eq!(r.hz(), 4_800.);
    assert!(!r.ui.is_enabled(r.view.redo.resolve(&r.ui).unwrap()));
    r.action(Action::Undo);
    assert_eq!(r.ui.resolved_value(depth, value), Some(DEPTH));
    assert!(!r.undo_enabled());
    r.action(Action::Recall);
    r.action(Action::Redo);
    assert_eq!(r.ui.resolved_value(depth, value), Some(changed));
    assert_eq!(r.hz(), 240.);
}

#[test]
fn frequency_input_requires_a_finite_value_in_range() {
    assert_eq!(parse_frequency(" 20hz "), Some(20.));
    assert_eq!(parse_frequency("20 KHZ"), Some(20_000.));
    assert_eq!(parse_frequency("440.25"), Some(440.25));
    for invalid in [
        "",
        "NaN",
        "inf",
        "1e400",
        "-10",
        "0.019 kHz",
        "20.01kHz",
        "440 Hz Hz",
        "A4",
    ] {
        assert_eq!(parse_frequency(invalid), None, "{invalid}");
    }
}

#[test]
fn exact_entry_and_set_button_share_history_and_accessibility() {
    let mut r = Rig::new();
    let input = r.view.entry.resolve(&r.ui).unwrap();
    r.ui.set_focus(Some(input));
    assert!(
        r.ui.dispatch_text_input_event(&TextInputEvent::insert("1.2345 kHz"))
            .handled
    );
    assert_eq!(r.hz(), DEFAULT_HZ);
    assert!(
        r.ui.dispatch_key(&KeyboardEvent::key_down(
            Key::Named(NamedKey::Enter),
            Code::Enter
        ))
        .handled
    );
    assert_eq!(r.hz(), 1_234.5);
    assert_eq!(r.accessible_frequency(), "1.2345 kHz");
    assert_eq!(text_input_text(&r.ui, input).as_deref(), Some(""));
    assert_eq!(r.ui.focused(), Some(r.id));
    r.action(Action::Undo);
    assert_eq!(r.hz(), DEFAULT_HZ);
    assert!(!r.undo_enabled());
    r.action(Action::Redo);
    assert_eq!(r.hz(), 1_234.5);

    r.ui.set_focus(Some(input));
    assert!(
        r.ui.dispatch_text_input_event(&TextInputEvent::insert("432"))
            .handled
    );
    let set = r.view.set.resolve(&r.ui).unwrap();
    r.ui.synthesize_click(set, r.ui.effective_bounds(set).center());
    assert_eq!(r.hz(), 432.);
    assert_eq!(text_input_text(&r.ui, input).as_deref(), Some(""));
    r.action(Action::Undo);
    assert_eq!(r.hz(), 1_234.5);
}

#[test]
fn invalid_entry_can_be_corrected_or_discarded_without_a_parameter_edit() {
    let mut r = Rig::new();
    let input = r.view.entry.resolve(&r.ui).unwrap();
    let enter = KeyboardEvent::key_down(Key::Named(NamedKey::Enter), Code::Enter);
    let escape = KeyboardEvent::key_down(Key::Named(NamedKey::Escape), Code::Escape);
    r.ui.set_focus(Some(input));
    assert!(
        r.ui.dispatch_text_input_event(&TextInputEvent::insert("25 kHz"))
            .handled
    );
    assert!(r.ui.dispatch_key(&enter).handled);
    assert_eq!(r.hz(), DEFAULT_HZ);
    assert_eq!(r.ui.focused(), Some(input));
    assert_eq!(text_input_text(&r.ui, input).as_deref(), Some("25 kHz"));
    assert!(!r.undo_enabled());
    assert!(r.ui.dispatch_key(&escape).handled);
    assert_eq!(text_input_text(&r.ui, input).as_deref(), Some(""));
    assert_eq!(r.view.status.get(&r.ui).unwrap(), "Ready");

    assert!(
        r.ui.dispatch_text_input_event(&TextInputEvent::insert("4"))
            .handled
    );
    assert!(r.ui.dispatch_key(&enter).handled);
    assert!(
        r.ui.dispatch_text_input_event(&TextInputEvent::insert("40"))
            .handled
    );
    assert!(r.ui.dispatch_key(&enter).handled);
    assert_eq!(r.hz(), 440.);
    r.action(Action::Undo);
    assert_eq!(r.hz(), DEFAULT_HZ);
    assert!(!r.undo_enabled());
}
