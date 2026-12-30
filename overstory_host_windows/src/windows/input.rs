// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Win32 supplies physical keys and committed characters separately. The UI
//! Events reducer owns IMM32 translation and the native input context.

use dpi::{LogicalPosition, LogicalSize};
use overstory::{ElementId, Rect, TimerInstant, Ui};
use overstory_host::{HostDispatchResult, UiHost};
use ui_events_windows::{ImeAssociationError, InputEvent, WindowMessageReducer};

pub(super) fn create_host(mut ui: Ui) -> UiHost {
    // TranslateMessage supplies WM_CHAR, including dead-key combinations.
    ui.set_key_text_fallback(false);
    // DXGI can supply a measured refresh grid. Keep redraw pacing for
    // opportunities without fresh statistics, including non-DX12 surfaces.
    let mut config = frameclock::SchedulerConfig::estimated(frameclock::time::Timebase::NANOS);
    config.pace_redraws = true;
    config.nominal_latency = super::state::FALLBACK_REFRESH_INTERVAL;
    UiHost::with_scheduler_config(ui, config)
}

pub(super) fn dispatch(
    host: &mut UiHost,
    event: InputEvent,
    now: TimerInstant,
) -> HostDispatchResult {
    match event {
        InputEvent::Pointer(pointer) => host.dispatch_pointer_event_at(&pointer, now),
        InputEvent::Keyboard(key) => host.dispatch_key_at(&key, now),
        InputEvent::Text(edits) => host.dispatch_text_input_at(&edits, now),
    }
}

#[derive(Default)]
pub(super) struct Ime {
    pub(super) window_focused: bool,
    editor: Option<ElementId>,
    cursor: Option<Rect>,
}

impl Ime {
    /// Keep native focus distinct from the UI focus retained across window
    /// deactivation. Only cancel preedit in the editor that started it.
    pub(super) fn sync(
        &mut self,
        ui: &Ui,
        reducer: &mut WindowMessageReducer,
    ) -> Result<Option<InputEvent>, ImeAssociationError> {
        let status = ui.text_input_status();
        let next = ui
            .focused()
            .filter(|_| self.window_focused && status.active);
        let mut cancellation = None;

        // Reset the reducer between editors even when they share a caret
        // position. A pending UTF-16 surrogate also belongs to the old field.
        if reducer.is_ime_allowed() && (next.is_none() || self.editor != next) {
            let end = reducer.set_ime_allowed(false)?;
            if self.editor.is_some() && self.editor == ui.focused() {
                cancellation = end;
            }
            self.editor = None;
            self.cursor = None;
        }
        if let Some(editor) = next {
            if self.cursor != status.cursor_area {
                if let Some(rect) = status.cursor_area {
                    reducer.set_ime_cursor_area(
                        LogicalPosition::new(rect.x0, rect.y0),
                        LogicalSize::new(rect.width(), rect.height()),
                    );
                }
                self.cursor = status.cursor_area;
            }
            if !reducer.is_ime_allowed() {
                reducer.set_ime_allowed(true)?;
            }
            self.editor = Some(editor);
        }
        Ok(cancellation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use overstory::{Size, TextInput};
    use ui_events::keyboard::{Code, Key, KeyboardEvent};
    use ui_events::text::TextInputEvent;
    use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;

    #[test]
    fn characters_and_imm32_batches_are_applied_once() {
        let mut ui = Ui::new();
        let input = ui.append(ui.root(), TextInput::new());
        ui.set_focus(Some(input));
        let mut host = create_host(ui);
        let key = KeyboardEvent::key_down(Key::Character("a".into()), Code::KeyA);
        dispatch(&mut host, InputEvent::Keyboard(key), 1);
        let text = |event| InputEvent::Text(vec![event]);
        let result = dispatch(&mut host, text(TextInputEvent::insert("a")), 2);
        assert!(result.handled && result.needs_redraw);
        assert_eq!(host.text_input_document_snapshot().unwrap().text, "a");

        let update = text(TextInputEvent::composition("ni"));
        assert!(dispatch(&mut host, update, 3).handled);
        assert_eq!(
            host.text_input_document_snapshot().unwrap().composing_range,
            Some(1..3)
        );
        let commit = InputEvent::Text(vec![
            TextInputEvent::CompositionEnd,
            TextInputEvent::insert("你"),
        ]);
        let result = dispatch(&mut host, commit, 4);
        assert!(result.handled && result.needs_redraw);
        let doc = host.text_input_document_snapshot().unwrap();
        assert_eq!(doc.text, "a你");
        assert_eq!(doc.composing_range, None);
        assert_eq!(doc.selection, 4..4);
    }

    #[test]
    #[expect(
        unsafe_code,
        reason = "Own a hidden Win32 window for the reducer's lifetime"
    )]
    fn native_context_tracks_window_focus_editor_identity_and_scrolled_caret() {
        use super::super::{WindowOptions, window::create_window};

        let mut ui = Ui::new();
        let first = ui.append(
            ui.root(),
            TextInput::new().width(80.).text("one two three four"),
        );
        let second = ui.append(ui.root(), TextInput::new());
        ui.set_focus(Some(first));
        let size = Size::new(360., 120.);
        ui.compute_layout(size);
        let mut ime = Ime::default();

        // SAFETY: the hidden window and its reducer live on this test thread.
        let hwnd = unsafe { create_window(WindowOptions::default()) }.unwrap();
        {
            // SAFETY: the reducer drops before the window is destroyed.
            let mut reducer = unsafe { WindowMessageReducer::new(hwnd.0, 1.5) };
            ime.sync(&ui, &mut reducer).unwrap();
            assert!(!reducer.is_ime_allowed());
            ime.window_focused = true;
            ime.sync(&ui, &mut reducer).unwrap();
            assert!(reducer.is_ime_allowed());
            assert_eq!(ime.editor, Some(first));
            let end = ime.cursor.unwrap();
            assert!(end.x1 <= ui.effective_bounds(first).x1);
            let start = ui_events::text::TextTargetRange::utf8_bytes(0, 0);
            assert!(
                ui.dispatch_text_input_event(&TextInputEvent::set_selection(start))
                    .handled
            );
            ui.compute_layout(size);
            ime.sync(&ui, &mut reducer).unwrap();
            assert!(ime.cursor.unwrap().x0 < end.x0);
            ui.set_focus(Some(second));
            ime.sync(&ui, &mut reducer).unwrap();
            assert_eq!(ime.editor, Some(second));
            ime.window_focused = false;
            ime.sync(&ui, &mut reducer).unwrap();
            assert_eq!(ui.focused(), Some(second));
            assert!(!reducer.is_ime_allowed());
            assert!(ime.cursor.is_none());
        }
        // SAFETY: this thread still owns the window, with no reducer attached.
        unsafe { DestroyWindow(hwnd) }.unwrap();
    }
}
