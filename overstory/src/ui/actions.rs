// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use alloc::{boxed::Box, rc::Rc};
use core::{cell::RefCell, fmt};

use super::{Ui, UiId};

type Handler<A> = dyn FnMut(&mut Ui, A, &ActionSender<A>);

/// A typed route to one application handler created by [`Ui::action_handler`].
///
/// Use [`Self::callback`] to connect a control or [`Self::send`] to submit
/// an action directly. All clones dispatch to the same handler. The last
/// sender or pending action owns its lifetime.
pub struct ActionSender<A> {
    owner: UiId,
    handler: Rc<RefCell<Handler<A>>>,
}

impl<A> Clone for ActionSender<A> {
    fn clone(&self) -> Self {
        Self {
            owner: self.owner,
            handler: self.handler.clone(),
        }
    }
}

impl<A> fmt::Debug for ActionSender<A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ActionSender")
            .field("owner", &self.owner)
            .finish_non_exhaustive()
    }
}

impl Ui {
    /// Creates a UI-thread action handler. Move the application model into
    /// the closure to give it exclusive access during each update.
    ///
    /// The handler receives the UI, the owned action, and a borrowed
    /// sender for the same handler. Use that sender to wire controls
    /// created during an update. Storing a clone in the model itself
    /// would create an ownership cycle.
    ///
    /// Actions run in submission order after the current input and its
    /// control callbacks settle. Nested sends queue behind earlier actions.
    /// Outside dispatch the queue drains immediately. Removing a control
    /// does not revoke actions it already sent.
    ///
    /// ```
    /// use overstory::{Button, Ui};
    /// enum Counter { Add(u32), Reset }
    /// let mut ui = Ui::new();
    /// let mut total = 0;
    /// let display = ui.local_state(total);
    /// let actions = ui.action_handler(move |ui, action, _| {
    ///     match action {
    ///         Counter::Add(n) => total += n,
    ///         Counter::Reset => total = 0,
    ///     }
    ///     display.set(ui, total);
    /// });
    /// ui.append(ui.root(), Button::new("Add").on_activate(
    ///     actions.callback(|_| Counter::Add(1)),
    /// ));
    /// actions.send(&mut ui, Counter::Reset);
    /// ```
    pub fn action_handler<A: 'static>(
        &self,
        handler: impl FnMut(&mut Self, A, &ActionSender<A>) + 'static,
    ) -> ActionSender<A> {
        ActionSender {
            owner: self.id,
            handler: Rc::new(RefCell::new(handler)),
        }
    }

    pub(crate) fn with_action_boundary<R>(&mut self, dispatch: impl FnOnce(&mut Self) -> R) -> R {
        self.semantic_callbacks.begin_input();
        let result = dispatch(self);
        self.semantic_callbacks.end_input();
        self.drain_semantic_callbacks();
        result
    }
}

impl<A: 'static> ActionSender<A> {
    /// Turns a control event into an action for this handler.
    ///
    /// The callback owns a clone of the sender. The mapping runs when the
    /// control delivers the event. The handler runs at the same boundary as
    /// [`Self::send`], after input and control callbacks settle.
    ///
    /// ```
    /// use overstory::{Button, Slider, Ui, controls::edit::ValueEdit};
    /// enum Action { Gain(ValueEdit<f64>), Reset }
    /// let mut ui = Ui::new();
    /// let gain = ui.local_state(0.);
    /// let actions = ui.action_handler(move |ui, action, _| {
    ///     let value = match action {
    ///         Action::Gain(edit) => edit.value,
    ///         Action::Reset => 0.,
    ///     };
    ///     gain.set(ui, value);
    /// });
    /// let slider = Slider::new().on_edit(actions.callback(Action::Gain));
    /// let reset = Button::new("Reset").on_activate(actions.callback(|_| Action::Reset));
    /// ```
    pub fn callback<E>(
        &self,
        mut map: impl FnMut(E) -> A + 'static,
    ) -> impl FnMut(&mut Ui, E) + 'static {
        let sender = self.clone();
        move |ui, event| sender.send(ui, map(event))
    }

    /// Submits an action for the next application update in this dispatch.
    ///
    /// # Panics
    ///
    /// Panics if `ui` differs from the UI that created this sender or if
    /// callbacks form a cycle that exceeds the UI's dispatch budget.
    pub fn send(&self, ui: &mut Ui, action: A) {
        assert_eq!(self.owner, ui.id, "action sender belongs to a different Ui");
        let sender = self.clone();
        ui.semantic_callbacks.enqueue_action(Box::new(move |ui| {
            sender.handler.borrow_mut()(ui, action, &sender);
        }));
        ui.drain_semantic_callbacks();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Button, Rect};

    #[test]
    fn nested_actions_are_fifo_and_see_the_model_after_the_current_update() {
        let mut ui = Ui::new();
        let value = ui.local_state(0);
        let mut total = 0;
        let sender = ui.action_handler(move |ui, digit: u32, _| {
            total = total * 10 + digit;
            value.set(ui, total);
            if digit == 1 {
                ui.synthesize_click(ui.root(), Rect::ZERO.center());
                assert_eq!(value.get(ui), Some(1));
            }
        });
        let nested = sender.clone();
        let root = ui.root();
        ui.events(root).click(move |ui, _| nested.send(ui, 3));
        ui.with_action_boundary(|ui| {
            sender.send(ui, 1);
            sender.send(ui, 2);
            assert_eq!(value.get(ui), Some(0));
        });
        assert_eq!(value.get(&ui), Some(123));
    }

    #[test]
    fn a_control_created_by_an_action_keeps_the_handler_alive_until_removal() {
        let mut ui = Ui::new();
        let clicks = ui.local_state(0);
        let actions = ui.action_handler(move |ui, create: bool, actions| {
            if create {
                ui.append(
                    ui.root(),
                    Button::new("New").on_activate(actions.callback(|_| false)),
                );
            } else {
                clicks.set(ui, 1);
            }
        });
        let weak = Rc::downgrade(&actions.handler);
        actions.send(&mut ui, true);
        drop(actions);
        let button = ui.child_ids(ui.root()).unwrap()[0];
        ui.synthesize_click(button, Rect::ZERO.center());
        assert_eq!(clicks.get(&ui), Some(1));
        ui.remove(button);
        assert!(weak.upgrade().is_none());
    }

    #[test]
    fn control_callbacks_share_one_handler_and_preserve_dispatch_order() {
        let mut ui = Ui::new();
        let model = ui.local_state(0);
        let actions = ui.action_handler(move |ui, digit: u32, _| {
            let value = model.get(ui).unwrap() * 10 + digit;
            model.set(ui, value);
        });
        let first = ui.append(
            ui.root(),
            Button::new("A").on_activate(actions.callback(|_| 1)),
        );
        let second = ui.append(
            ui.root(),
            Button::new("B").on_activate(actions.callback(|_| 2)),
        );
        drop(actions);
        ui.with_action_boundary(|ui| {
            ui.synthesize_click(first, Rect::ZERO.center());
            ui.synthesize_click(second, Rect::ZERO.center());
            assert_eq!(model.get(ui), Some(0));
        });
        assert_eq!(model.get(&ui), Some(12));
    }

    #[test]
    fn removing_the_sender_leaves_queued_actions_intact() {
        let mut ui = Ui::new();
        let value = ui.local_state(0);
        let sender = ui.action_handler(move |ui, count, _| {
            value.set(ui, count);
        });
        let id = ui.append(
            ui.root(),
            Button::new("Once").on_activate(move |ui, event| {
                sender.send(ui, 1);
                ui.remove(event.element);
                assert_eq!(value.get(ui), Some(0));
            }),
        );
        ui.synthesize_click(id, Rect::ZERO.center());
        assert!(ui.get(id).is_none());
        assert_eq!(value.get(&ui), Some(1));
    }

    #[test]
    fn handlers_observe_capture_after_the_entire_pointer_input() {
        use crate::test_support::{pointer_down, pointer_up};
        use crate::{PointerEventKind, Size};
        let mut ui = Ui::new();
        let button = ui.append(ui.root(), Button::new("Capture"));
        ui.compute_layout(Size::new(300., 120.));
        let center = ui.effective_bounds(button).center();
        let captured = ui.local_state(false);
        let actions = ui.action_handler(move |ui, (), _| {
            captured.set(ui, ui.pointer_capture().is_some());
        });
        for kind in [PointerEventKind::Down, PointerEventKind::Up] {
            let sender = actions.clone();
            ui.events(button)
                .pointer(kind, move |ui, _| sender.send(ui, ()));
        }
        ui.dispatch_pointer_event(&pointer_down(center, 1));
        assert_eq!(captured.get(&ui), Some(true));
        ui.dispatch_pointer_event(&pointer_up(center, 2));
        assert_eq!(captured.get(&ui), Some(false));
    }

    #[test]
    #[should_panic(expected = "action sender belongs to a different Ui")]
    fn reject_foreign_ui() {
        Ui::new()
            .action_handler(|_, (), _| {})
            .send(&mut Ui::new(), ());
    }
}
