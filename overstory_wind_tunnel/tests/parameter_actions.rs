// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Apply slider edits to application state after host dispatch.

use overstory::accesskit::{Action, ActionData, ActionRequest, Role, TreeId};
use overstory::controls::edit::{EditPhase, ValueEdit};
use overstory::controls::slider::set_slider_value;
use overstory::{RangeSpecExt, Size, Slider, Ui};
use overstory_host::UiHost;

// Only the application owns the patch and undo history.
#[derive(Default)]
struct Patch {
    gain: f64,
    undo: Vec<f64>,
}

impl Patch {
    fn apply(&mut self, edit: ValueEdit<f64>) {
        match edit.phase {
            EditPhase::Began | EditPhase::Superseded => {}
            EditPhase::Preview | EditPhase::Cancelled => self.gain = edit.value,
            EditPhase::Committed => {
                self.gain = edit.value;
                if edit.initial_value != edit.value {
                    self.undo.push(edit.initial_value);
                }
            }
        }
    }
}

#[test]
fn a_user_edit_records_undo_and_automation_does_not_echo() {
    let mut ui = Ui::new();
    let observed = ui.local_state((Vec::new(), 0., Vec::new()));
    let mut patch = Patch::default();
    let mut phases = Vec::new();
    let edits = ui.action_handler(move |ui, edit: ValueEdit<f64>, _| {
        phases.push(edit.phase);
        patch.apply(edit);
        observed.set(ui, (phases.clone(), patch.gain, patch.undo.clone()));
    });
    let slider = ui.append(
        ui.root(),
        Slider::new()
            .range(0., 100.)
            .value(0.)
            .on_edit(move |ui, edit| edits.send(ui, edit)),
    );
    ui.compute_layout(Size::new(400., 100.));
    let mut host = UiHost::new(ui);
    let tree = host.accesskit_tree_update(1.);
    let target_node = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::Slider)
        .unwrap()
        .0;
    let result = host.handle_accesskit_action(&ActionRequest {
        action: Action::SetValue,
        target_tree: TreeId::ROOT,
        target_node,
        data: Some(ActionData::NumericValue(80.)),
    });
    assert!(
        result.handled,
        "the host should deliver the edit to the slider"
    );
    let snapshot = observed.get(host.ui()).unwrap();
    assert_eq!(snapshot.0, [EditPhase::Began, EditPhase::Committed]);
    assert_eq!(snapshot.1, 80., "the application received the edit");
    assert_eq!(snapshot.2, [0.], "the edit contributed one undo entry");
    assert!(set_slider_value(host.ui_mut(), slider, 30.));
    let ui = host.ui();
    assert_eq!(ui.resolved_value(slider, ui.properties().value), Some(30.));
    assert_eq!(
        observed.get(ui),
        Some(snapshot),
        "automation should not submit another user edit"
    );
}

#[test]
fn an_automated_fixed_size_control_updates_one_retained_surface() {
    use overstory::{Color, Layout, PaintContext, Painter, Widget, channels};
    #[derive(Debug)]
    struct Meter;
    impl Widget for Meter {
        fn paint(
            &self,
            element: &overstory::Element,
            ctx: &PaintContext<'_>,
            painter: &mut Painter<'_>,
        ) {
            let t = ctx.get_value(element, ctx.properties.value);
            let mut fill = ctx.bounds;
            fill.x1 = t * fill.width();
            painter.fill(fill, Color::from_rgb8(50, 200, 140)).draw();
        }
    }

    let mut ui = Ui::new();
    let root = ui.root();
    let mut active = root;
    for i in 0..64 {
        active = ui.append_widget(root, Box::new(Meter));
        ui.set_layout(
            active,
            Layout::new()
                .logical_size(100., 6.)
                .absolute_at(0., f64::from(i) * 8.),
        );
    }
    let viewport = Size::new(120., 520.);
    let value = ui.properties().value;
    let source = ui.local_state(0.5);
    ui.bind(source.endpoint(), Ui::element_endpoint(active, value))
        .unwrap();
    ui.compute_layout(viewport);
    ui.refresh_presentation_surfaces();
    let snapshot = ui.inspection_snapshot();
    let surface = snapshot
        .elements
        .iter()
        .find(|e| e.id == active)
        .unwrap()
        .surface
        .unwrap();

    ui.reset_frame_stats();
    source.set(&mut ui, 0.8);
    ui.flush_bindings();
    assert!(ui.invalidation().is_invalidated(active, channels::PAINT));
    assert!(!ui.invalidation().has_invalidated(channels::LAYOUT));
    ui.compute_layout(viewport);
    ui.refresh_presentation_surfaces();
    let stats = ui.frame_stats();
    assert_eq!(stats.layout_passes, 0);
    assert_eq!(stats.painted_elements, 1);
    assert_eq!(
        ui.inspection_snapshot().composition.updated_surfaces,
        [surface]
    );

    ui.reset_frame_stats();
    ui.set_local(active, value, 0.8);
    ui.compute_layout(viewport);
    ui.refresh_presentation_surfaces();
    assert_eq!(ui.frame_stats().painted_elements, 0);
}

#[test]
fn a_meter_switches_sources_and_drops_stale_edges() {
    use overstory::{
        ElementId, Layout, PaintContext, Painter, Widget, channels, inspection::WidgetPhase,
    };
    #[derive(Debug)]
    struct Meter(ElementId, ElementId);
    impl Widget for Meter {
        fn paint(&self, element: &overstory::Element, ctx: &PaintContext<'_>, _: &mut Painter<'_>) {
            let source = if ctx.get_value(element, ctx.properties.value) < 0.5 {
                self.0
            } else {
                self.1
            };
            if let Some(source) = ctx.element(source) {
                let _ = ctx.get_value(source, ctx.properties.value);
            }
        }
    }
    let mut ui = Ui::new();
    let root = ui.root();
    let a = ui.append(root, overstory::Panel::new());
    let b = ui.append(root, overstory::Panel::new());
    let meter = ui.append_widget(root, Box::new(Meter(a, b)));
    ui.set_layout(meter, Layout::new().logical_size(20., 20.));
    let value = ui.properties().value;
    let viewport = Size::new(120., 80.);
    ui.compute_layout(viewport);
    ui.refresh_presentation_surfaces();
    assert_eq!(ui.input_readers(a, value), [(meter, WidgetPhase::Paint)]);
    ui.set_local(a, value, 0.2);
    assert!(ui.invalidation().is_invalidated(meter, channels::PAINT));
    assert!(!ui.invalidation().has_invalidated(channels::LAYOUT));
    ui.set_local(meter, value, 1.);
    ui.refresh_presentation_surfaces();
    assert!(ui.input_readers(a, value).is_empty());
    assert_eq!(ui.input_readers(b, value), [(meter, WidgetPhase::Paint)]);
    ui.set_local(a, value, 0.4);
    assert!(!ui.invalidation().is_invalidated(meter, channels::PAINT));
    ui.remove(b);
    assert!(ui.invalidation().is_invalidated(meter, channels::PAINT));
    assert!(ui.input_readers(b, value).is_empty());
    let replacement = ui.append(root, overstory::Panel::new());
    assert!(ui.input_readers(replacement, value).is_empty());
    ui.set_local(meter, value, 0.);
    ui.compute_layout(viewport);
    ui.refresh_presentation_surfaces();
    assert_eq!(ui.input_readers(a, value).len(), 1);
    ui.remove(meter);
    assert!(ui.input_readers(a, value).is_empty());
}
