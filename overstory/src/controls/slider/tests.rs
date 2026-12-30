// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use super::*;
use crate::RangeSpecExt;
use crate::accessibility::accesskit_node_id;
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
fn slider_value_changed_reports_keyboard_step() {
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
            .on_value_changed(move |_ui, event| {
                observed_for_handler.set(Some(event));
            }),
    );
    ui.set_focus(Some(slider));

    let right = KeyboardEvent::key_down(Key::Named(NamedKey::ArrowRight), Code::ArrowRight);
    assert!(ui.dispatch_key(&right).handled);

    assert_eq!(
        observed.get(),
        Some(SliderValueChangedEvent {
            element: slider,
            previous_value: 4.0,
            value: 6.0,
            phase: SliderValueChangePhase::Committed,
        })
    );
    assert_eq!(
        ui.resolve_value_for(ui.get(slider).unwrap(), ui.properties().value),
        6.0
    );
}

#[test]
fn value_changed_handler_can_query_and_mutate_same_slider() {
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
            .on_value_changed(move |ui, event| {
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
fn slider_value_changed_reports_accessibility_set_value() {
    let observed = Rc::new(Cell::new(None));
    let observed_for_handler = Rc::clone(&observed);
    let mut ui = Ui::new();
    let root = ui.root();
    let slider = ui.append(
        root,
        Slider::new()
            .range(0.0, 10.0)
            .value(4.0)
            .on_value_changed(move |_ui, event| {
                observed_for_handler.set(Some(event));
            }),
    );

    let handled = ui.handle_accesskit_action(&numeric_action(slider, Action::SetValue, 8.0));

    assert!(handled);
    assert_eq!(
        observed.get(),
        Some(SliderValueChangedEvent {
            element: slider,
            previous_value: 4.0,
            value: 8.0,
            phase: SliderValueChangePhase::Committed,
        })
    );
    assert_eq!(
        ui.resolve_value_for(ui.get(slider).unwrap(), ui.properties().value),
        8.0
    );
}

#[test]
fn slider_value_changed_reports_drag_live_and_commit() {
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
            .on_value_changed(move |_ui, event| {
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
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].element, slider);
    assert_eq!(events[0].previous_value, 0.5);
    assert!(events[0].value > 0.5);
    assert_eq!(events[0].phase, SliderValueChangePhase::Changing);
    assert_eq!(
        events[1],
        SliderValueChangedEvent {
            element: slider,
            previous_value: 0.5,
            value: events[0].value,
            phase: SliderValueChangePhase::Committed,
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
