// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! AccessKit bridge for the native Win32 host window.

#![expect(unsafe_code, reason = "Win32 FFI")]

use core::ptr;
use std::sync::mpsc::Sender;

use accesskit::{ActionHandler, ActionRequest, ActivationHandler, TreeUpdate};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub(crate) const ACCESSKIT_ACTION_MESSAGE: u32 = WM_APP + 1;

pub(crate) struct AccessKitActivation(pub TreeUpdate);

impl ActivationHandler for AccessKitActivation {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        Some(self.0.clone())
    }
}

pub(crate) struct AccessKitActions {
    hwnd: usize,
    actions: Sender<ActionRequest>,
}

impl AccessKitActions {
    pub(crate) fn new(hwnd: HWND, actions: Sender<ActionRequest>) -> Self {
        Self {
            hwnd: hwnd.0.expose_provenance(),
            actions,
        }
    }
}

impl ActionHandler for AccessKitActions {
    fn do_action(&mut self, request: ActionRequest) {
        if self.actions.send(request).is_err() {
            return;
        }

        let hwnd = HWND(ptr::with_exposed_provenance_mut(self.hwnd));
        // SAFETY: `hwnd` is the opaque handle supplied when the adapter was
        // created. `PostMessageW` is safe to call from the AccessKit thread.
        let _ = unsafe { PostMessageW(Some(hwnd), ACCESSKIT_ACTION_MESSAGE, WPARAM(0), LPARAM(0)) };
    }
}

#[cfg(test)]
mod tests {
    use accesskit::{Action, NodeId, TreeId};
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn actions_can_cross_into_the_window_thread() {
        let (sender, receiver) = mpsc::channel();
        let request = ActionRequest {
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node: NodeId(42),
            data: None,
        };

        let worker_request = request.clone();
        std::thread::spawn(move || sender.send(worker_request))
            .join()
            .expect("worker should complete")
            .expect("window-side receiver should remain alive");

        assert_eq!(receiver.recv().expect("action should be queued"), request);
    }
}
