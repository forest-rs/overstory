// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use ui_events::text::TextInputEvent;

use crate::event_runtime::{RoutedEventKind, TextInputDispatchResult};

use super::super::Ui;

impl Ui {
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
