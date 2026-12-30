// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `Slider`: continuous value control with a draggable thumb.
//!
//! Roadmap:
//! - Keep range math, keyboard increments, drag capture, and value clamping in
//!   the control; keep track, thumb, tick, and label visuals in templates.
//! - Use `understory_axis` for tick generation and label placement so sliders,
//!   rulers, and graph axes share the same scale vocabulary.
//! - Add orientation, reversed direction, snapping, value formatting, and tick
//!   styling without hard-coding a single visual layout.
//! - Make pointer, touch, and wheel behavior line up with native slider
//!   expectations.
//! - Keep keyboard and accessibility adjustments on the same value path as
//!   pointer input, with range semantics exposed to accessibility clients.

mod behavior;
mod ids;
mod template;

use alloc::boxed::Box;

use crate::binding::LocalState;
use crate::controls::edit::ValueEdit;
use crate::controls::support::{EventHandler, control_size};
use crate::element::ElementId;
use crate::layouts::Layout;
use crate::ui::Ui;
use crate::widget::BuiltInPropertyKey;
use crate::widget::{AppendSpec, ControlTemplateSpec, ElementConfig, ElementSpec};

use behavior::{SliderWidget, sync_slider_thumb_layout};
use ids::{SLIDER_HEIGHT, SLIDER_WIDTH};

pub use behavior::set_slider_value;
pub use ids::{
    CLASS_SLIDER_MAJOR_TICK, CLASS_SLIDER_MINOR_TICK, PART_SLIDER_AXIS, PART_SLIDER_THUMB,
    PART_SLIDER_TICK, PART_SLIDER_TICK_LABEL, PART_SLIDER_TRACK, SLOT_SLIDER_AXIS,
    SLOT_SLIDER_THUMB, SLOT_SLIDER_TICK, SLOT_SLIDER_TICK_LABEL, SLOT_SLIDER_TRACK, TYPE_SLIDER,
};
pub(crate) use template::default_slider_template;

/// Builder + spec for a `Slider`.
pub struct Slider {
    value_state: Option<LocalState<f64>>,
    on_edit: Option<EventHandler<ValueEdit<f64>>>,
    element: ElementConfig,
}

impl core::fmt::Debug for Slider {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Slider")
            .field("has_edit_handler", &self.on_edit.is_some())
            .finish_non_exhaustive()
    }
}

impl Slider {
    /// Starts a new `Slider` builder.
    #[must_use]
    pub fn new() -> Self {
        let mut element = crate::controls::range::range_config();
        element.set_layout(
            Layout::new()
                .relative()
                .logical_size(SLIDER_WIDTH, SLIDER_HEIGHT),
        );
        element.set_focusable(true);
        Self {
            value_state: None,
            on_edit: None,
            element,
        }
    }

    /// Stretches the slider to fill its container width, keeping its intrinsic
    /// height.
    #[must_use]
    pub fn fill_width(mut self) -> Self {
        self.element
            .set_layout(Layout::new().relative().size(control_size(
                true,
                SLIDER_WIDTH,
                SLIDER_HEIGHT,
            )));
        self
    }

    /// Binds this slider to local state created by the same [`Ui`].
    ///
    /// The state supplies the initial value, overriding any explicit value.
    /// Subsequent edits flow in both directions when bindings are flushed.
    /// The slider clamps incoming values to its range without writing the
    /// clamped value back to the state. Cancelling a drag or releasing at the
    /// starting value restores the original source value, even when clamped.
    #[must_use]
    pub fn bind_value_two_way(mut self, state: LocalState<f64>) -> Self {
        self.value_state = Some(state);
        self
    }

    /// Sets the arrow-key increment. Non-positive or non-finite values are
    /// ignored and the control derives a range-relative default instead.
    #[must_use]
    pub fn small_change(mut self, value: f64) -> Self {
        self.element
            .set_built_in_local(BuiltInPropertyKey::SmallChange, value);
        self
    }

    /// Sets the `PageUp` / `PageDown` and Shift+arrow increment. Non-positive or
    /// non-finite values are ignored and the control derives a range-relative
    /// default instead.
    #[must_use]
    pub fn large_change(mut self, value: f64) -> Self {
        self.element
            .set_built_in_local(BuiltInPropertyKey::LargeChange, value);
        self
    }

    /// Observes complete user edits, including interruption and no-net-change release.
    ///
    /// The first changed drag value begins an edit. Each changed value sends a
    /// preview. Release commits once, even if the thumb returned to its start.
    /// Escape, cancellation and loss of capture roll back. A different effective
    /// value written externally supersedes the drag on the next move or finish.
    /// Each click, key step or accessibility action that changes the value
    /// begins and commits its own edit. If a drag is active, it finishes first.
    /// [Programmatic changes](set_slider_value) never start an edit. A bound
    /// source takes effect when [bindings are flushed](Ui::flush_bindings).
    /// Flush pending previews before applying an external update, then flush
    /// that update before dispatching more input.
    ///
    /// Each [phase](crate::controls::edit::EditPhase) carries a snapshot.
    /// Callbacks run after widget dispatch, so use the snapshot for undo and
    /// live feedback. A removed slider can still deliver its final event.
    /// Check that the element still exists before accessing it.
    ///
    /// ```
    /// use overstory::{Slider, controls::edit::EditPhase};
    /// let mut undo = Vec::new();
    /// let gain = Slider::new().on_edit(move |_, edit| {
    ///     if edit.phase == EditPhase::Committed && edit.initial_value != edit.value {
    ///         undo.push(edit.initial_value);
    ///     }
    /// });
    /// ```
    #[must_use]
    pub fn on_edit(mut self, handler: impl FnMut(&mut Ui, ValueEdit<f64>) + 'static) -> Self {
        self.on_edit = Some(Box::new(handler));
        self
    }
}

impl Default for Slider {
    fn default() -> Self {
        Self::new()
    }
}

impl AppendSpec for Slider {
    fn append_to(mut self, ui: &mut Ui, parent: ElementId) -> ElementId {
        if let Some(state) = self.value_state {
            let value = state.get(ui).expect("slider state must belong to this Ui");
            self.element
                .set_built_in_local(BuiltInPropertyKey::Value, value);
        }
        let id = ui.append_widget_deferred_template(
            parent,
            Box::new(SliderWidget::new(self.on_edit, self.value_state)),
        );
        self.element.apply_to(ui, id);
        if let Some(state) = self.value_state {
            ui.bind_two_way(
                state.endpoint(),
                Ui::element_endpoint(id, ui.properties().value),
            )
            .expect("a newly inserted slider has an unbound value");
        }
        ui.expand_resolved_template(id);
        sync_slider_thumb_layout(ui, id);
        id
    }
}

impl ControlTemplateSpec for Slider {}

impl ElementSpec for Slider {
    fn element_config_mut(&mut self) -> &mut ElementConfig {
        &mut self.element
    }
}

#[cfg(test)]
mod tests;
