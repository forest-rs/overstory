// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use super::*;

#[test]
fn compute_layout_writes_bounds() {
    let mut ui = Ui::new();
    let root = ui.root();
    let child = ui.insert_child(root);

    // Root fills the viewport with 10px padding.
    ui.set_layout(root, Layout::flex().percent_size(1.0, 1.0));
    ui.set_box_padding(root, understory_presentation::Edges::all(10.0));
    // Child fills the padded content.
    ui.set_layout(child, Layout::new().flex_grow(1.0).align_self_stretch());

    ui.compute_layout(Size::new(200.0, 100.0));
    // Root is the full viewport.
    assert_eq!(ui.effective_bounds(root), Rect::new(0.0, 0.0, 200.0, 100.0));
    // Child fills (10, 10) → (190, 90).
    assert_eq!(
        ui.effective_bounds(child),
        Rect::new(10.0, 10.0, 190.0, 90.0)
    );
}

#[test]
fn surface_border_and_padding_define_layout_content_inset() {
    use crate::SurfaceSpecExt;

    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::row(0.0).logical_size(120.0, 80.0));

    let child = ui.append(
        root,
        crate::Panel::new()
            .border_width(3.0)
            .padding_all(10.0)
            .layout(Layout::row(0.0).logical_size(80.0, 40.0)),
    );
    let grandchild = ui.append(
        child,
        crate::Panel::new().layout(Layout::new().logical_size(20.0, 10.0)),
    );

    ui.compute_layout(Size::new(120.0, 80.0));

    assert_eq!(ui.effective_bounds(child), Rect::new(0.0, 0.0, 80.0, 40.0));
    assert_eq!(
        ui.effective_bounds(grandchild),
        Rect::new(13.0, 13.0, 33.0, 23.0)
    );
}

#[test]
fn surface_border_style_none_removes_layout_border_inset() {
    use crate::SurfaceSpecExt;

    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::row(0.0).logical_size(120.0, 80.0));

    let child = ui.append(
        root,
        crate::Panel::new()
            .border_width(3.0)
            .border_style(crate::BorderStyle::None)
            .padding_all(10.0)
            .layout(Layout::row(0.0).logical_size(80.0, 40.0)),
    );
    let grandchild = ui.append(
        child,
        crate::Panel::new().layout(Layout::new().logical_size(20.0, 10.0)),
    );

    ui.compute_layout(Size::new(120.0, 80.0));

    assert_eq!(ui.effective_bounds(child), Rect::new(0.0, 0.0, 80.0, 40.0));
    assert_eq!(
        ui.effective_bounds(grandchild),
        Rect::new(10.0, 10.0, 30.0, 20.0)
    );
}

#[test]
fn clean_compute_layout_skips_widget_layout_work() {
    use alloc::rc::Rc;
    use core::cell::Cell;

    #[derive(Debug)]
    struct LayoutProbe {
        count: Rc<Cell<u32>>,
    }

    impl Widget for LayoutProbe {
        fn realize_elements(
            &mut self,
            _ctx: &mut crate::ElementRealizeContext<'_>,
        ) -> crate::ElementRealizeResult {
            self.count.set(self.count.get() + 1);
            crate::ElementRealizeResult::UNCHANGED
        }
    }

    let mut ui = Ui::new();
    let root = ui.root();
    let count = Rc::new(Cell::new(0));
    let child = ui.append_widget(
        root,
        Box::new(LayoutProbe {
            count: Rc::clone(&count),
        }),
    );
    ui.set_layout(child, Layout::new().logical_size(10.0, 10.0));

    assert_eq!(
        ui.compute_layout(Size::new(100.0, 50.0)),
        crate::diagnostics::LayoutOutcome::Stable { passes: 1 }
    );
    assert_eq!(count.get(), 1);

    ui.set_now(1);
    assert_eq!(
        ui.compute_layout(Size::new(100.0, 50.0)),
        crate::diagnostics::LayoutOutcome::Stable { passes: 0 }
    );
    assert_eq!(count.get(), 1);

    ui.compute_layout(Size::new(120.0, 50.0));
    assert_eq!(count.get(), 2);

    ui.compute_layout(Size::new(120.0, 50.0));
    assert_eq!(count.get(), 2);

    ui.mark_channels(child, LAYOUT.into());
    ui.compute_layout(Size::new(120.0, 50.0));
    assert_eq!(count.get(), 3);
}

#[test]
fn layout_hooks_keep_delegating_widgets_in_preorder_across_passes() {
    use alloc::rc::Rc;
    use core::cell::RefCell;

    #[derive(Debug)]
    struct Empty;
    impl Widget for Empty {}

    #[derive(Debug, Clone)]
    struct Wrapper(Rc<RefCell<Vec<ElementId>>>);
    impl Widget for Wrapper {
        fn arrange(&mut self, ctx: &mut crate::ArrangeContext<'_>) -> crate::ArrangeResult {
            self.0.borrow_mut().push(ctx.id());
            Empty.arrange(ctx)
        }

        fn realize_elements(
            &mut self,
            ctx: &mut crate::ElementRealizeContext<'_>,
        ) -> crate::ElementRealizeResult {
            self.0.borrow_mut().push(ctx.id());
            Empty.realize_elements(ctx)
        }
    }

    let mut ui = Ui::new();
    let root = ui.root();
    let calls = Rc::new(RefCell::new(Vec::new()));
    let probe = Wrapper(Rc::clone(&calls));
    let parent = ui.append_widget(root, Box::new(probe.clone()));
    let sibling = ui.append_widget(root, Box::new(probe.clone()));
    let branch = ui.append_widget(parent, Box::new(Empty));
    let child = ui.append_widget(branch, Box::new(probe));

    for width in [120.0, 140.0] {
        calls.borrow_mut().clear();
        ui.reset_frame_stats();
        ui.compute_layout(Size::new(width, 80.0));
        assert_eq!(
            *calls.borrow(),
            [parent, child, sibling, parent, child, sibling]
        );
    }
    assert_eq!(ui.frame_stats().element_realize_visits, 3);
    assert_eq!(ui.frame_stats().element_realize_changes, 0);
}

#[test]
fn realization_replaces_a_child_without_visiting_its_stale_slot() {
    use alloc::rc::Rc;
    use core::cell::Cell;

    #[derive(Debug)]
    struct ReplaceOnce(Rc<Cell<bool>>);
    impl Widget for ReplaceOnce {
        fn realize_elements(
            &mut self,
            ctx: &mut crate::ElementRealizeContext<'_>,
        ) -> crate::ElementRealizeResult {
            if !self.0.replace(false) {
                return crate::ElementRealizeResult::UNCHANGED;
            }
            let parent = ctx.id();
            let old = ctx.ui().get(parent).unwrap().children()[0];
            ctx.ui_mut().remove(old);
            ctx.ui_mut().append_widget(parent, Box::new(Child));
            crate::ElementRealizeResult::CHANGED
        }
    }

    #[derive(Debug)]
    struct Child;
    impl Widget for Child {
        fn realize_elements(
            &mut self,
            _ctx: &mut crate::ElementRealizeContext<'_>,
        ) -> crate::ElementRealizeResult {
            crate::ElementRealizeResult::UNCHANGED
        }
    }

    let mut ui = Ui::new();
    let replace = Rc::new(Cell::new(false));
    let parent = ui.append_widget(ui.root(), Box::new(ReplaceOnce(Rc::clone(&replace))));
    let old = ui.append_widget(parent, Box::new(Child));
    ui.compute_layout(Size::new(120.0, 80.0));

    replace.set(true);
    ui.reset_frame_stats();
    ui.compute_layout(Size::new(140.0, 80.0));
    assert!(ui.get(old).is_none());
    assert_eq!(ui.frame_stats().layout_passes, 2);
    assert_eq!(ui.frame_stats().element_realize_changes, 1);
    // Only the parent runs before replacement. The second pass discovers
    // the root default again and visits the parent and the new child.
    assert_eq!(ui.frame_stats().element_realize_visits, 4);

    ui.reset_frame_stats();
    ui.compute_layout(Size::new(160.0, 80.0));
    assert_eq!(ui.frame_stats().element_realize_visits, 2);
    assert_eq!(ui.frame_stats().element_realize_changes, 0);
}

#[test]
fn layout_stabilization_exhaustion_preserves_layout_work() {
    #[derive(Debug)]
    struct OscillatingLayout;

    impl Widget for OscillatingLayout {
        fn arrange(&mut self, _ctx: &mut crate::ArrangeContext<'_>) -> crate::ArrangeResult {
            crate::ArrangeResult::LAYOUT_CHANGED
        }
    }

    let mut ui = Ui::new();
    let root = ui.root();
    let child = ui.append_widget(root, Box::new(OscillatingLayout));
    ui.set_layout(child, Layout::new().logical_size(10.0, 10.0));
    let recording = ui.begin_live_inspection_recording();
    ui.clear_inspection_changes(recording);

    let outcome = ui.compute_layout(Size::new(100.0, 50.0));

    let expected = [LayoutStabilizationCause {
        element: child,
        phase: crate::diagnostics::LayoutStabilizationPhase::Arrange,
    }];
    assert_eq!(
        outcome,
        crate::diagnostics::LayoutOutcome::Deferred { passes: 4 }
    );
    assert_eq!(ui.frame_stats().layout_passes, 4);
    assert_eq!(ui.frame_stats().layout_stabilization_causes, 1);
    assert!(ui.invalidation().has_invalidated(LAYOUT));
    assert_eq!(ui.inspection_snapshot().layout.causes, expected);
    assert_eq!(
        ui.drain_inspection_changes(recording)
            .expect("recording should be active")
            .layout
            .unwrap()
            .causes,
        expected
    );
}

#[test]
fn virtualized_list_stabilizes_after_late_realization() {
    let mut ui = Ui::new();
    let root = ui.root();
    ui.append(
        root,
        crate::ListBox::new()
            .items(["One", "Two", "Three", "Four"])
            .size(120.0, 48.0)
            .item_extent(20.0)
            .overscan(0.0),
    );

    let outcome = ui.compute_layout(Size::new(200.0, 100.0));

    assert_eq!(
        outcome,
        crate::diagnostics::LayoutOutcome::Stable { passes: 2 }
    );
    assert!(ui.inspection_snapshot().layout.causes.is_empty());
}

#[test]
fn layout_placement_does_not_replace_content_layout() {
    use crate::Panel;

    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::new().relative().logical_size(200.0, 100.0));
    let row = ui.append(
        root,
        Panel::new()
            .padding_all(10.0)
            .layout(Layout::row(0.0).logical_size(80.0, 40.0)),
    );
    let child = ui.append(
        row,
        Panel::new().layout(Layout::new().logical_size(20.0, 10.0)),
    );

    ui.set_layout_placement(row, LayoutPlacement::absolute_at(30.0, 20.0));
    ui.compute_layout(Size::new(200.0, 100.0));

    assert_eq!(ui.effective_bounds(row), Rect::new(30.0, 20.0, 110.0, 60.0));
    assert_eq!(
        ui.effective_bounds(child),
        Rect::new(40.0, 30.0, 60.0, 40.0)
    );
}

#[test]
fn set_layout_without_placement_keeps_styled_placement() {
    use crate::Panel;

    const FLOATING: ClassId = ClassId(0x34);

    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::new().relative().logical_size(200.0, 100.0));
    let row = ui.append(
        root,
        Panel::new()
            .class(FLOATING)
            .padding_all(10.0)
            .layout(Layout::row(0.0).logical_size(80.0, 40.0)),
    );
    let child = ui.append(
        row,
        Panel::new().layout(Layout::new().logical_size(20.0, 10.0)),
    );
    let cascade = StyleCascadeBuilder::new()
        .push_rule(
            StyleOrigin::Base,
            SelectorBuilder::new(SelectorStep::type_tag(TYPE_GENERIC).with_class(FLOATING)).build(),
            StyleBuilder::new()
                .set(
                    ui.properties().layout_placement,
                    LayoutPlacement::absolute_at(30.0, 20.0),
                )
                .build(),
        )
        .build();
    ui.set_cascade(cascade);

    ui.compute_layout(Size::new(200.0, 100.0));

    assert_eq!(ui.effective_bounds(row), Rect::new(30.0, 20.0, 110.0, 60.0));
    assert_eq!(
        ui.effective_bounds(child),
        Rect::new(40.0, 30.0, 60.0, 40.0)
    );
}

#[test]
fn set_layout_size_does_not_replace_styled_box_padding() {
    use crate::Panel;

    const PADDED: ClassId = ClassId(0x35);

    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::new().relative().logical_size(200.0, 100.0));
    let row = ui.append(
        root,
        Panel::new()
            .class(PADDED)
            .layout(Layout::row(0.0).logical_size(80.0, 40.0)),
    );
    let child = ui.append(
        row,
        Panel::new().layout(Layout::new().logical_size(20.0, 10.0)),
    );
    let cascade = StyleCascadeBuilder::new()
        .push_rule(
            StyleOrigin::Base,
            SelectorBuilder::new(SelectorStep::type_tag(TYPE_GENERIC).with_class(PADDED)).build(),
            StyleBuilder::new()
                .padding_all(ui.properties(), 10.0)
                .set(
                    ui.properties().layout_alignment,
                    crate::layouts::LayoutAlignment::new()
                        .justify_content(crate::layouts::LayoutJustify::Center),
                )
                .build(),
        )
        .build();
    ui.set_cascade(cascade);

    ui.set_layout_size(row, crate::layouts::LayoutSize::logical(120.0, 40.0));
    ui.compute_layout(Size::new(200.0, 100.0));

    assert_eq!(ui.effective_bounds(row), Rect::new(0.0, 0.0, 120.0, 40.0));
    assert_eq!(
        ui.effective_bounds(child),
        Rect::new(50.0, 10.0, 70.0, 20.0)
    );
}

#[test]
fn layout_longhands_extend_size_and_spacing_without_taffy_leakage() {
    use crate::layouts::{LayoutDimension, LayoutSize};

    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::row(0.0).logical_size(160.0, 80.0));
    let a = ui.append(
        root,
        crate::Panel::new().layout(
            Layout::new()
                .logical_size(20.0, 20.0)
                .margin_all(5.0)
                .min_logical_size(40.0, 30.0),
        ),
    );
    let b = ui.append(
        root,
        crate::Panel::new().layout(
            Layout::new()
                .logical_size(90.0, 30.0)
                .max_logical_size(50.0, 20.0)
                .flex_basis(LayoutDimension::Logical(60.0)),
        ),
    );

    ui.compute_layout(Size::new(160.0, 80.0));

    assert_eq!(ui.effective_bounds(a), Rect::new(5.0, 5.0, 45.0, 35.0));
    assert_eq!(ui.effective_bounds(b), Rect::new(50.0, 0.0, 100.0, 20.0));

    ui.set_layout_size(b, LayoutSize::logical(30.0, 10.0));
    ui.compute_layout(Size::new(160.0, 80.0));

    assert_eq!(ui.effective_bounds(b), Rect::new(50.0, 0.0, 80.0, 10.0));
}

#[test]
fn layout_wrap_places_children_on_additional_lines() {
    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::row(0.0).wrap().logical_size(100.0, 40.0));
    let first = ui.append(
        root,
        crate::Panel::new().layout(Layout::new().logical_size(70.0, 20.0)),
    );
    let second = ui.append(
        root,
        crate::Panel::new().layout(Layout::new().logical_size(70.0, 20.0)),
    );

    ui.compute_layout(Size::new(100.0, 80.0));

    assert_eq!(ui.effective_bounds(first), Rect::new(0.0, 0.0, 70.0, 20.0));
    assert_eq!(
        ui.effective_bounds(second),
        Rect::new(0.0, 20.0, 70.0, 40.0)
    );
}

#[test]
fn composition_layers_track_layout_geometry() {
    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::flex().logical_size(200.0, 100.0));
    ui.set_box_padding(root, understory_presentation::Edges::all(10.0));
    let child = ui.insert_child(root);
    ui.set_layout(child, Layout::new().logical_size(30.0, 20.0));

    ui.compute_layout(Size::new(200.0, 100.0));

    let root_layer = ui.composition.layer_for(root).unwrap();
    let child_layer = ui.composition.layer_for(child).unwrap();
    let layers = ui.composition_layers();

    assert_eq!(layers.parent(child_layer), Some(root_layer));
    assert_eq!(layers.bounds(root_layer), Size::new(200.0, 100.0));
    assert_eq!(layers.bounds(child_layer), Size::new(30.0, 20.0));
    assert_eq!(
        layers
            .world_transform(child_layer)
            .transform_point(Point::ZERO),
        Some(Point::new(10.0, 10.0))
    );
    assert_eq!(ui.composition.element_for_layer(child_layer), Some(child));
}

#[test]
fn inspection_snapshot_reports_elements_and_composition() {
    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::flex().logical_size(240.0, 80.0));
    let button = ui.append(root, crate::Button::new("Inspect"));

    ui.compute_layout(Size::new(240.0, 80.0));
    assert!(ui.set_focus(Some(button)));
    let mut scene = Scene::new();
    ui.paint(&mut scene);

    let snapshot = ui.inspection_snapshot();
    assert_eq!(snapshot.root, root);
    assert_eq!(snapshot.storage.live_elements, ui.len());
    assert_eq!(
        snapshot.storage.allocated_element_slots,
        snapshot.storage.live_elements + snapshot.storage.free_element_slots
    );
    assert_eq!(snapshot.frame.elements, ui.len());

    let root_row = snapshot
        .elements
        .iter()
        .find(|row| row.id == root)
        .expect("root row should be present");
    assert!(root_row.children.contains(&button));
    assert!(root_row.layer.is_some());
    assert_eq!(
        root_row.composition_policy,
        Some(CompositionPolicy::InlineScene)
    );

    let button_row = snapshot
        .elements
        .iter()
        .find(|row| row.id == button)
        .expect("button row should be present");
    assert_eq!(button_row.parent, Some(root));
    assert_eq!(
        button_row.type_tag,
        Some(crate::controls::button::TYPE_BUTTON)
    );
    assert!(button_row.has_widget_identity);
    assert!(button_row.state.enabled);
    assert!(button_row.state.focusable);
    assert!(button_row.state.focused);
    assert!(button_row.state.focus_visible);
    assert!(button_row.layer.is_some());

    let button_label = ui
        .slot(button, crate::controls::button::SLOT_BUTTON_CONTENT)
        .expect("button template should expose content slot");
    let label_row = snapshot
        .elements
        .iter()
        .find(|row| row.id == button_label)
        .expect("button label row should be present");
    assert_eq!(label_row.templated_parent, Some(button));
    assert_eq!(
        label_row.part_tag,
        Some(crate::controls::button::PART_BUTTON_LABEL)
    );
    assert_eq!(label_row.template_slot, Some("content"));
    assert_eq!(label_row.template_key, None);

    assert_eq!(
        snapshot.composition.layers.len(),
        snapshot.storage.composition_layers
    );
    assert!(!snapshot.composition.roots.is_empty());
    assert_eq!(
        snapshot.composition.surfaces.len(),
        snapshot.storage.composition_surfaces
    );
    assert!(
        snapshot
            .composition
            .layers
            .iter()
            .any(|row| row.element == Some(button))
    );
}

#[test]
fn inspection_changes_track_tree_insertions_and_removals() {
    let mut ui = Ui::new();
    let root = ui.root();

    let silent = ui.append(root, crate::Panel::new());
    ui.remove(silent);

    let recording = ui.begin_live_inspection_recording();
    assert!(
        ui.drain_inspection_changes(recording)
            .expect("recording should be active")
            .is_empty()
    );
    ui.clear_inspection_changes(recording);
    assert!(ui.is_live_inspection_recording());

    let parent = ui.append(root, crate::Panel::new());
    let child = ui.append(parent, crate::Panel::new());
    let inserted = ui
        .drain_inspection_changes(recording)
        .expect("recording should be active");

    assert!(inserted.tree.removed.is_empty());
    assert!(inserted.tree.updated.is_empty());
    assert!(
        inserted
            .tree
            .upserted
            .iter()
            .any(|row| row.id == root && row.children.contains(&parent))
    );
    assert!(
        inserted
            .tree
            .upserted
            .iter()
            .any(|row| row.id == parent && row.children.contains(&child))
    );
    assert!(
        inserted
            .tree
            .upserted
            .iter()
            .any(|row| row.id == child && row.parent == Some(parent))
    );
    assert!(
        ui.drain_inspection_changes(recording)
            .expect("recording should be active")
            .is_empty()
    );

    ui.remove(parent);
    let removed = ui
        .drain_inspection_changes(recording)
        .expect("recording should be active");

    assert!(
        removed
            .tree
            .removed
            .iter()
            .any(|row| row.id == parent && row.parent == Some(root))
    );
    assert!(
        removed
            .tree
            .removed
            .iter()
            .any(|row| row.id == child && row.parent == Some(parent))
    );
    assert!(
        removed
            .tree
            .upserted
            .iter()
            .any(|row| row.id == root && !row.children.contains(&parent))
    );
    assert!(!removed.tree.upserted.iter().any(|row| row.id == parent));
    assert!(!removed.tree.updated.iter().any(|row| row.id == parent));

    ui.end_live_inspection_recording(recording);
    assert!(!ui.is_live_inspection_recording());

    let quiet = ui.append(root, crate::Panel::new());
    ui.remove(quiet);
}

#[test]
fn live_inspection_recordings_drain_independently() {
    let mut ui = Ui::new();
    let root = ui.root();
    let first = ui.begin_live_inspection_recording();
    let second = ui.begin_live_inspection_recording();

    let child = ui.append(root, crate::Panel::new());
    let first_batch = ui
        .drain_inspection_changes(first)
        .expect("first recording should be active");

    assert!(first_batch.tree.upserted.iter().any(|row| row.id == child));
    assert!(
        ui.drain_inspection_changes(first)
            .expect("first recording should be active")
            .is_empty(),
        "a recording should consume only its own pending batch"
    );

    ui.set_local(child, ui.properties().opacity, 0.5);
    let second_batch = ui
        .drain_inspection_changes(second)
        .expect("second recording should be active");
    let first_followup = ui
        .drain_inspection_changes(first)
        .expect("first recording should be active");

    assert!(
        second_batch.tree.upserted.iter().any(|row| row.id == child),
        "the second recording should retain insertion history after the first drains"
    );
    assert!(
        first_followup
            .tree
            .updated
            .iter()
            .any(|row| row.id == child),
        "the first recording should continue from its own baseline"
    );
    assert_eq!(first_batch.revision, first_followup.baseline_revision);
    assert_eq!(second_batch.revision, first_followup.revision);

    assert!(ui.end_live_inspection_recording(first));
    assert!(ui.drain_inspection_changes(first).is_none());
    assert!(ui.is_live_inspection_recording());
    assert!(ui.end_live_inspection_recording(second));
    assert!(!ui.is_live_inspection_recording());
}

#[test]
fn inspection_changes_track_frame_summary_updates() {
    let mut ui = Ui::new();
    ui.set_frame_timings(UiFrameTimings {
        surface_refresh: Duration::from_millis(2),
        total: Duration::from_millis(5),
        ..UiFrameTimings::default()
    });
    let recording = ui.begin_live_inspection_recording();
    assert!(
        ui.drain_inspection_changes(recording)
            .expect("recording should be active")
            .is_empty(),
        "frame timings should not accumulate before live recording starts"
    );
    ui.clear_inspection_changes(recording);
    ui.set_frame_timings(UiFrameTimings {
        surface_refresh: Duration::from_millis(3),
        total: Duration::from_millis(8),
        ..UiFrameTimings::default()
    });

    let changes = ui
        .drain_inspection_changes(recording)
        .expect("recording should be active");

    assert!(changes.tree.is_empty());
    let frame = changes.frame.expect("frame summary should be drained once");
    assert_eq!(frame.timings.surface_refresh, Duration::from_millis(3));
    assert_eq!(frame.timings.total, Duration::from_millis(8));
    assert!(
        ui.drain_inspection_changes(recording)
            .expect("recording should be active")
            .is_empty()
    );
}

#[test]
fn renderer_timings_survive_frame_counter_reset() {
    let mut ui = Ui::new();
    let timings = UiRendererTimings {
        scene_to_texture: Duration::from_millis(1),
        surface_acquire: Duration::from_millis(2),
        blit: Duration::from_millis(3),
        present: Duration::from_millis(4),
        total: Duration::from_millis(10),
    };

    ui.set_renderer_timings(timings);
    ui.reset_frame_stats();

    assert_eq!(ui.frame_stats().renderer_timings, timings);
    assert_eq!(ui.frame_stats().layout_passes, 0);
}

#[test]
fn prepared_frame_demand_resets_with_frame_counters() {
    let mut ui = Ui::new();

    ui.set_prepared_frame_demand(FrameDemand::ANIMATION);
    assert_eq!(ui.frame_stats().prepared_demand, FrameDemand::ANIMATION);

    ui.reset_frame_stats();

    assert_eq!(ui.frame_stats().prepared_demand, FrameDemand::NONE);
}

#[test]
fn inspection_changes_track_existing_element_state_updates() {
    use crate::inspection::ElementPropertyInspectionValue;

    let mut ui = Ui::new();
    let root = ui.root();
    let button = ui.append(root, crate::Button::new("Inspect"));
    let recording = ui.begin_live_inspection_recording();
    ui.clear_inspection_changes(recording);

    ui.add_pseudo(button, PSEUDO_HOVER);
    let hovered = ui
        .drain_inspection_changes(recording)
        .expect("recording should be active");
    assert!(hovered.tree.upserted.is_empty());
    let hovered_row = hovered
        .tree
        .updated
        .iter()
        .find(|row| row.id == button)
        .expect("hover should update button row");
    assert!(hovered_row.state.hovered);
    assert!(hovered_row.pseudos.contains(&PSEUDO_HOVER));

    ui.set_focusable(button, false);
    let unfocusable = ui
        .drain_inspection_changes(recording)
        .expect("recording should be active");
    assert!(
        unfocusable
            .tree
            .updated
            .iter()
            .any(|row| row.id == button && !row.state.focusable)
    );

    ui.set_focusable(button, true);
    assert!(ui.set_focus(Some(button)));
    let focused = ui
        .drain_inspection_changes(recording)
        .expect("recording should be active");
    assert!(
        focused
            .tree
            .updated
            .iter()
            .any(|row| { row.id == button && row.state.focused && row.state.focus_visible })
    );

    assert!(ui.capture_pointer(button));
    let captured = ui
        .drain_inspection_changes(recording)
        .expect("recording should be active");
    assert!(
        captured
            .tree
            .updated
            .iter()
            .any(|row| row.id == button && row.state.pointer_captured)
    );

    ui.set_local(button, ui.properties().opacity, 0.25);
    let property_update = ui
        .drain_inspection_changes(recording)
        .expect("recording should be active");
    assert!(
        property_update.tree.updated.iter().any(|row| {
            row.id == button
                && row.properties.iter().any(|property| {
                    property.name == "Opacity"
                        && property.value == ElementPropertyInspectionValue::Number(0.25)
                })
        }),
        "property writes should update rows for live inspectors"
    );
}

#[test]
fn inspection_changes_coalesce_existing_element_updates_until_drain() {
    use crate::inspection::ElementPropertyInspectionValue;

    let mut ui = Ui::new();
    let root = ui.root();
    let button = ui.append(root, crate::Button::new("Inspect"));
    let recording = ui.begin_live_inspection_recording();
    ui.clear_inspection_changes(recording);

    ui.set_local(button, ui.properties().opacity, 0.25);
    ui.set_local(button, ui.properties().opacity, 0.5);
    ui.add_pseudo(button, PSEUDO_HOVER);

    let changes = ui
        .drain_inspection_changes(recording)
        .expect("recording should be active");
    assert!(changes.tree.upserted.is_empty());
    let button_rows: Vec<_> = changes
        .tree
        .updated
        .iter()
        .filter(|row| row.id == button)
        .collect();

    assert_eq!(
        button_rows.len(),
        1,
        "live inspection should materialize one final row per dirty element"
    );
    let button_row = button_rows[0];
    assert!(button_row.state.hovered);
    assert!(
        button_row.properties.iter().any(|property| {
            property.name == "Opacity"
                && property.value == ElementPropertyInspectionValue::Number(0.5)
        }),
        "coalesced row should report the final property value"
    );
}

#[test]
fn inspection_changes_keep_inserted_elements_in_upsert_lane() {
    use crate::inspection::ElementPropertyInspectionValue;

    let mut ui = Ui::new();
    let root = ui.root();
    let recording = ui.begin_live_inspection_recording();
    ui.clear_inspection_changes(recording);

    let child = ui.append(root, crate::Panel::new());
    ui.set_local(child, ui.properties().opacity, 0.5);

    let changes = ui
        .drain_inspection_changes(recording)
        .expect("recording should be active");
    assert!(
        changes.tree.updated.is_empty(),
        "new elements should not be duplicated as detail-only updates"
    );
    assert!(
        changes.tree.upserted.iter().any(|row| {
            row.id == child
                && row.properties.iter().any(|property| {
                    property.name == "Opacity"
                        && property.value == ElementPropertyInspectionValue::Number(0.5)
                })
        }),
        "upserted rows should be materialized with final pre-drain values"
    );
}

#[test]
fn inspection_changes_do_not_materialize_removed_dirty_elements() {
    let mut ui = Ui::new();
    let root = ui.root();
    let parent = ui.append(root, crate::Panel::new());
    let child = ui.append(parent, crate::Panel::new());
    let recording = ui.begin_live_inspection_recording();
    ui.clear_inspection_changes(recording);

    ui.set_local(child, ui.properties().opacity, 0.25);
    ui.remove(child);

    let changes = ui
        .drain_inspection_changes(recording)
        .expect("recording should be active");

    assert!(
        changes
            .tree
            .removed
            .iter()
            .any(|removal| removal.id == child && removal.parent == Some(parent))
    );
    assert!(
        !changes.tree.upserted.iter().any(|row| row.id == child),
        "removed dirty elements should not be materialized as upserts during drain"
    );
    assert!(
        !changes.tree.updated.iter().any(|row| row.id == child),
        "removed dirty elements should not be materialized as updates during drain"
    );
}

#[test]
fn timeline_runtime_drives_live_inspection_changes() {
    let mut ui = Ui::new();
    let recording = ui.begin_live_inspection_recording();
    ui.clear_inspection_changes(recording);

    let cue = ui.schedule_timeline_cue(10, 1);
    let scheduled_revision = ui.inspection_snapshot().revision;
    let scheduled = ui
        .drain_inspection_changes(recording)
        .expect("recording should be active");
    assert_eq!(scheduled.revision, scheduled_revision);
    assert_eq!(
        scheduled
            .timeline
            .expect("timeline mutation should produce live inspection state")
            .pending_cues,
        1
    );

    assert!(ui.cancel_timeline_cue(cue));
    let canceled = ui
        .drain_inspection_changes(recording)
        .expect("recording should be active");
    assert_eq!(
        canceled
            .timeline
            .expect("successful cancellation should update live inspection")
            .pending_cues,
        0
    );

    assert!(!ui.cancel_timeline_cue(cue));
    assert!(
        ui.drain_inspection_changes(recording)
            .expect("recording should be active")
            .is_empty(),
        "a rejected timeline mutation should not invalidate inspection"
    );
}

#[test]
fn style_vocabulary_records_only_real_registrations() {
    let mut ui = Ui::new();
    let recording = ui.begin_live_inspection_recording();
    ui.clear_inspection_changes(recording);

    let class = ui.class_id(".inspectable");
    let registered = ui
        .drain_inspection_changes(recording)
        .expect("recording should be active");
    assert_eq!(
        registered
            .style_vocabulary
            .expect("a new style name should update live inspection")
            .class_name(class),
        Some(".inspectable")
    );

    assert_eq!(ui.class_id(".inspectable"), class);
    assert!(
        ui.drain_inspection_changes(recording)
            .expect("recording should be active")
            .is_empty(),
        "resolving an existing style name should not create a revision"
    );
}

#[test]
fn inspection_snapshot_reports_timeline_counts() {
    let mut ui = Ui::new();
    let root = ui.root();
    let scoped = ui.append(root, crate::Panel::new());

    ui.schedule_timeline_cue(10, 1);
    ui.schedule_element_timeline_cue(scoped, 20, 2)
        .expect("fresh element should accept scoped cue");

    let snapshot = ui.inspection_snapshot();
    assert_eq!(snapshot.timeline.pending_cues, 2);
    assert_eq!(snapshot.timeline.targets, 0);
    assert_eq!(snapshot.timeline.active_transitions, 0);
    assert_eq!(snapshot.timeline.active_effects, 0);
    assert_eq!(snapshot.timeline.pending_transitions, 0);
}

#[test]
fn inspection_snapshot_reports_retained_timeline_animations() {
    use crate::timeline_runtime::{ChangeCause, ResolvedTransition};

    let mut ui = Ui::new();
    let root = ui.root();
    let panel = ui.append(root, crate::Panel::new());
    let opacity_target = PresentationTarget::property(ui.properties().opacity.id());

    ui.set_now(0);
    ui.set_presentation_target(panel, opacity_target, 1.0_f32, ChangeCause::Other);
    ui.request_presentation_transition(panel, opacity_target, ResolvedTransition::linear(100));
    ui.set_presentation_target(panel, opacity_target, 0.5_f32, ChangeCause::Interaction);
    let effect_id = ui
        .animate(
            panel,
            PresentationTarget::visual_translation(),
            EffectClip::from_keyframes([
                EffectKeyframe::new(0, PresentationValue::Offset2d(Vec2::ZERO)),
                EffectKeyframe::new(
                    millis(100),
                    PresentationValue::Offset2d(Vec2::new(12.0, 0.0)),
                ),
            ]),
        )
        .expect("visual translation effect should start");

    let snapshot = ui.inspection_snapshot();
    assert_eq!(snapshot.timeline.active_transitions, 1);
    assert_eq!(snapshot.timeline.animations.len(), 1);

    let effect = snapshot
        .timeline
        .animations
        .iter()
        .find(|row| row.id == effect_id)
        .expect("explicit effect row should be inspectable");
    assert_eq!(effect.element, panel);
    assert_eq!(effect.target, PresentationTarget::visual_translation());
    assert_eq!(effect.state, crate::motion::AnimationPlayState::Running);
    assert_eq!(effect.current_time, Some(0));
    let effect_timing = effect
        .timing_sample
        .expect("effect row should expose timing");
    assert_eq!(effect_timing.phase, crate::motion::TimingPhase::Active);
    assert_eq!(effect_timing.iteration, Some(0));
    assert_eq!(effect_timing.progress, Some(0.0));
    assert_eq!(effect_timing.eased_progress, Some(0.0));
    assert_eq!(effect.playback_rate, 1.0);
    assert_eq!(effect.composite, crate::motion::CompositeOperation::Replace);
    assert_eq!(effect.value_kind, Some(PresentationValueKind::Offset2d));
    assert_eq!(
        effect.timeline,
        crate::motion::AnimationTimelineId::DOCUMENT
    );

    assert!(ui.cancel_animation(effect_id));
    let snapshot = ui.inspection_snapshot();
    assert_eq!(snapshot.timeline.active_transitions, 1);
    assert!(snapshot.timeline.animations.is_empty());

    ui.set_now(millis(100));
    let snapshot = ui.inspection_snapshot();
    assert_eq!(snapshot.timeline.active_transitions, 0);
    assert!(snapshot.timeline.animations.is_empty());
}

#[test]
fn visual_transform_updates_composition_without_changing_layout_bounds() {
    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::flex().logical_size(200.0, 100.0));
    ui.set_box_padding(root, understory_presentation::Edges::all(10.0));
    let child = ui.insert_child(root);
    ui.set_layout(child, Layout::new().logical_size(30.0, 20.0));

    ui.compute_layout(Size::new(200.0, 100.0));
    let child_layer = ui.composition.layer_for(child).unwrap();
    let bounds = ui.effective_bounds(child);

    ui.set_local(child, ui.properties().visual_transform, Affine::scale(2.0));
    ui.flush_composition();

    let layers = ui.composition_layers();
    assert_eq!(ui.effective_bounds(child), bounds);
    assert_eq!(
        layers
            .world_transform(child_layer)
            .transform_point(Point::ZERO),
        Some(Point::new(10.0, 10.0))
    );
    assert_eq!(
        layers
            .world_transform(child_layer)
            .transform_point(Point::new(5.0, 0.0)),
        Some(Point::new(20.0, 10.0))
    );
}

#[test]
fn scene_composition_applies_effective_layer_opacity() {
    use crate::Panel;

    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::flex().logical_size(100.0, 60.0));
    let child = ui.append(
        root,
        Panel::new().layout(Layout::new().logical_size(40.0, 30.0)),
    );
    ui.set_local(
        child,
        ui.properties().surface.background,
        Some(Brush::Solid(Color::from_rgba8(0x40, 0x80, 0xff, 0xff))),
    );
    ui.set_local(child, ui.properties().opacity, 0.5_f32);

    ui.compute_layout(Size::new(100.0, 60.0));
    let mut output = Scene::new();
    ui.paint(&mut output);

    let has_half_opacity_group = output.commands().iter().any(|command| {
        let Command::PushGroup(group) = command else {
            return false;
        };
        (output.group(*group).composite.alpha - 0.5).abs() <= f32::EPSILON
    });
    assert!(has_half_opacity_group);
}

#[test]
fn composition_layer_is_destroyed_with_element() {
    let mut ui = Ui::new();
    let root = ui.root();
    let child = ui.insert_child(root);
    let layer = ui.composition.layer_for(child).unwrap();

    ui.flush_composition();
    assert!(ui.composition_changes().added.contains(&layer.index()));

    ui.remove(child);
    ui.flush_composition();

    assert!(ui.composition.layer_for(child).is_none());
    assert!(!ui.composition_layers().is_alive(layer));
    assert!(ui.composition_changes().removed.contains(&layer.index()));
}

#[test]
fn composition_omits_transient_layers_and_reports_reused_slots() {
    let mut ui = Ui::new();
    let root = ui.root();
    ui.flush_composition();

    let transient = ui.insert_child(root);
    ui.remove(transient);
    ui.flush_composition();
    assert!(ui.composition_changes().added.is_empty());
    assert!(ui.composition_changes().removed.is_empty());

    let original = ui.insert_child(root);
    let old = ui.composition.layer_for(original).unwrap();
    ui.flush_composition();

    ui.remove(original);
    let replacement = ui.insert_child(root);
    let new = ui.composition.layer_for(replacement).unwrap();
    ui.flush_composition();
    assert_ne!(new, old);
    assert_eq!(new.index(), old.index());
    assert_eq!(ui.composition_changes().removed, [old.index()]);
    assert_eq!(ui.composition_changes().added, [new.index()]);
}

#[test]
fn owned_surface_starts_at_first_draw_and_survives_a_clear() {
    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::new().logical_size(40.0, 40.0));
    ui.compute_layout(Size::new(40.0, 40.0));
    let layer = ui.composition.layer_for(root).unwrap();
    assert_eq!(ui.composition_layers().content(layer), None);

    let mut output = Scene::new();
    ui.paint(&mut output);
    assert!(output.is_empty());
    assert_eq!(ui.frame_stats().rebuilt_surfaces, 0);
    assert_eq!(ui.composition_surfaces().count(), 0);
    assert_eq!(ui.composition_surface_updates().count(), 0);

    let background = ui.properties().surface.background;
    let brush = Brush::Solid(Color::from_rgba8(0xff, 0, 0, 0xff));
    ui.set_local(root, background, Some(brush.clone()));
    let recording = ui.begin_live_inspection_recording();
    ui.paint(&mut output);
    let surface = ui.composition_layers().content(layer).unwrap();
    assert_eq!(ui.composition_changes().content, [layer.index()]);
    assert_eq!(ui.frame_stats().rebuilt_surfaces, 1);
    assert!(!output.is_empty());
    let changes = ui.drain_inspection_changes(recording).unwrap();
    let row = changes
        .tree
        .updated
        .iter()
        .find(|row| row.id == root)
        .unwrap();
    let expected = crate::inspection::SurfaceInspectionId::from_surface(surface);
    assert_eq!(row.surface, Some(expected));
    ui.end_live_inspection_recording(recording);

    ui.set_local(root, background, None);
    ui.paint(&mut output);
    assert!(output.is_empty());
    let updates = ui.composition_surface_updates().collect::<Vec<_>>();
    assert_eq!(updates.len(), 1);
    assert_eq!(updates[0].surface(), surface);
    assert!(updates[0].scene().is_empty());
    assert_eq!(ui.composition_layers().content(layer), Some(surface));

    ui.set_local(root, background, Some(brush));
    ui.paint(&mut output);
    assert_eq!(ui.composition_layers().content(layer), Some(surface));
    assert!(!output.is_empty());
    ui.paint(&mut output);
    assert_eq!(ui.composition_surface_updates().count(), 0);
}

#[test]
fn external_surface_has_immediate_identity_without_an_owned_scene() {
    #[derive(Debug)]
    struct External;
    impl Widget for External {
        fn composition_policy(&self) -> CompositionPolicy {
            CompositionPolicy::External
        }
    }

    let mut ui = Ui::new();
    let id = ui.append_widget(ui.root(), Box::new(External));
    let layer = ui.composition.layer_for(id).unwrap();
    let surface = ui.composition_layers().content(layer).unwrap();
    ui.compute_layout(Size::new(40.0, 40.0));
    ui.refresh_presentation_surfaces();
    assert_eq!(ui.composition_layers().content(layer), Some(surface));
    assert!(ui.composition.surface(surface).is_none());
    assert!(
        !ui.composition_surface_updates()
            .any(|update| update.surface() == surface)
    );
}

#[test]
fn paint_rebuilds_root_composition_surface() {
    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::flex().logical_size(40.0, 20.0));
    ui.set_local(
        root,
        ui.properties().surface.background,
        Some(Brush::Solid(Color::from_rgba8(0xff, 0x00, 0x00, 0xff))),
    );
    ui.compute_layout(Size::new(40.0, 20.0));

    let mut output = Scene::new();
    ui.paint(&mut output);

    let root_layer = ui.composition.layer_for(root).unwrap();
    let root_surface = ui.composition.surface_for(root).unwrap();
    assert_eq!(
        ui.composition_layers().content(root_layer),
        Some(root_surface)
    );
    assert!(!ui.composition.surface(root_surface).unwrap().is_empty());
    assert!(!output.is_empty());

    let updates: Vec<_> = ui
        .composition_surface_updates()
        .map(|surface| surface.surface())
        .collect();
    assert_eq!(updates, vec![root_surface]);

    assert!(
        ui.composition_surfaces()
            .any(|surface| surface.surface() == root_surface && !surface.scene().is_empty())
    );
}

#[test]
fn render_composition_uses_the_last_refreshed_scenes() {
    let mut ui = Ui::new();
    let root = ui.root();
    let background = ui.properties().surface.background;
    ui.set_layout(root, Layout::flex().logical_size(40.0, 20.0));
    ui.set_local(
        root,
        background,
        Some(Brush::Solid(Color::from_rgba8(0xff, 0x00, 0x00, 0xff))),
    );
    ui.compute_layout(Size::new(40.0, 20.0));
    ui.refresh_presentation_surfaces();

    ui.set_local(root, background, None);
    let mut output = Scene::new();
    ui.render_composition(&mut output);
    assert!(
        !output.is_empty(),
        "rendering must preserve the recorded background"
    );

    ui.refresh_presentation_surfaces();
    ui.render_composition(&mut output);
    assert!(
        output.is_empty(),
        "refreshing must clear the previous background"
    );
}

#[test]
fn paint_rebuilds_child_composition_surfaces() {
    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::column(0.0).logical_size(40.0, 40.0));
    let child = ui.insert_child(root);
    ui.set_layout(child, Layout::new().logical_size(20.0, 20.0));
    ui.set_local(
        child,
        ui.properties().surface.background,
        Some(Brush::Solid(Color::from_rgba8(0x00, 0xff, 0x00, 0xff))),
    );
    ui.compute_layout(Size::new(40.0, 40.0));

    let mut output = Scene::new();
    ui.paint(&mut output);

    assert_eq!(ui.composition.surface_for(root), None);
    assert_eq!(ui.frame_stats().composition_surfaces, 1);
    let child_layer = ui.composition.layer_for(child).unwrap();
    let child_surface = ui.composition.surface_for(child).unwrap();
    assert_eq!(
        ui.composition_layers().content(child_layer),
        Some(child_surface)
    );
    assert!(!ui.composition.surface(child_surface).unwrap().is_empty());
    assert!(
        ui.composition_surface_updates()
            .any(|surface| surface.surface() == child_surface)
    );
    assert!(!output.is_empty());

    ui.set_local(
        child,
        ui.properties().surface.background,
        Some(Brush::Solid(Color::from_rgba8(0xff, 0xff, 0x00, 0xff))),
    );
    ui.paint(&mut output);
    let updates: Vec<_> = ui
        .composition_surface_updates()
        .map(|surface| surface.surface())
        .collect();
    assert_eq!(updates, vec![child_surface]);
    assert_eq!(ui.frame_stats().composition_surface_updates, 1);

    let live = ui.frame_stats().composition_surfaces;
    ui.remove(child);
    assert_eq!(ui.frame_stats().composition_surfaces, live - 1);
    assert_eq!(ui.frame_stats().composition_surface_updates, 0);
    assert!(ui.composition_surface_updates().next().is_none());
}

#[test]
fn composition_policy_can_make_container_only_layer() {
    use crate::widget::{AppendSpec, Widget};

    #[derive(Debug)]
    struct ContainerOnlyWidget;

    impl Widget for ContainerOnlyWidget {
        fn type_tag(&self) -> Option<understory_style::TypeTag> {
            None
        }

        fn composition_policy(&self) -> CompositionPolicy {
            CompositionPolicy::Container
        }
    }

    struct ContainerOnly;

    impl AppendSpec for ContainerOnly {
        fn append_to(self, ui: &mut Ui, parent: ElementId) -> ElementId {
            ui.append_widget(parent, Box::new(ContainerOnlyWidget))
        }
    }

    let mut ui = Ui::new();
    let root = ui.root();
    let container = ui.append(root, ContainerOnly);

    let layer = ui.composition.layer_for(container).unwrap();
    assert_eq!(ui.composition_layers().content(layer), None);
    assert_eq!(ui.composition.surface_for(container), None);
}

#[test]
fn overlay_composition_policy_parents_layer_under_overlay_root() {
    use crate::widget::{AppendSpec, Widget};

    #[derive(Debug)]
    struct OverlayWidget;

    impl Widget for OverlayWidget {
        fn type_tag(&self) -> Option<understory_style::TypeTag> {
            None
        }

        fn composition_policy(&self) -> CompositionPolicy {
            CompositionPolicy::OverlayScene
        }
    }

    struct OverlayOnly;

    impl AppendSpec for OverlayOnly {
        fn append_to(self, ui: &mut Ui, parent: ElementId) -> ElementId {
            ui.append_widget(parent, Box::new(OverlayWidget))
        }
    }

    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::column(0.0).logical_size(100.0, 100.0));
    ui.set_box_padding(root, understory_presentation::Edges::all(10.0));
    let parent = ui.insert_child(root);
    ui.set_layout(parent, Layout::column(0.0).logical_size(50.0, 50.0));
    ui.set_box_padding(parent, understory_presentation::Edges::all(7.0));
    let overlay = ui.append(parent, OverlayOnly);
    ui.set_layout(overlay, Layout::new().logical_size(10.0, 10.0));

    ui.compute_layout(Size::new(100.0, 100.0));

    let overlay_root = ui
        .composition
        .overlay_root()
        .expect("composition should create an overlay root");
    let overlay_layer = ui.composition.layer_for(overlay).unwrap();
    let layers = ui.composition_layers();
    assert_eq!(layers.parent(overlay_layer), Some(overlay_root));
    assert_eq!(layers.content(overlay_root), None);
    assert_eq!(layers.roots().last(), Some(&overlay_root));
    assert_eq!(
        layers
            .world_transform(overlay_layer)
            .transform_point(Point::ZERO),
        Some(ui.effective_bounds(overlay).origin())
    );
    ui.refresh_presentation_surfaces();
    assert_eq!(ui.composition_layers().content(overlay_layer), None);
    ui.set_local(
        overlay,
        ui.properties().surface.background,
        Some(Brush::Solid(Color::from_rgba8(0xff, 0, 0, 0xff))),
    );
    ui.refresh_presentation_surfaces();
    assert!(ui.composition_layers().content(overlay_layer).is_some());
    assert_eq!(ui.composition_changes().content, [overlay_layer.index()]);
}

#[test]
fn translating_a_group_only_invalidates_transforms() {
    let mut ui = Ui::new();
    let root = ui.root();
    let child = ui.insert_child(root);
    ui.compute_layout(Size::new(120.0, 80.0));
    ui.paint(&mut Scene::new());
    let shift = Affine::translate((8., 0.));
    ui.set_visual_transform(root, shift);
    ui.flush_composition();
    let changes = ui.composition_changes();
    assert_eq!(changes.transforms.len(), 2);
    assert!(
        changes
            .transforms
            .contains(&ui.composition.layer_for(child).unwrap().index())
    );
    assert!(changes.opacities.is_empty());
    assert!(!changes.topology_changed);
    ui.set_visual_transform(root, shift);
    ui.flush_composition();
    assert!(ui.composition_changes().is_empty());
}

#[test]
fn opacity_changes_only_invalidate_distinct_clamped_values() {
    let mut ui = Ui::new();
    let root = ui.root();
    let child = ui.insert_child(root);
    ui.compute_layout(Size::new(120.0, 80.0));
    ui.paint(&mut Scene::new());
    let opacity = ui.properties().opacity;
    ui.set_local(root, opacity, 0.5);
    ui.flush_composition();
    let child_layer = ui.composition.layer_for(child).unwrap();
    let changes = ui.composition_changes();
    assert!(changes.transforms.is_empty());
    assert!(changes.opacities.contains(&child_layer.index()));
    assert_eq!(ui.composition_layers().effective_opacity(child_layer), 0.5);

    ui.set_local(root, opacity, 2.0);
    ui.flush_composition();
    assert_eq!(ui.composition_layers().effective_opacity(child_layer), 1.0);
    ui.set_local(root, opacity, 1.5);
    ui.flush_composition();
    assert!(ui.composition_changes().is_empty());
}

#[test]
fn repeated_layer_offset_preserves_the_visual_transform() {
    let mut ui = Ui::new();
    let root = ui.root();
    ui.compute_layout(Size::new(120.0, 80.0));
    ui.set_visual_transform(root, Affine::translate((5., 0.)));
    ui.flush_composition();
    let offset = Vec2::new(2.0, 3.0);
    ui.composition.set_layer_offset(root, offset);
    ui.flush_composition();
    let layer = ui.composition.layer_for(root).unwrap();
    let world = ui.composition_layers().world_transform(layer);
    assert_eq!(
        world.transform_point(Point::ORIGIN),
        Some(Point::new(7., 3.))
    );
    ui.composition.set_layer_offset(root, offset);
    ui.flush_composition();
    assert!(ui.composition_changes().is_empty());
}

#[test]
fn unchanged_arrangement_skips_bounds_writes_but_resize_reaches_descendants() {
    let mut ui = Ui::new();
    let root = ui.root();
    let child = ui.insert_child(root);
    ui.set_layout(root, Layout::flex().percent_size(1.0, 1.0));
    ui.set_layout(child, Layout::new().flex_grow(1.0).align_self_stretch());
    ui.compute_layout(Size::new(200.0, 100.0));

    ui.reset_frame_stats();
    ui.mark_channels(root, ARRANGE.into());
    ui.compute_layout(Size::new(200.0, 100.0));
    assert_eq!(ui.frame_stats().bounds_written, 0);

    ui.compute_layout(Size::new(300.0, 120.0));
    assert_eq!(ui.frame_stats().bounds_written, 2);
    assert_eq!(
        ui.effective_bounds(child),
        Rect::new(0.0, 0.0, 300.0, 120.0)
    );
}

#[test]
fn arrangement_updates_unmarked_siblings_and_same_size_hidden_subtrees() {
    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::row(0.0).logical_size(200.0, 60.0));
    let first = ui.insert_child(root);
    let parent = ui.insert_child(root);
    let leaf = ui.insert_child(parent);
    for id in [first, parent, leaf] {
        ui.set_layout(id, Layout::new().logical_size(40.0, 40.0));
    }
    let viewport = Size::new(200.0, 60.0);
    ui.compute_layout(viewport);
    let point = Point::new(50.0, 10.0);
    assert_eq!(ui.hit_test(point), Some(leaf));
    ui.set_layout(first, Layout::new().logical_size(80.0, 40.0));
    ui.compute_layout(viewport);
    assert_eq!(ui.hit_test(point), Some(first));
    let moved = Point::new(90.0, 10.0);
    assert_eq!(ui.hit_test(moved), Some(leaf));
    let layer = ui.composition.layer_for(leaf).unwrap();
    ui.set_visibility(parent, crate::Visibility::Hidden);
    ui.compute_layout(viewport);
    assert_ne!(ui.hit_test(moved), Some(leaf));
    assert!(ui.composition_layers().effective_hidden(layer));
    ui.set_visibility(parent, crate::Visibility::Visible);
    ui.compute_layout(viewport);
    assert_eq!(ui.hit_test(moved), Some(leaf));
    assert!(!ui.composition_layers().effective_hidden(layer));
}

#[test]
fn arrangement_rechecks_picking_only_in_the_dirty_branch_when_bounds_match() {
    use alloc::rc::Rc;
    use core::cell::Cell;

    #[derive(Debug)]
    struct PickProbe(Rc<Cell<bool>>);

    impl Widget for PickProbe {
        fn is_hit_test_visible(&self, _element: &Element) -> bool {
            self.0.set(true);
            true
        }
    }

    let mut ui = Ui::new();
    let root = ui.root();
    let checked = Rc::new(Cell::new(false));
    let leaf = ui.append_widget(root, Box::new(PickProbe(Rc::clone(&checked))));
    let sibling = ui.insert_child(root);
    let viewport = Size::new(100.0, 100.0);
    ui.compute_layout(viewport);
    assert!(checked.replace(false));

    ui.mark_channels(sibling, ARRANGE.into());
    ui.compute_layout(viewport);
    assert!(!checked.get());

    ui.mark_channels(leaf, ARRANGE.into());
    ui.compute_layout(viewport);
    assert!(checked.get());
}

#[test]
fn replacing_a_widget_in_place_discovers_its_layout_hooks() {
    use alloc::rc::Rc;
    use core::cell::Cell;

    #[derive(Debug)]
    struct Empty;
    impl Widget for Empty {}

    #[derive(Debug)]
    struct Active(Rc<Cell<usize>>);
    impl Widget for Active {
        fn arrange(&mut self, _ctx: &mut crate::ArrangeContext<'_>) -> crate::ArrangeResult {
            self.0.set(self.0.get() + 1);
            crate::ArrangeResult::UNCHANGED
        }

        fn realize_elements(
            &mut self,
            _ctx: &mut crate::ElementRealizeContext<'_>,
        ) -> crate::ElementRealizeResult {
            self.0.set(self.0.get() + 1);
            crate::ElementRealizeResult::UNCHANGED
        }
    }

    let mut ui = Ui::new();
    let id = ui.append_widget(ui.root(), Box::new(Empty));
    let size = Size::new(120.0, 80.0);
    ui.compute_layout(size);
    let calls = Rc::new(Cell::new(0));
    ui.replace_widget(id, Box::new(Active(Rc::clone(&calls))), LAYOUT.into());
    ui.compute_layout(size);
    assert_eq!(calls.get(), 2);

    ui.reset_frame_stats();
    ui.mark_channels(id, LAYOUT.into());
    ui.compute_layout(size);
    assert_eq!(calls.get(), 4);
    assert_eq!(ui.frame_stats().element_realize_visits, 1);
}

#[test]
fn arrangement_checks_rounding_below_an_unchanged_sibling() {
    let mut ui = Ui::new();
    let root = ui.root();
    let first = ui.insert_child(root);
    let sibling = ui.insert_child(root);
    let leaf = ui.insert_child(sibling);
    ui.set_layout(root, Layout::row(0.).logical_size(120., 40.));
    ui.set_layout(first, Layout::new().logical_size(10., 40.));
    ui.set_layout(sibling, Layout::new().logical_size(50., 40.));
    ui.set_layout(leaf, Layout::new().logical_size(10.375, 10.));
    let viewport = Size::new(120., 40.);
    ui.compute_layout(viewport);
    let old = ui.effective_bounds(sibling);
    assert_eq!(ui.effective_bounds(leaf).width(), 10.);
    ui.reset_frame_stats();
    // The sibling rounds to the same rectangle, but its child's cumulative
    // fractional right edge crosses a pixel boundary.
    ui.set_layout(first, Layout::new().logical_size(10.25, 40.));
    ui.compute_layout(viewport);
    assert_eq!(ui.effective_bounds(sibling), old);
    assert_eq!(ui.effective_bounds(leaf).width(), 11.);
    assert_eq!(ui.hit_test(Point::new(20.5, 5.)), Some(leaf));
    assert_eq!(ui.frame_stats().bounds_written, 1);
    assert_eq!(ui.frame_stats().geometry_refreshes, 2);
}

#[test]
fn arrangement_without_a_solve_visits_only_the_requested_subtree() {
    #[derive(Debug)]
    struct Viewport;
    impl Widget for Viewport {
        fn child_layout_offset(&self, _: &Element) -> Vec2 {
            Vec2::new(-5., 0.)
        }
        fn is_hit_test_subtree_visible(&self, _: &Element) -> bool {
            false
        }
    }
    let mut ui = Ui::new();
    let root = ui.root();
    let viewport = Size::new(200., 80.);
    let parent = ui.append_widget(root, Box::new(Viewport));
    let middle = ui.insert_child(parent);
    let target = ui.insert_child(middle);
    let child = ui.insert_child(target);
    let sibling = ui.insert_child(root);
    ui.set_layout(
        parent,
        Layout::new().logical_size(90., 80.).absolute_at(30., 0.),
    );
    ui.set_layout(
        sibling,
        Layout::new().logical_size(40., 40.).absolute_at(150., 0.),
    );
    for id in [middle, target, child] {
        ui.set_layout(id, Layout::new().logical_size(50., 40.));
    }
    ui.compute_layout(viewport);
    let point = Point::new(35., 10.);
    let original_hit = ui.hit_test(point);
    assert_ne!(original_hit, Some(child));
    ui.reset_frame_stats();
    ui.mark_channels(target, ARRANGE.into());
    ui.compute_layout(viewport);
    assert_eq!(ui.effective_bounds(child).x0, 25.);
    assert_eq!(ui.hit_test(point), original_hit);
    assert_eq!(ui.frame_stats().layout_passes, 0);
    assert_eq!(ui.frame_stats().bounds_written, 0);
    assert_eq!(ui.frame_stats().layout_boxes_rounded, 0);
    assert_eq!(ui.frame_stats().geometry_refreshes, 2);

    // A marked child must not be visited twice if an ancestor is also dirty.
    ui.reset_frame_stats();
    ui.mark_channels(child, ARRANGE.into());
    ui.mark_channels(middle, ARRANGE.into());
    ui.compute_layout(viewport);
    assert_eq!(ui.frame_stats().layout_boxes_rounded, 0);
    assert_eq!(ui.frame_stats().geometry_refreshes, 3);
    assert_eq!(ui.hit_test(point), original_hit);
}

#[test]
fn reusable_arrangement_observes_inputs_and_can_return_to_every_pass() {
    #[derive(Debug)]
    struct Probe(ElementId);
    impl Widget for Probe {
        fn arrange(&mut self, ctx: &mut crate::ArrangeContext<'_>) -> crate::ArrangeResult {
            let ui = ctx.ui();
            if ui.resolved_value(self.0, ui.properties().value) == Some(0.) {
                crate::ArrangeResult::UNCHANGED.reuse_until_inputs_change()
            } else {
                crate::ArrangeResult::UNCHANGED
            }
        }
    }
    let mut ui = Ui::new();
    let root = ui.root();
    let source = ui.insert_child(root);
    let reader = ui.append_widget(root, Box::new(Probe(source)));
    let viewport = Size::new(120., 40.);
    ui.compute_layout(viewport);
    ui.reset_frame_stats();
    ui.mark_channels(source, LAYOUT.into());
    ui.compute_layout(viewport);
    assert_eq!(ui.frame_stats().arrange_widget_reuses, 1);
    assert_eq!(ui.frame_stats().arrange_widget_visits, 0);
    ui.mark_channels(reader, LAYOUT.into());
    ui.compute_layout(viewport);
    assert_eq!(ui.frame_stats().arrange_widget_visits, 1);
    ui.reset_frame_stats();
    ui.insert_child(root);
    ui.compute_layout(viewport);
    // Structural changes rediscover both the root and our probe.
    assert_eq!(ui.frame_stats().arrange_widget_visits, 2);
    ui.reset_frame_stats();
    ui.set_local(source, ui.properties().value, 0.5);
    ui.compute_layout(viewport);
    assert_eq!(ui.frame_stats().arrange_widget_visits, 1);
    ui.mark_channels(source, LAYOUT.into());
    ui.compute_layout(viewport);
    assert_eq!(ui.frame_stats().arrange_widget_visits, 2);
}

#[test]
fn arranging_one_descendant_keeps_the_placed_overlay_origin() {
    let mut ui = Ui::new();
    let root = ui.root();
    let viewport = Size::new(200., 120.);
    let overlay = ui.insert_child(root);
    let content = ui.insert_child(overlay);
    ui.set_layout(overlay, Layout::new().logical_size(50., 50.));
    ui.set_layout(content, Layout::new().logical_size(20., 20.));
    ui.compute_layout(viewport);
    let placed = Point::new(70., 40.);
    ui.arrange_overlay_at(overlay, placed);
    assert_eq!(ui.effective_bounds(content).origin(), placed);
    ui.set_layout(content, Layout::new().logical_size(30., 20.));
    ui.compute_layout(viewport);
    assert_eq!(ui.effective_bounds(content).origin(), placed);
    assert_eq!(ui.hit_test(Point::new(95., 48.)), Some(content));
}

#[test]
fn resizing_the_viewport_keeps_fixed_branches_intact() {
    let mut ui = Ui::new();
    let root = ui.root();
    let fixed = ui.insert_child(root);
    let fluid = ui.insert_child(root);
    ui.set_layout(root, Layout::column(0.).percent_size(1., 1.));
    ui.set_layout(
        fixed,
        Layout::new().logical_size(50., 20.).absolute_at(0., 0.),
    );
    ui.set_layout(
        fluid,
        Layout::new().percent_size(0.5, 0.5).absolute_at(0., 40.),
    );
    ui.compute_layout(Size::new(200., 80.));
    let original = ui.effective_bounds(fixed);
    assert_eq!(ui.effective_bounds(fluid).width(), 100.);
    ui.reset_frame_stats();
    ui.compute_layout(Size::new(300., 80.));
    assert_eq!(ui.effective_bounds(fixed), original);
    assert_eq!(ui.effective_bounds(fluid).width(), 150.);
    assert_eq!(ui.hit_test(Point::new(140., 60.)), Some(fluid));
    let stats = ui.frame_stats();
    assert_eq!(stats.layout_style_updates, 0);
    assert_eq!(stats.layout_boxes_rounded, 3);
    assert_eq!(stats.geometry_refreshes, 2);
}

#[test]
fn resizing_moves_descendants_with_a_fixed_width_rtl_root() {
    let mut ui = Ui::new();
    let root = ui.root();
    let child = ui.insert_child(root);
    ui.set_layout_direction(root, crate::LayoutDirection::Rtl);
    ui.set_layout(root, Layout::row(0.).logical_size(100., 40.));
    ui.set_layout(child, Layout::new().logical_size(20., 20.));
    ui.compute_layout(Size::new(200., 40.));
    let before = ui.effective_bounds(child);
    ui.compute_layout(Size::new(240., 40.));
    let after = ui.effective_bounds(child);
    assert_eq!(after, before + Vec2::new(40., 0.));
    assert_eq!(ui.hit_test(after.center()), Some(child));
    assert_ne!(ui.hit_test(before.center()), Some(child));
}

#[test]
fn collapsed_container_clears_positioned_descendant_bounds() {
    let mut ui = Ui::new();
    let viewport = Size::new(240., 120.);
    let parent = ui.insert_child(ui.root());
    let child = ui.insert_child(parent);
    ui.set_layout(
        parent,
        Layout::new().logical_size(100., 60.).absolute_at(40., 10.),
    );
    ui.set_layout(child, Layout::new().logical_size(20., 10.));
    ui.compute_layout(viewport);
    assert_eq!(ui.effective_bounds(child), Rect::new(40., 10., 60., 20.));
    // Change placement during collapse. The child was never recorded in
    // the solver's list of positioned children before this pass.
    ui.set_layout(child, Layout::new().absolute_at(5., 3.));
    ui.set_visibility(parent, crate::Visibility::Collapsed);
    ui.compute_layout(viewport);
    assert_eq!(ui.effective_bounds(child), Rect::ZERO);
    ui.set_visibility(parent, crate::Visibility::Visible);
    ui.compute_layout(viewport);
    let restored = Rect::new(45., 13., 65., 23.);
    assert_eq!(ui.effective_bounds(child), restored);
    assert_eq!(ui.hit_test(restored.center()), Some(child));
}

#[test]
fn nested_fractional_positions_round_in_viewport_coordinates() {
    let mut ui = Ui::new();
    let parent = ui.insert_child(ui.root());
    let child = ui.insert_child(parent);
    ui.set_layout(
        parent,
        Layout::new().logical_size(80., 40.).absolute_at(10.25, 0.),
    );
    ui.set_layout(
        child,
        Layout::new().logical_size(20., 10.).absolute_at(0.375, 0.),
    );
    ui.compute_layout(Size::new(120., 40.));
    // 10.25 + 0.375 rounds to 11 even though each local offset rounds down.
    assert_eq!(ui.effective_bounds(child), Rect::new(11., 0., 31., 10.));
    assert_eq!(ui.hit_test(Point::new(30.5, 5.)), Some(child));
}
