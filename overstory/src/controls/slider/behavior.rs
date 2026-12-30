// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Runtime behavior for `Slider`.

use crate::behavior::{ArrangeContext, ArrangeResult, WidgetEventContext};
use crate::binding::LocalState;
use crate::controls::edit::{EditPhase, ValueEdit};
use crate::controls::range::ScalarRange;
use crate::controls::support::{
    CallbackSlot, EventHandler, InlineArrowDirection, action_numeric_value, inline_arrow_direction,
    read_local_or,
};
use crate::element::{Element, ElementId};
use crate::event_runtime::{ClickEvent, DragEvent, KeyEvent, PointerRoutedEvent};
use crate::layouts::LayoutPlacement;
use crate::template::TemplateContract;
use crate::ui::Ui;
use crate::widget::Widget;

use super::ids::{
    DEFAULT_LARGE_CHANGE_FRACTION, DEFAULT_SMALL_CHANGE_FRACTION, SLIDER_HEIGHT, SLIDER_WIDTH,
    SLOT_SLIDER_AXIS, SLOT_SLIDER_THUMB, SLOT_SLIDER_TICK, SLOT_SLIDER_TICK_LABEL,
    SLOT_SLIDER_TRACK, THUMB_DIAMETER, TRACK_HEIGHT, TYPE_SLIDER,
};
use super::template::{RulerLayout, format_tick_value};

/// Per-element widget for `Slider`.
///
/// Value, min, and max live in the property store. The widget owns interaction
/// state and keeps the default thumb slot synchronized to the resolved value.
pub(crate) struct SliderWidget {
    drag: Option<SliderDragState>,
    value_state: Option<LocalState<f64>>,
    edit: Option<CallbackSlot<ValueEdit<f64>>>,
    ruler: Option<RulerLayout>,
}

impl SliderWidget {
    pub(super) fn new(
        edit: Option<EventHandler<ValueEdit<f64>>>,
        value_state: Option<LocalState<f64>>,
    ) -> Self {
        Self {
            drag: None,
            value_state,
            edit: edit.map(|handler| CallbackSlot::new(Some(handler))),
            ruler: None,
        }
    }

    fn notify(
        &self,
        ui: &mut Ui,
        element: ElementId,
        initial_value: f64,
        value: f64,
        phase: EditPhase,
    ) {
        if let Some(handler) = &self.edit {
            handler.dispatch_edit(
                ui,
                ValueEdit {
                    element,
                    initial_value,
                    value,
                    phase,
                },
            );
        }
    }

    fn discrete(&mut self, ui: &mut Ui, slider: ElementId, change: Option<SliderValueDelta>) {
        let Some(delta) = change else { return };
        if self.drag.is_some() {
            // A key or accessibility action can arrive while the pointer is down.
            self.finish_drag(ui, slider, delta.previous_value);
            ui.clear_pointer_session();
        }
        let start = delta.previous_value;
        self.notify(ui, slider, start, start, EditPhase::Began);
        self.notify(ui, slider, start, delta.value, EditPhase::Committed);
    }

    fn finish_drag(&mut self, ui: &mut Ui, slider: ElementId, value: f64) {
        let Some(drag) = self.drag.take() else { return };
        ui.finish_pointer_edit();
        let phase = if value == drag.preview {
            EditPhase::Committed
        } else {
            EditPhase::Superseded
        };
        self.notify(ui, slider, drag.start_value, value, phase);
    }

    fn capture_lost(ui: &mut Ui, slider: ElementId) {
        let Some(widget) = ui.widget_state_mut::<Self>(slider) else {
            return;
        };
        let Some(drag) = widget.drag.take() else {
            return;
        };
        let handler = widget.edit.clone();
        let state = widget.value_state;
        let current = slider_value(ui, slider);
        let phase = if current != drag.preview {
            EditPhase::Superseded
        } else {
            let value = ui.properties().value;
            ui.set_local(slider, value, drag.start_value);
            sync_slider_thumb_layout(ui, slider);
            if let Some(state) = state {
                // Removal may retire the endpoint before the next binding drain.
                ui.restore_bound_value(slider, state, drag.source_value, slider_value(ui, slider));
            }
            EditPhase::Cancelled
        };
        if let Some(handler) = handler {
            let value = slider_value(ui, slider);
            handler.dispatch_edit(
                ui,
                ValueEdit {
                    element: slider,
                    initial_value: drag.start_value,
                    value,
                    phase,
                },
            );
        }
    }
}

impl Default for SliderWidget {
    fn default() -> Self {
        Self::new(None, None)
    }
}

impl core::fmt::Debug for SliderWidget {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("SliderWidget").finish_non_exhaustive()
    }
}

impl Widget for SliderWidget {
    fn type_tag(&self) -> Option<understory_style::TypeTag> {
        Some(TYPE_SLIDER)
    }

    fn cursor_icon(&self, element: &Element) -> Option<cursor_icon::CursorIcon> {
        Some(
            if element.pseudos().contains(&crate::pseudos::PSEUDO_DISABLED) {
                cursor_icon::CursorIcon::Default
            } else {
                cursor_icon::CursorIcon::EwResize
            },
        )
    }

    fn accessibility_role(
        &self,
        _element: &Element,
        _ctx: &crate::AccessibilityContext<'_>,
    ) -> Option<accesskit::Role> {
        Some(accesskit::Role::Slider)
    }

    fn configure_accessibility(
        &self,
        element: &Element,
        ctx: &crate::AccessibilityContext<'_>,
        node: &mut accesskit::Node,
    ) {
        ctx.apply_numeric_range(element, node);
        node.set_orientation(accesskit::Orientation::Horizontal);
        node.set_value(format_tick_value(ctx.numeric_value(element)));
        if ctx.is_enabled(element.id()) {
            node.add_action(accesskit::Action::Increment);
            node.add_action(accesskit::Action::Decrement);
            node.add_action(accesskit::Action::SetValue);
        }
    }

    fn template_contract(&self) -> TemplateContract {
        TemplateContract::new()
            .with_required_slot(SLOT_SLIDER_THUMB)
            .with_recommended_slot(SLOT_SLIDER_TRACK)
            .with_optional_slot(SLOT_SLIDER_AXIS)
            .with_optional_slot(SLOT_SLIDER_TICK)
            .with_optional_slot(SLOT_SLIDER_TICK_LABEL)
    }

    fn handle_click(&mut self, ctx: &mut WidgetEventContext<'_>, event: ClickEvent<'_>) {
        let slider = ctx.id();
        let Some(thumb) = ctx.slot(slider, SLOT_SLIDER_THUMB) else {
            return;
        };
        if !event.is_semantic_target() {
            return;
        }
        if !ctx.is_enabled(slider) {
            return;
        }
        if event.source() == thumb {
            return;
        }
        let value =
            set_value_from_position(ctx, slider, thumb, event.position, ThumbMotion::Animate);
        self.discrete(ctx, slider, value);
        event.mark_handled();
    }

    fn handle_drag(&mut self, ctx: &mut WidgetEventContext<'_>, event: DragEvent<'_>) {
        let slider = ctx.id();
        let Some(thumb) = ctx.slot(slider, SLOT_SLIDER_THUMB) else {
            return;
        };
        if !event.is_semantic_target() {
            return;
        }
        if !ctx.is_enabled(slider) {
            return;
        }
        if let Some(drag) = self.drag {
            let value = slider_value(ctx, slider);
            if value != drag.preview {
                // An external write wins, even when the pointer keeps moving.
                self.finish_drag(ctx, slider, value);
                ctx.clear_pointer_session();
                event.mark_handled();
                return;
            }
        }
        let offset = self.drag.map_or_else(
            || {
                let bounds = ctx.effective_bounds(thumb);
                if bounds.contains(event.press_position) {
                    event.press_position.x - bounds.center().x
                } else {
                    0.
                }
            },
            |drag| drag.offset_from_thumb_center,
        );
        if let Some(delta) = set_value_from_center_position(
            ctx,
            slider,
            thumb,
            event.position.x - offset,
            ThumbMotion::Snap,
        ) {
            let start = if let Some(drag) = &mut self.drag {
                drag.preview = delta.value;
                drag.start_value
            } else {
                ctx.begin_pointer_edit(slider, Self::capture_lost);
                let start_value = delta.previous_value;
                // A pending earlier edit may not have reached the source yet.
                // Keep its raw value only if it explains the displayed value.
                let source_value = self
                    .value_state
                    .and_then(|state| state.get(ctx))
                    .filter(|&raw| slider_range(ctx, slider).clamp(raw) == start_value)
                    .unwrap_or(start_value);
                self.drag = Some(SliderDragState {
                    offset_from_thumb_center: offset,
                    start_value,
                    source_value,
                    preview: delta.value,
                });
                self.notify(ctx, slider, start_value, start_value, EditPhase::Began);
                start_value
            };
            self.notify(ctx, slider, start, delta.value, EditPhase::Preview);
        }
        event.mark_handled();
    }

    fn handle_pointer(&mut self, ctx: &mut WidgetEventContext<'_>, event: PointerRoutedEvent<'_>) {
        if ctx.routing_other_contact() || !event.is_semantic_target() || !event.is_primary_release()
        {
            return;
        }
        if let Some(drag) = self.drag {
            let slider = ctx.id();
            let value = slider_value(ctx, slider);
            // A zero-net commit must leave a clamped source unchanged too.
            if value == drag.preview
                && value == drag.start_value
                && value != drag.source_value
                && let Some(state) = self.value_state
            {
                ctx.restore_bound_value(slider, state, drag.source_value, value);
            }
            self.finish_drag(ctx, slider, value);
            event.mark_handled();
        }
    }

    fn handle_key(&mut self, ctx: &mut WidgetEventContext<'_>, event: KeyEvent<'_>) {
        use ui_events::keyboard::{Key, KeyState, NamedKey};

        let slider = ctx.id();
        let Some(thumb) = ctx.slot(slider, SLOT_SLIDER_THUMB) else {
            return;
        };
        if !event.is_target() {
            return;
        }
        if event.key.state != KeyState::Down {
            return;
        }
        if !ctx.is_enabled(slider) {
            return;
        }
        let min = read_local_or(ctx, slider, ctx.properties().minimum, 0.0);
        let max = read_local_or(ctx, slider, ctx.properties().maximum, 1.0);
        let range = ScalarRange::new(min, max);
        let small = read_change_or(
            ctx,
            slider,
            ctx.properties().small_change,
            min,
            max,
            DEFAULT_SMALL_CHANGE_FRACTION,
        );
        let large = read_change_or(
            ctx,
            slider,
            ctx.properties().large_change,
            min,
            max,
            DEFAULT_LARGE_CHANGE_FRACTION,
        );
        let current = read_local_or(ctx, slider, ctx.properties().value, min);
        let key_step = if event.key.modifiers.shift() {
            large
        } else {
            small
        };
        let inline_direction = inline_arrow_direction(ctx, slider, &event.key.key);
        let next = match &event.key.key {
            Key::Named(NamedKey::ArrowDown) => current - key_step,
            Key::Named(NamedKey::ArrowUp) => current + key_step,
            _ if inline_direction == Some(InlineArrowDirection::Start) => current - key_step,
            _ if inline_direction == Some(InlineArrowDirection::End) => current + key_step,
            Key::Named(NamedKey::PageDown) => current - large,
            Key::Named(NamedKey::PageUp) => current + large,
            Key::Named(NamedKey::Home) => min,
            Key::Named(NamedKey::End) => max,
            _ => return,
        };
        let value = set_value(ctx, slider, thumb, range.clamp(next), ThumbMotion::Animate);
        self.discrete(ctx, slider, value);
        event.mark_handled();
    }

    fn arrange(&mut self, ctx: &mut ArrangeContext<'_>) -> ArrangeResult {
        let slider = ctx.id();
        let mut changed = sync_slider_thumb_layout(ctx.ui_mut(), slider);
        let ruler = RulerLayout::for_slider(ctx.ui(), slider);
        if ruler != self.ruler {
            self.ruler = ruler;
            if let Some(ruler) = ruler {
                changed |= ruler.arrange(ctx.ui_mut(), slider);
            }
        }
        ArrangeResult::from_layout_changed(changed).reuse_until_inputs_change()
    }

    fn handle_accessibility_action(
        &mut self,
        ctx: &mut WidgetEventContext<'_>,
        request: &accesskit::ActionRequest,
    ) -> bool {
        let slider = ctx.id();
        if !ctx.is_enabled(slider) {
            return false;
        }
        let Some(element) = ctx.element() else {
            return false;
        };
        let min = ctx.get_value(element, ctx.properties().minimum);
        let max = ctx.get_value(element, ctx.properties().maximum);
        let current = ctx.get_value(element, ctx.properties().value);
        let next = match request.action {
            accesskit::Action::Increment => current + accessibility_step(ctx, element, min, max),
            accesskit::Action::Decrement => current - accessibility_step(ctx, element, min, max),
            accesskit::Action::SetValue => {
                let Some(value) = action_numeric_value(request) else {
                    return false;
                };
                value
            }
            _ => return false,
        };
        let Some(thumb) = ctx.slot(slider, SLOT_SLIDER_THUMB) else {
            return false;
        };
        let value = set_value(ctx, slider, thumb, next, ThumbMotion::Snap);
        self.discrete(ctx, slider, value);
        true
    }
}

struct SliderValueDelta {
    previous_value: f64,
    value: f64,
}

#[derive(Copy, Clone, Debug)]
struct SliderDragState {
    offset_from_thumb_center: f64,
    start_value: f64,
    source_value: f64,
    preview: f64,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum ThumbMotion {
    Snap,
    Animate,
}

fn slider_range(ui: &Ui, slider: ElementId) -> ScalarRange {
    ScalarRange::new(
        read_local_or(ui, slider, ui.properties().minimum, 0.0),
        read_local_or(ui, slider, ui.properties().maximum, 1.0),
    )
}

fn slider_value(ui: &Ui, slider: ElementId) -> f64 {
    let min = read_local_or(ui, slider, ui.properties().minimum, 0.0);
    let value_prop = ui.properties().value;
    ui.get(slider)
        .map_or(min, |element| ui.resolve_value_for(element, value_prop))
}

fn read_change_or(
    ui: &Ui,
    slider: ElementId,
    prop: understory_property::Property<f64>,
    min: f64,
    max: f64,
    default_fraction: f64,
) -> f64 {
    let range = ScalarRange::new(min, max);
    let configured = read_local_or(ui, slider, prop, 0.0);
    range.change_or_fraction(configured, default_fraction)
}

pub(super) fn thumb_left_for_value(value: f64, min: f64, max: f64) -> f64 {
    let t = ScalarRange::new(min, max).fraction(value);
    let travel = SLIDER_WIDTH - THUMB_DIAMETER;
    t * travel
}

fn accessibility_step(ui: &WidgetEventContext<'_>, element: &Element, min: f64, max: f64) -> f64 {
    let explicit = ui.get_value(element, ui.properties().small_change);
    ScalarRange::new(min, max).positive_change_or_fraction(
        explicit,
        DEFAULT_SMALL_CHANGE_FRACTION,
        0.01,
    )
}

fn set_value(
    ui: &mut Ui,
    slider: ElementId,
    thumb: ElementId,
    value: f64,
    motion: ThumbMotion,
) -> Option<SliderValueDelta> {
    let min = read_local_or(ui, slider, ui.properties().minimum, 0.0);
    let max = read_local_or(ui, slider, ui.properties().maximum, 1.0);
    let value_prop = ui.properties().value;
    let previous = slider_value(ui, slider);
    // Even an equal local write schedules reverse binding propagation.
    // Avoid replacing an out-of-range source with the displayed endpoint.
    let settled = if ScalarRange::new(min, max).clamp(value) == previous {
        previous
    } else {
        ui.set_local(slider, value_prop, value);
        slider_value(ui, slider)
    };
    let placement = thumb_placement(ui, slider, thumb, settled, min, max);
    match motion {
        ThumbMotion::Animate => ui.set_layout_placement(thumb, placement),
        ThumbMotion::Snap => ui.set_layout_placement_without_motion(thumb, placement),
    }
    (previous != settled).then_some(SliderValueDelta {
        previous_value: previous,
        value: settled,
    })
}

fn set_value_from_position(
    ui: &mut Ui,
    slider: ElementId,
    thumb: ElementId,
    pointer: kurbo::Point,
    motion: ThumbMotion,
) -> Option<SliderValueDelta> {
    set_value_from_center_position(ui, slider, thumb, pointer.x, motion)
}

fn set_value_from_center_position(
    ui: &mut Ui,
    slider: ElementId,
    thumb: ElementId,
    center_x: f64,
    motion: ThumbMotion,
) -> Option<SliderValueDelta> {
    let bounds = ui.effective_bounds(slider);
    if bounds.width() <= 0.0 {
        return None;
    }
    let (track, thumb_size) = slider_track_geometry(ui, slider, thumb);
    let track_width = (track.width() - thumb_size.width).max(0.);
    if track_width <= f64::EPSILON {
        return None;
    }
    let usable_origin = track.x0 + thumb_size.width / 2.;
    let t = mirror_slider_fraction(
        ui,
        slider,
        ((center_x - usable_origin) / track_width).clamp(0.0, 1.0),
    );
    let value = slider_range(ui, slider).value_at_fraction(t);
    set_value(ui, slider, thumb, value, motion)
}

pub(super) fn sync_slider_thumb_layout(ui: &mut Ui, slider: ElementId) -> bool {
    let Some(thumb) = ui.slot(slider, SLOT_SLIDER_THUMB) else {
        return false;
    };
    let props = ui.properties();
    let Some(value) = ui.resolved_value(slider, props.value) else {
        return false;
    };
    let min = ui.resolved_value(slider, props.minimum).unwrap_or(0.);
    let max = ui.resolved_value(slider, props.maximum).unwrap_or(1.);
    let placement = thumb_placement(ui, slider, thumb, value, min, max);
    if ui.effective_layout_placement(thumb) == placement {
        return false;
    }
    ui.set_layout_placement_without_motion(thumb, placement);
    true
}

fn thumb_placement(
    ui: &Ui,
    slider: ElementId,
    thumb: ElementId,
    value: f64,
    min: f64,
    max: f64,
) -> LayoutPlacement {
    let fraction = ScalarRange::new(min, max).fraction(value);
    let (track, thumb_size) = slider_track_geometry(ui, slider, thumb);
    // Templates can put the thumb in an inset container, so express its
    // placement relative to its actual parent.
    let parent = ui.parent_id(thumb).unwrap_or(slider);
    let track = track - ui.effective_bounds(parent).origin().to_vec2();
    let travel = (track.width() - thumb_size.width).max(0.);
    LayoutPlacement::absolute_at(
        track.x0 + mirror_slider_fraction(ui, slider, fraction) * travel,
        track.center().y - thumb_size.height * 0.5,
    )
}

// Track and thumb dimensions belong to the selected template. Use defaults
// only before their first arrangement, rather than imposing default geometry
// on custom templates and their input mapping.
fn slider_track_geometry(
    ui: &Ui,
    slider: ElementId,
    thumb: ElementId,
) -> (kurbo::Rect, kurbo::Size) {
    let track = ui
        .slot(slider, SLOT_SLIDER_TRACK)
        .map(|id| ui.effective_bounds(id))
        .filter(|rect| rect.width() > 0. && rect.height() > 0.)
        .unwrap_or_else(|| {
            let owner = ui.effective_bounds(slider);
            kurbo::Rect::new(
                0.,
                (SLIDER_HEIGHT - TRACK_HEIGHT) * 0.5,
                SLIDER_WIDTH,
                (SLIDER_HEIGHT + TRACK_HEIGHT) * 0.5,
            ) + owner.origin().to_vec2()
        });
    let thumb_size = ui.effective_bounds(thumb).size();
    let thumb_size = if thumb_size.width > 0. && thumb_size.height > 0. {
        thumb_size
    } else {
        kurbo::Size::new(THUMB_DIAMETER, THUMB_DIAMETER)
    };
    (track, thumb_size)
}

fn mirror_slider_fraction(ui: &Ui, slider: ElementId, fraction: f64) -> f64 {
    if ui
        .layout_direction(slider)
        .is_some_and(|direction| direction.is_rtl())
    {
        1.0 - fraction
    } else {
        fraction
    }
}

/// Programmatically set a slider's value (and move its thumb).
///
/// Returns `true` when the effective slider value changed. This does not
/// start a user edit. Use a binding when other retained properties should
/// follow programmatic value writes.
///
/// # Panics
///
/// Panics if `slider` is stale or doesn't have a thumb child.
pub fn set_slider_value(ui: &mut Ui, slider: ElementId, value: f64) -> bool {
    let thumb = ui
        .slot(slider, SLOT_SLIDER_THUMB)
        .expect("slider must have SLOT_SLIDER_THUMB");
    set_value(ui, slider, thumb, value, ThumbMotion::Snap).is_some()
}
