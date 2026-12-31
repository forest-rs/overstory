// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Optional Wayland text-input-v3 connection for the window's seat.

use ui_events::text::TextInputEvent;
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop, protocol::wl_seat::WlSeat};
use wayland_protocols::wp::text_input::zv3::client::{
    zwp_text_input_manager_v3::ZwpTextInputManagerV3,
    zwp_text_input_v3::{ChangeCause, ContentHint, ContentPurpose, Event, ZwpTextInputV3},
};

use super::window::App;
use crate::text_input::{Request, Session};

delegate_noop!(App: ignore ZwpTextInputManagerV3);

pub(super) struct Ime {
    proxy: ZwpTextInputV3,
    session: Session,
}

impl Ime {
    pub(super) fn new(
        manager: &ZwpTextInputManagerV3,
        seat: &WlSeat,
        qh: &QueueHandle<App>,
    ) -> Self {
        Self {
            proxy: manager.get_text_input(seat, qh, ()),
            session: Session::default(),
        }
    }
}

impl App {
    pub(super) fn sync_ime(&mut self, from_ime: bool) {
        let (Some(ime), Some(host)) = (&mut self.ime, &self.host) else {
            return;
        };
        let proxy = &ime.proxy;
        ime.session
            .sync(host.ui(), from_ime, |request| match request {
                Request::Enable => {
                    proxy.enable();
                    proxy.set_content_type(ContentHint::None, ContentPurpose::Normal);
                }
                Request::Disable => proxy.disable(),
                Request::Surrounding(text, cursor, anchor) => {
                    proxy.set_surrounding_text(text.into(), cursor, anchor);
                }
                Request::ExternalChange => proxy.set_text_change_cause(ChangeCause::Other),
                Request::Cursor(x, y, w, h) => proxy.set_cursor_rectangle(x, y, w, h),
                Request::Commit => proxy.commit(),
            });
    }
}

impl Dispatch<ZwpTextInputV3, ()> for App {
    fn event(
        state: &mut Self,
        proxy: &ZwpTextInputV3,
        event: Event,
        _data: &(),
        _conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let Some(ime) = &mut state.ime else { return };
        if proxy != &ime.proxy {
            return;
        }
        let session = &mut ime.session;
        let events = match event {
            Event::Enter { surface } if state.wl_surface.as_ref() == Some(&surface) => {
                session.entered = true;
                state.sync_ime(false);
                return;
            }
            Event::Leave { surface } if state.wl_surface.as_ref() == Some(&surface) => {
                let Some(host) = state.host.as_ref() else {
                    session.entered = false;
                    return;
                };
                if !session.leave(host.ui()) {
                    return;
                }
                vec![TextInputEvent::CompositionEnd]
            }
            _ if !session.entered => return,
            Event::PreeditString {
                text,
                cursor_begin,
                cursor_end,
            } => {
                // Reject invalid UTF-8 cursor offsets without replacing the last valid update.
                let _ = session
                    .pending
                    .set_preedit(text.as_deref(), cursor_begin, cursor_end);
                return;
            }
            Event::CommitString { text } => {
                session.pending.set_commit_string(text.as_deref());
                return;
            }
            Event::DeleteSurroundingText {
                before_length,
                after_length,
            } => {
                session
                    .pending
                    .set_delete_surrounding_text(before_length, after_length);
                return;
            }
            Event::Done { serial } => {
                let Some(host) = state.host.as_ref() else {
                    return;
                };
                session.done(host.ui(), serial)
            }
            _ => return,
        };
        let now = state.now().ticks();
        if !events.is_empty()
            && let Some(host) = state.host.as_mut()
        {
            let result = host.dispatch_text_input_at(&events, now);
            if result.needs_redraw {
                host.request_frame(result.frame_demand);
                state.ensure_frame_callback(qh);
            }
        }
        state.sync_ime(true);
    }
}
