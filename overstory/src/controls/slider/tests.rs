// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use super::*;
use crate::RangeSpecExt;
use crate::accessibility::accesskit_node_id;
use crate::controls::edit::EditPhase;
use crate::test_support::{pointer_down, pointer_move, pointer_up};
use accesskit::{Action, ActionData, ActionRequest, TreeId};
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};
use kurbo::{Point, Size};
use ui_events::keyboard::{Code, Key, KeyboardEvent, NamedKey};

#[test]
fn custom_track_and_thumb_geometry_controls_both_value_placement_and_pointer_mapping() {
    #[derive(Debug)]
    struct Compact;
    impl crate::template::Template for Compact {
        fn instantiate(&self, cx: &mut crate::template::TemplateContext<'_>) {
            let track = cx.surface_slot(SLOT_SLIDER_TRACK);
            cx.set_layout(
                track,
                Layout::new().absolute_at(12., 13.).logical_size(300., 4.),
            );
            let frame = cx.surface();
            cx.set_layout(
                frame,
                Layout::new().absolute_at(6., 3.).logical_size(316., 26.),
            );
            let thumb = cx.surface_slot_under(frame, SLOT_SLIDER_THUMB);
            cx.set_layout(
                thumb,
                Layout::new().absolute_at(0., 8.).logical_size(14., 14.),
            );
        }
    }
    use crate::{ElementSpecExt, template::ControlTemplateSpecExt};
    let mut ui = Ui::new();
    let root = ui.root();
    let slider = ui.append(
        root,
        Slider::new()
            .range(0., 100.)
            .value(0.)
            .template(crate::template::ControlTemplate::new(Compact))
            .layout(Layout::new().absolute_at(20., 20.).logical_size(340., 32.)),
    );
    ui.compute_layout(Size::new(400., 100.));
    let track = ui.effective_bounds(ui.slot(slider, SLOT_SLIDER_TRACK).unwrap());
    let thumb = ui.slot(slider, SLOT_SLIDER_THUMB).unwrap();
    let start = ui.effective_bounds(thumb).center();
    assert_eq!(start, Point::new(track.x0 + 7., track.center().y));
    let end = Point::new(track.x1 - 7., track.center().y);
    ui.dispatch_pointer_event(&pointer_down(start, 1));
    ui.dispatch_pointer_event(&pointer_move(end, 2, true));
    ui.dispatch_pointer_event(&pointer_up(end, 3));
    ui.compute_layout(Size::new(400., 100.));
    assert_eq!(
        ui.resolve_value_for(ui.get(slider).unwrap(), ui.properties().value),
        100.
    );
    assert_eq!(ui.effective_bounds(thumb).center(), end);
    set_slider_value(&mut ui, slider, 0.);
    ui.compute_layout(Size::new(400., 100.));
    assert_eq!(ui.effective_bounds(thumb).center(), start);
}

#[test]
fn slider_range_and_step_builders_configure_properties() {
    let mut ui = Ui::new();
    let root = ui.root();
    let slider = ui.append(
        root,
        Slider::new()
            .range(-10.0, 10.0)
            .small_change(0.25)
            .value(5.0),
    );
    let element = ui.get(slider).unwrap();

    assert_eq!(
        ui.resolve_value_for(element, ui.properties().minimum),
        -10.0
    );
    assert_eq!(ui.resolve_value_for(element, ui.properties().maximum), 10.0);
    assert_eq!(
        ui.resolve_value_for(element, ui.properties().small_change),
        0.25
    );
    assert_eq!(ui.resolve_value_for(element, ui.properties().value), 5.0);
}

#[test]
fn slider_and_progress_bar_share_one_value_through_keyboard_edits_and_removal() {
    let mut ui = Ui::new();
    let amount = ui.local_state(40.0);
    let slider = ui.append(
        ui.root(),
        Slider::new()
            .bind_value_two_way(amount)
            .value(2.0)
            .range(0.0, 100.0)
            .small_change(5.0),
    );
    let progress = ui.append(
        ui.root(),
        crate::ProgressBar::new()
            .range(0.0, 1.0)
            .bind_value(amount.map(|n| n / 100.0)),
    );
    let value = |ui: &Ui, id| ui.resolve_value_for(ui.get(id).unwrap(), ui.properties().value);
    assert_eq!(value(&ui, slider), 40.0);
    ui.flush_bindings();
    assert_eq!(value(&ui, progress), 0.4);

    ui.set_focus(Some(slider));
    let right = KeyboardEvent::key_down(Key::Named(NamedKey::ArrowRight), Code::ArrowRight);
    assert!(ui.dispatch_key(&right).handled);
    ui.flush_bindings();
    assert_eq!(amount.get(&ui), Some(45.0));
    assert_eq!(value(&ui, progress), 0.45);

    amount.set(&mut ui, 110.0);
    ui.flush_bindings();
    assert_eq!(value(&ui, slider), 100.0);
    assert_eq!(amount.get(&ui), Some(110.0));

    ui.remove(slider);
    amount.set(&mut ui, 25.0);
    ui.flush_bindings();
    assert_eq!(value(&ui, progress), 0.25);
}

#[test]
fn slider_edit_reports_keyboard_step() {
    let observed = Rc::new(Cell::new(None));
    let observed_for_handler = Rc::clone(&observed);
    let mut ui = Ui::new();
    let root = ui.root();
    let slider = ui.append(
        root,
        Slider::new()
            .range(0.0, 10.0)
            .small_change(2.0)
            .value(4.0)
            .on_edit(move |_ui, event| {
                observed_for_handler.set(Some(event));
            }),
    );
    ui.set_focus(Some(slider));

    let right = KeyboardEvent::key_down(Key::Named(NamedKey::ArrowRight), Code::ArrowRight);
    assert!(ui.dispatch_key(&right).handled);

    assert_eq!(
        observed.get(),
        Some(ValueEdit {
            element: slider,
            initial_value: 4.0,
            value: 6.0,
            phase: EditPhase::Committed,
        })
    );
    assert_eq!(
        ui.resolve_value_for(ui.get(slider).unwrap(), ui.properties().value),
        6.0
    );
}

#[test]
fn edit_handler_can_query_and_mutate_same_slider() {
    let slider_id = Rc::new(Cell::new(None));
    let slider_id_for_handler = Rc::clone(&slider_id);
    let observation = Rc::new(Cell::new(None));
    let observation_for_handler = Rc::clone(&observation);
    let mut ui = Ui::new();
    let root = ui.root();
    let slider = ui.append(
        root,
        Slider::new()
            .range(0.0, 10.0)
            .small_change(2.0)
            .value(4.0)
            .on_edit(move |ui, event| {
                if event.phase != EditPhase::Committed {
                    return;
                }
                let slider = slider_id_for_handler
                    .get()
                    .expect("slider id is installed before value changes");
                observation_for_handler.set(Some((
                    ui.get(slider)
                        .and_then(|element| element.widget())
                        .is_some(),
                    event.value,
                    set_slider_value(ui, slider, 8.0),
                )));
            }),
    );
    slider_id.set(Some(slider));
    ui.set_focus(Some(slider));

    let right = KeyboardEvent::key_down(Key::Named(NamedKey::ArrowRight), Code::ArrowRight);
    assert!(ui.dispatch_key(&right).handled);

    assert_eq!(observation.get(), Some((true, 6.0, true)));
    assert_eq!(
        ui.resolve_value_for(ui.get(slider).unwrap(), ui.properties().value),
        8.0
    );
}

#[test]
fn slider_edit_reports_accessibility_set_value() {
    let observed = Rc::new(Cell::new(None));
    let observed_for_handler = Rc::clone(&observed);
    let mut ui = Ui::new();
    let root = ui.root();
    let slider = ui.append(
        root,
        Slider::new()
            .range(0.0, 10.0)
            .value(4.0)
            .on_edit(move |_ui, event| {
                observed_for_handler.set(Some(event));
            }),
    );

    let handled = ui.handle_accesskit_action(&numeric_action(slider, Action::SetValue, 8.0));

    assert!(handled);
    assert_eq!(
        observed.get(),
        Some(ValueEdit {
            element: slider,
            initial_value: 4.0,
            value: 8.0,
            phase: EditPhase::Committed,
        })
    );
    assert_eq!(
        ui.resolve_value_for(ui.get(slider).unwrap(), ui.properties().value),
        8.0
    );
}

#[test]
fn slider_edit_reports_drag_live_and_commit() {
    let observed = Rc::new(RefCell::new(Vec::new()));
    let observed_for_handler = Rc::clone(&observed);
    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::flex().logical_size(300.0, 80.0));
    let slider = ui.append(
        root,
        Slider::new()
            .range(0.0, 1.0)
            .value(0.5)
            .on_edit(move |_ui, event| {
                observed_for_handler.borrow_mut().push(event);
            }),
    );
    ui.compute_layout(Size::new(300.0, 80.0));

    let thumb = ui.slot(slider, SLOT_SLIDER_THUMB).unwrap();
    let press = ui.effective_bounds(thumb).center();
    let drag = Point::new(press.x + 20.0, press.y);

    assert!(ui.dispatch_pointer_event(&pointer_down(press, 1)).changed());
    assert!(
        ui.dispatch_pointer_event(&pointer_move(drag, 2, true))
            .changed()
    );
    assert!(ui.dispatch_pointer_event(&pointer_up(drag, 3)).changed());

    let events = observed.borrow().clone();
    assert_eq!(events.len(), 3);
    assert_eq!(events[0].phase, EditPhase::Began);
    let events = &events[1..];
    assert_eq!(events[0].element, slider);
    assert_eq!(events[0].initial_value, 0.5);
    assert!(events[0].value > 0.5);
    assert_eq!(events[0].phase, EditPhase::Preview);
    assert_eq!(
        events[1],
        ValueEdit {
            element: slider,
            initial_value: 0.5,
            value: events[0].value,
            phase: EditPhase::Committed,
        }
    );
}

fn numeric_action(element: ElementId, action: Action, value: f64) -> ActionRequest {
    ActionRequest {
        action,
        target_tree: TreeId::ROOT,
        target_node: accesskit_node_id(element),
        data: Some(ActionData::NumericValue(value)),
    }
}

#[test]
fn fill_width_slider_keeps_thumb_ticks_and_labels_aligned_on_resize_and_rtl() {
    use crate::LayoutDirection;

    let mut ui = Ui::new();
    let root = ui.root();
    let slider = ui.append(root, Slider::new().fill_width().range(0., 100.).value(25.));
    let track = ui.slot(slider, SLOT_SLIDER_TRACK).unwrap();
    let axis = ui.slot(slider, SLOT_SLIDER_AXIS).unwrap();
    let thumb = ui.slot(slider, SLOT_SLIDER_THUMB).unwrap();
    let ticks: Vec<_> = ui.slots(slider, SLOT_SLIDER_TICK).collect();
    let labels: Vec<_> = ui.slots(slider, SLOT_SLIDER_TICK_LABEL).collect();
    assert_eq!(ticks.len(), 5);
    assert_eq!(labels.len(), 5);
    for (width, direction) in [
        (400., LayoutDirection::Ltr),
        (300., LayoutDirection::Ltr),
        (300., LayoutDirection::Rtl),
        (500., LayoutDirection::Rtl),
    ] {
        ui.set_layout(root, Layout::column(0.).logical_size(width, 100.));
        ui.set_layout_direction(root, direction);
        assert!(
            !ui.compute_layout(Size::new(width, 100.))
                .needs_another_frame()
        );
        let bounds = ui.effective_bounds(track);
        assert_eq!(bounds.width(), width);
        assert_eq!(ui.effective_bounds(axis).width(), width);
        let radius = ui.effective_bounds(thumb).width() / 2.;
        let start = bounds.x0 + radius;
        let end = bounds.x1 - radius;
        let (start, end) = if direction.is_rtl() {
            (end, start)
        } else {
            (start, end)
        };
        for (fraction, (&tick, &label)) in [0., 0.25, 0.5, 0.75, 1.]
            .into_iter()
            .zip(ticks.iter().zip(&labels))
        {
            let expected = start + fraction * (end - start);
            assert!((ui.effective_bounds(tick).center().x - expected).abs() <= 0.5);
            assert!((ui.effective_bounds(label).center().x - expected).abs() <= 0.5);
        }
        assert_eq!(
            ui.effective_bounds(thumb).center().x,
            ui.effective_bounds(ticks[1]).center().x
        );
    }

    let press = ui.effective_bounds(thumb).center();
    let end = Point::new(ui.effective_bounds(ticks[4]).center().x, press.y);
    ui.dispatch_pointer_event(&pointer_down(press, 1));
    ui.dispatch_pointer_event(&pointer_move(end, 2, true));
    ui.dispatch_pointer_event(&pointer_up(end, 3));
    ui.compute_layout(Size::new(500., 100.));
    assert_eq!(ui.resolved_value(slider, ui.properties().value), Some(100.));
    assert_eq!(ui.effective_bounds(thumb).center(), end);
}

#[test]
fn moving_one_thumb_does_not_arrange_unrelated_sliders() {
    let mut ui = Ui::new();
    let root = ui.root();
    let viewport = Size::new(400., 120.);
    let a = ui.append(root, Slider::new());
    let b = ui.append(root, Slider::new());
    let idle = ui.slot(b, SLOT_SLIDER_THUMB).unwrap();
    let active = ui.slot(a, SLOT_SLIDER_THUMB).unwrap();
    ui.compute_layout(viewport);
    let before = ui.effective_bounds(active);
    let unchanged = ui.effective_bounds(idle);
    ui.reset_frame_stats();
    ui.set_local(a, ui.properties().value, 0.75);
    ui.compute_layout(viewport);
    assert!(ui.effective_bounds(active).x0 > before.x0);
    assert_eq!(ui.effective_bounds(idle), unchanged);
    assert_eq!(ui.frame_stats().layout_passes, 1);
    // Update the placement, then observe the new thumb bounds.
    assert_eq!(ui.frame_stats().arrange_widget_visits, 2);
    assert_eq!(ui.frame_stats().arrange_widget_reuses, 1);

    // A separate layout edit to the thumb must still reach its owner.
    ui.reset_frame_stats();
    ui.set_layout(idle, Layout::new().logical_size(36., 12.));
    ui.compute_layout(viewport);
    assert_eq!(ui.effective_bounds(idle).width(), 36.);
    assert!(ui.frame_stats().arrange_widget_visits > 0);
}

mod edits {
    use super::*;
    use crate::controls::edit::{EditPhase::*, ValueEdit};
    use crate::test_support::pointer_info;
    use ui_events::pointer::PointerEvent;

    struct Gesture {
        ui: Ui,
        slider: ElementId,
        state: LocalState<f64>,
        press: Point,
        events: Rc<RefCell<Vec<ValueEdit<f64>>>>,
    }

    impl Gesture {
        fn new() -> Self {
            Self::with_value(0.5)
        }

        fn with_value(initial: f64) -> Self {
            let events = Rc::new(RefCell::new(Vec::new()));
            let received = events.clone();
            let mut ui = Ui::new();
            let state = ui.local_state(initial);
            let slider = ui.append(
                ui.root(),
                Slider::new()
                    .range(0., 1.)
                    .bind_value_two_way(state)
                    .on_edit(move |_, event| received.borrow_mut().push(event)),
            );
            ui.compute_layout(Size::new(300., 80.));
            let press = ui
                .effective_bounds(ui.slot(slider, SLOT_SLIDER_THUMB).unwrap())
                .center();
            Self {
                ui,
                slider,
                state,
                press,
                events,
            }
        }

        fn drag(&mut self) {
            let _ = self.ui.dispatch_pointer_event(&pointer_down(self.press, 1));
            self.move_by(15., 2);
            self.move_by(30., 3);
            assert!(self.state.get(&self.ui).unwrap() > 0.5);
        }

        fn move_by(&mut self, dx: f64, time: u64) {
            let point = Point::new(self.press.x + dx, self.press.y);
            let _ = self
                .ui
                .dispatch_pointer_event(&pointer_move(point, time, true));
            self.ui.flush_bindings();
        }

        fn release(&mut self, dx: f64) {
            let point = Point::new(self.press.x + dx, self.press.y);
            let _ = self.ui.dispatch_pointer_event(&pointer_up(point, 9));
            self.ui.flush_bindings();
        }

        fn check(&self, phases: &[EditPhase], value: f64) {
            let edits = self.events.borrow();
            assert_eq!(edits.iter().map(|e| e.phase).collect::<Vec<_>>(), phases);
            assert!(
                edits
                    .iter()
                    .all(|e| e.element == self.slider && e.initial_value == 0.5)
            );
            assert_eq!(edits.first().unwrap().value, 0.5);
            assert_eq!(edits.last().unwrap().value, value);
            assert_eq!(self.state.get(&self.ui), Some(value));
        }
    }

    #[test]
    fn track_click_is_atomic_and_repeating_the_value_is_silent() {
        let mut g = Gesture::new();
        let point = Point::new(g.press.x + 30., g.press.y);
        for time in [1, 3] {
            g.ui.dispatch_pointer_event(&pointer_down(point, time));
            g.ui.dispatch_pointer_event(&pointer_up(point, time + 1));
            g.ui.flush_bindings();
        }
        let value = g.state.get(&g.ui).unwrap();
        assert!(value > 0.5);
        g.check(&[Began, Committed], value);
    }

    #[test]
    fn only_the_active_contact_and_button_can_commit_a_drag() {
        use crate::test_support::{secondary_pointer_up, touch_down, touch_up};

        let mut g = Gesture::new();
        g.drag();
        let value = g.state.get(&g.ui).unwrap();
        g.ui.dispatch_pointer_event(&touch_down(g.press, 4));
        g.ui.dispatch_pointer_event(&touch_up(g.press, 5));
        g.ui.dispatch_pointer_event(&secondary_pointer_up(g.press, 6));
        g.check(&[Began, Preview, Preview], value);
        g.release(30.);
        g.check(&[Began, Preview, Preview, Committed], value);
    }

    #[test]
    fn returning_to_start_closes_the_edit_without_a_net_change() {
        let mut g = Gesture::new();
        g.drag();
        g.move_by(0., 4);
        g.release(0.);
        g.check(&[Began, Preview, Preview, Preview, Committed], 0.5);
    }

    #[test]
    fn interruption_restores_the_bound_value_and_closes_exactly_once() {
        for reason in ["cancel", "escape", "disable", "remove", "release_capture"] {
            let mut g = Gesture::new();
            g.drag();
            match reason {
                "cancel" => {
                    let _ =
                        g.ui.dispatch_pointer_event(&PointerEvent::Cancel(pointer_info()));
                }
                "escape" => {
                    assert!(
                        g.ui.dispatch_key(&KeyboardEvent::key_down(
                            Key::Named(NamedKey::Escape),
                            Code::Escape
                        ))
                        .handled
                    );
                }
                "disable" => g.ui.set_enabled(g.slider, false),
                "remove" => g.ui.remove(g.slider),
                "release_capture" => {
                    assert!(g.ui.release_pointer_capture(g.ui.pointer_capture().unwrap()));
                }
                _ => unreachable!(),
            }
            g.release(30.);
            g.check(&[Began, Preview, Preview, Cancelled], 0.5);
        }
    }

    #[test]
    fn cancellation_leaves_unrelated_binding_work_for_the_caller() {
        let mut g = Gesture::new();
        let source = g.ui.local_state(1_i32);
        let target = g.ui.local_state(1_i32);
        g.ui.bind_two_way_map(
            source.endpoint(),
            target.endpoint(),
            |value| *value,
            |value| (*value >= 0).then_some(*value),
        )
        .unwrap();
        g.drag();
        target.set(&mut g.ui, -1);
        g.ui.dispatch_pointer_event(&PointerEvent::Cancel(pointer_info()));
        assert_eq!(g.ui.flush_bindings().reverse_rejected(), 1);
        g.check(&[Began, Preview, Preview, Cancelled], 0.5);
    }

    #[test]
    fn a_clamped_source_survives_a_noop_and_cancelled_previews() {
        for flush_preview in [false, true] {
            let mut g = Gesture::with_value(2.);
            g.ui.dispatch_pointer_event(&pointer_down(g.press, 1));
            g.move_by(30., 2);
            assert_eq!(
                g.state.get(&g.ui),
                Some(2.),
                "no-op drag wrote back the clamp"
            );
            assert!(g.events.borrow().is_empty());
            let end = Point::new(g.press.x - 30., g.press.y);
            g.ui.dispatch_pointer_event(&pointer_move(end, 3, true));
            if flush_preview {
                g.ui.flush_bindings();
                assert!(g.state.get(&g.ui).unwrap() < 1.);
            }
            g.ui.dispatch_pointer_event(&PointerEvent::Cancel(pointer_info()));
            g.ui.flush_bindings();
            assert_eq!(g.state.get(&g.ui), Some(2.));
            assert_eq!(
                g.ui.resolved_value(g.slider, g.ui.properties().value),
                Some(1.)
            );
            let events = g.events.borrow();
            assert_eq!(
                events.iter().map(|e| e.phase).collect::<Vec<_>>(),
                [Began, Preview, Cancelled]
            );
            assert_eq!(events[2].value, 1.);
            assert_eq!(events[2].initial_value, 1.);
        }
    }

    #[test]
    fn returning_to_a_clamped_start_keeps_the_source_and_the_binding() {
        let mut g = Gesture::with_value(2.);
        g.ui.dispatch_pointer_event(&pointer_down(g.press, 1));
        g.move_by(-30., 2);
        g.move_by(0., 3);
        g.release(0.);
        assert_eq!(g.state.get(&g.ui), Some(2.));
        let last = *g.events.borrow().last().unwrap();
        assert_eq!(
            (last.phase, last.initial_value, last.value),
            (Committed, 1., 1.)
        );

        // A subsequent edit must still reach the original source.
        g.ui.dispatch_pointer_event(&pointer_down(g.press, 10));
        g.move_by(-30., 11);
        assert!(g.state.get(&g.ui).unwrap() < 1.);
        g.ui.dispatch_pointer_event(&pointer_up(Point::new(g.press.x - 30., g.press.y), 12));
    }

    #[test]
    fn automation_supersedes_preview_on_move_release_or_cancel() {
        for action in ["move", "release", "cancel"] {
            let mut g = Gesture::new();
            g.drag();
            g.state.set(&mut g.ui, 0.25);
            g.ui.flush_bindings();
            if action == "move" {
                g.move_by(35., 4);
            }
            if action == "cancel" {
                let _ =
                    g.ui.dispatch_pointer_event(&PointerEvent::Cancel(pointer_info()));
            }
            g.release(35.);
            g.check(&[Began, Preview, Preview, Superseded], 0.25);
        }
    }

    #[test]
    fn removing_the_slider_from_a_preview_preserves_the_final_snapshot() {
        let events = Rc::new(RefCell::new(Vec::new()));
        let observed = events.clone();
        let mut ui = Ui::new();
        let slider = ui.append(
            ui.root(),
            Slider::new()
                .range(0., 1.)
                .value(0.5)
                .on_edit(move |ui, e| {
                    observed.borrow_mut().push(e.phase);
                    if e.phase == Preview {
                        ui.remove(e.element);
                    }
                }),
        );
        ui.compute_layout(Size::new(300., 80.));
        let press = ui
            .effective_bounds(ui.slot(slider, SLOT_SLIDER_THUMB).unwrap())
            .center();
        let _ = ui.dispatch_pointer_event(&pointer_down(press, 1));
        let _ =
            ui.dispatch_pointer_event(&pointer_move(Point::new(press.x + 20., press.y), 2, true));
        assert_eq!(*events.borrow(), [Began, Preview, Cancelled]);
        assert!(ui.get(slider).is_none());
    }

    #[test]
    fn keyboard_and_accesskit_changes_are_atomic_edits() {
        let mut g = Gesture::new();
        g.ui.set_focus(Some(g.slider));
        assert!(
            g.ui.dispatch_key(&KeyboardEvent::key_down(
                Key::Named(NamedKey::Home),
                Code::Home
            ))
            .handled
        );
        assert!(g.ui.handle_accesskit_action(&numeric_action(g.slider, Action::SetValue, 0.75)));
        let events = g.events.borrow();
        assert_eq!(
            events
                .iter()
                .map(|e| (e.phase, e.initial_value, e.value))
                .collect::<Vec<_>>(),
            [
                (Began, 0.5, 0.5),
                (Committed, 0.5, 0.),
                (Began, 0., 0.),
                (Committed, 0., 0.75)
            ]
        );
    }

    #[test]
    fn a_binding_can_disable_an_active_editor() {
        let mut g = Gesture::new();
        let enabled = g.ui.local_state(true);
        g.ui.bind(
            enabled.endpoint(),
            Ui::element_endpoint(g.slider, g.ui.properties().is_enabled),
        )
        .unwrap();
        g.ui.flush_bindings();
        g.drag();
        enabled.set(&mut g.ui, false);
        g.ui.flush_bindings();
        g.release(30.);
        g.check(&[Began, Preview, Preview, Cancelled], 0.5);
    }

    #[test]
    fn incoming_discrete_input_closes_the_drag_before_the_new_edit() {
        let mut g = Gesture::new();
        g.drag();
        let preview = g.state.get(&g.ui).unwrap();
        assert!(g.ui.handle_accesskit_action(&numeric_action(g.slider, Action::SetValue, 0.75)));
        g.release(30.);
        let events = g.events.borrow();
        assert_eq!(
            events.iter().map(|e| e.phase).collect::<Vec<_>>(),
            [Began, Preview, Preview, Committed, Began, Committed]
        );
        assert_eq!(events[3].value, preview);
        assert_eq!(events[4].initial_value, preview);
        assert_eq!(events[5].value, 0.75);
    }
}
