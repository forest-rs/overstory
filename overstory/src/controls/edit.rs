// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! User edits to a control value. Applications own undo and automation policy.

use alloc::boxed::Box;

use super::range::ScalarRange;
use super::support::{CallbackSlot, EventHandler};
use crate::{DragEvent, ElementId, LocalState, Ui, WidgetEventContext};

/// Where a user edit is in its lifetime.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditPhase {
    /// First effective user change. The event carries the starting value.
    Began,
    /// An intermediate value, suitable for live feedback.
    Preview,
    /// The interaction finished normally, possibly back at the original value.
    Committed,
    /// The interaction was interrupted. The control restored the starting
    /// value subject to its current constraints.
    Cancelled,
    /// Another writer replaced the preview. The replacement wins and is
    /// not a user commit.
    Superseded,
}

/// One notification in an ordered edit. Every begin has one terminal event.
///
/// The payload is a snapshot. Callbacks run after the widget settles and
/// may outlive the source element, including when a callback removes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ValueEdit<T> {
    /// Originating control. Check liveness before accessing it.
    pub element: ElementId,
    /// Effective control value immediately before the first change, stable throughout the edit.
    pub initial_value: T,
    /// Value for this phase, including the actual result of a cancellation.
    pub value: T,
    /// Progress or outcome of the interaction.
    pub phase: EditPhase,
}

/// User editing for a widget with the built-in `minimum`, `maximum` and
/// `value` properties. The widget chooses the mapping from input to values.
/// Overstory owns the captured edit, including release and cancellation.
///
/// Store one editor in the widget. Call [`Self::preview`] on drag and
/// [`Self::commit`] for individual changes such as key presses or accessibility
/// actions. Programmatic writes go directly to the value property.
///
/// ```
/// use overstory::{DragEvent, Widget, WidgetEventContext, controls::edit::NumericEditor};
///
/// #[derive(Debug)]
/// struct Fader(NumericEditor);
///
/// impl Widget for Fader {
///     fn handle_drag(&mut self, ctx: &mut WidgetEventContext<'_>, event: DragEvent<'_>) {
///         let value = ctx.resolved_value(ctx.id(), ctx.properties().value).unwrap();
///         self.0.preview(ctx, event, value - event.delta.y / 200.);
///     }
/// }
/// ```
#[derive(Default)]
pub struct NumericEditor {
    handler: Option<CallbackSlot<ValueEdit<f64>>>,
    state: Option<LocalState<f64>>,
    on_restore: Option<fn(&mut Ui, ElementId)>,
}

impl core::fmt::Debug for NumericEditor {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("NumericEditor")
            .field("has_handler", &self.handler.is_some())
            .finish_non_exhaustive()
    }
}

impl NumericEditor {
    /// Observes edits after widget dispatch. Use [`Self::default`] for a
    /// control that only needs the property updates.
    pub fn new(handler: impl FnMut(&mut Ui, ValueEdit<f64>) + 'static) -> Self {
        Self::from_parts(Some(Box::new(handler)), None, None)
    }

    pub(super) fn from_parts(
        handler: Option<EventHandler<ValueEdit<f64>>>,
        state: Option<LocalState<f64>>,
        on_restore: Option<fn(&mut Ui, ElementId)>,
    ) -> Self {
        Self {
            handler: handler.map(|h| CallbackSlot::new(Some(h))),
            state,
            on_restore,
        }
    }

    /// Starting value of this widget's active drag, or `None` before its
    /// first change. Use this to anchor a relative drag or thumb offset.
    #[must_use]
    pub fn drag_start(&self, ctx: &WidgetEventContext<'_>) -> Option<f64> {
        ctx.numeric_drag
            .as_ref()
            .filter(|drag| drag.owner == ctx.id())
            .map(|drag| drag.initial)
    }

    /// Offers a drag value in the control's own units. Clamps to the range
    /// and returns whether the effective value changed. Ignores non-finite
    /// proposals and events for another control.
    ///
    /// The first change starts an edit. Primary release commits automatically.
    /// Escape, capture loss and an intercepted release roll back.
    /// An external effective change wins
    /// on the next move or finish. Accepted drag events are marked handled,
    /// including movement against an endpoint.
    pub fn preview(
        &self,
        ctx: &mut WidgetEventContext<'_>,
        event: DragEvent<'_>,
        next: f64,
    ) -> bool {
        let id = ctx.id();
        if !event.is_semantic_target() || event.current() != id || !ctx.owns_primary_press(id) {
            return false;
        }
        let Some((current, range)) = values(ctx, id) else {
            return false;
        };
        event.mark_handled();
        if let Some(drag) = &ctx.numeric_drag {
            if drag.owner != id {
                return false;
            }
            if current != drag.preview {
                ctx.close_numeric_drag(id);
                return false;
            }
        }
        if !next.is_finite() || range.clamp(next) == current {
            return false;
        }
        let Some(value) = write_value(ctx, id, current, next) else {
            return false;
        };
        let initial = if let Some(drag) = &mut ctx.numeric_drag {
            drag.preview = value;
            drag.initial
        } else {
            // A preceding discrete edit may still be waiting to write back.
            // Save a raw source only if it explains the displayed value.
            let bound = self.state.map(|state| {
                let raw = state
                    .get(ctx)
                    .filter(|&v| range.clamp(v) == current)
                    .unwrap_or(current);
                (state, raw)
            });
            ctx.numeric_drag = Some(NumericDrag {
                owner: id,
                initial: current,
                preview: value,
                bound,
                handler: self.handler.clone(),
                on_restore: self.on_restore,
            });
            notify(&self.handler, ctx, id, current, current, EditPhase::Began);
            current
        };
        notify(&self.handler, ctx, id, initial, value, EditPhase::Preview);
        true
    }

    /// Applies a discrete user change, for example a key step or a reset.
    /// A changed value closes this widget's active drag first, then emits
    /// `Began` and `Committed`. Returns false for disabled controls, non-finite
    /// input and changes with no effect.
    pub fn commit(&self, ctx: &mut WidgetEventContext<'_>, next: f64) -> bool {
        let id = ctx.id();
        let Some((current, range)) = values(ctx, id) else {
            return false;
        };
        if !next.is_finite() || range.clamp(next) == current {
            return false;
        }
        ctx.close_numeric_drag(id);
        let Some(value) = write_value(ctx, id, current, next) else {
            return false;
        };
        notify(&self.handler, ctx, id, current, current, EditPhase::Began);
        notify(&self.handler, ctx, id, current, value, EditPhase::Committed);
        true
    }
}

fn values(ui: &Ui, id: ElementId) -> Option<(f64, ScalarRange)> {
    if !ui.is_enabled(id) {
        return None;
    }
    let props = ui.properties();
    Some((
        ui.resolved_value(id, props.value)?,
        ScalarRange::new(
            ui.resolved_value(id, props.minimum)?,
            ui.resolved_value(id, props.maximum)?,
        ),
    ))
}

fn write_value(ui: &mut Ui, id: ElementId, current: f64, next: f64) -> Option<f64> {
    let prop = ui.properties().value;
    ui.set_local(id, prop, next);
    ui.resolved_value(id, prop).filter(|&v| v != current)
}

fn notify(
    handler: &Option<CallbackSlot<ValueEdit<f64>>>,
    ui: &mut Ui,
    element: ElementId,
    initial_value: f64,
    value: f64,
    phase: EditPhase,
) {
    if let Some(handler) = handler {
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

// This belongs to the primary capture, not to every control. Keep a snapshot
// of the handler so teardown never needs to recover a widget by downcast.
pub(crate) struct NumericDrag {
    pub(crate) owner: ElementId,
    initial: f64,
    preview: f64,
    bound: Option<(LocalState<f64>, f64)>,
    handler: Option<CallbackSlot<ValueEdit<f64>>>,
    on_restore: Option<fn(&mut Ui, ElementId)>,
}

impl NumericDrag {
    pub(crate) fn release(self, ui: &mut Ui) {
        self.finish(ui, false);
    }

    pub(crate) fn cancel(self, ui: &mut Ui) {
        self.finish(ui, true);
    }

    fn finish(self, ui: &mut Ui, cancel: bool) {
        let id = self.owner;
        let prop = ui.properties().value;
        let mut value = ui.resolved_value(id, prop).unwrap_or(self.preview);
        let phase = if value != self.preview {
            EditPhase::Superseded
        } else if cancel {
            ui.set_local(id, prop, self.initial);
            if let Some(restore) = self.on_restore {
                restore(ui, id);
            }
            value = ui.resolved_value(id, prop).unwrap_or(self.initial);
            EditPhase::Cancelled
        } else {
            EditPhase::Committed
        };
        if let Some((state, raw)) = self.bound
            && (phase == EditPhase::Cancelled
                || (phase == EditPhase::Committed && value == self.initial && raw != value))
        {
            ui.restore_bound_value(id, state, raw, value);
        }
        notify(&self.handler, ui, id, self.initial, value, phase);
    }
}
