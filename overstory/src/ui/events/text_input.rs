// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use crate::controls::text_input::TextInputWidget;
use ui_events::edit::EditCommandEvent;
use ui_events::text::{TextInputAction, TextInputEvent};

use crate::event_runtime::{RoutedEventKind, TextInputDispatchResult};

use super::super::Ui;

impl Ui {
    /// Apply a platform-resolved edit command to the focused editable text field.
    ///
    /// This is independent of physical key dispatch. Unrecognized commands
    /// and navigation owned by an active IME are left to the native responder.
    #[must_use]
    pub fn dispatch_edit_command(&mut self, command: EditCommandEvent) -> TextInputDispatchResult {
        use EditCommandEvent as Command;

        let Some((input, widget)) = self.focused_editable_text_input() else {
            return TextInputDispatchResult::default();
        };
        let composing = widget.is_composing();
        let edit = match command {
            Command::CancelOperation if composing => Some(TextInputEvent::CompositionEnd),
            _ if composing => None,
            Command::DeleteBackward | Command::DeleteBackwardByDecomposingPreviousCharacter => {
                Some(TextInputEvent::DeleteBackward)
            }
            Command::DeleteForward => Some(TextInputEvent::DeleteForward),
            Command::InsertNewline
            | Command::InsertLineBreak
            | Command::InsertParagraphSeparator => {
                Some(TextInputEvent::action(TextInputAction::Newline))
            }
            _ => None,
        };
        if let Some(edit) = edit {
            return self.dispatch_text_input_event(&edit);
        }
        let mut handled = false;
        if !composing {
            self.with_widget_mut(input, |widget, ui| {
                if let Some(widget) = widget.downcast_mut::<TextInputWidget>() {
                    handled = widget.apply_edit_command(ui, input, command);
                }
            });
        }
        TextInputDispatchResult {
            handled,
            focus_changed: self.focused() != Some(input),
            focused: self.focused(),
            ..Default::default()
        }
    }

    /// Routes `event` as focused text editing input.
    ///
    /// Text input events represent editing intent such as committed IME text,
    /// composition updates, deletion, selection changes, and semantic editor
    /// actions. Keyboard shortcuts and physical key transitions should continue
    /// to use [`Self::dispatch_key`].
    #[must_use]
    pub fn dispatch_text_input_event(&mut self, event: &TextInputEvent) -> TextInputDispatchResult {
        let previous_focus = self.focus.focused();
        let Some(focused) = self.focus.focused() else {
            return TextInputDispatchResult::default();
        };
        let routed = self.dispatch_routed(RoutedEventKind::TextInput, focused, |ui, route| {
            if !route.is_handled() && !route.is_propagation_stopped() {
                ui.dispatch_widget_text_input(route, event);
            }
        });

        TextInputDispatchResult {
            handled: routed.handled,
            propagation_stopped: routed.propagation_stopped,
            focus_changed: previous_focus != self.focus.focused(),
            focused: self.focus.focused(),
        }
    }
}
