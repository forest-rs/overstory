// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Win32 window class registration, `WNDPROC`, and message loop.
//!
//! Per-window state is a [`WindowState`], stored in a `Box`.
//! Since a `WNDPROC` is a plain `extern "system" fn`, that `Box`'s raw pointer is stashed
//! in the window's `GWLP_USERDATA` slot (via [`SetWindowLongPtrW`]) right after creation.
//!
//! Access temporarily removes the pointer from `GWLP_USERDATA`; the
//! [`WindowStateMut`] guard restores it on drop. Nested message dispatch
//! therefore cannot create an aliasing mutable reference.

#![expect(unsafe_code, reason = "Win32 FFI")]

use core::{cell::RefCell, ptr};
use std::collections::VecDeque;

use overstory::ElementId;
use windows::Win32::Foundation::{
    E_INVALIDARG, ERROR_CLASS_ALREADY_EXISTS, GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, RECT,
    WPARAM,
};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi;
use windows::Win32::UI::Input::Touch::{REGISTER_TOUCH_WINDOW_FLAGS, RegisterTouchWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, GetClientRect, KillTimer, MSG, PM_REMOVE, PeekMessageW, PostQuitMessage,
    RegisterClassExW, SW_SHOW, SWP_NOACTIVATE, SWP_NOZORDER, SendMessageW, SetTimer, SetWindowPos,
    ShowWindow, TranslateMessage, WINDOW_EX_STYLE, WM_CHAR, WM_DESTROY, WM_GETOBJECT, WM_KILLFOCUS,
    WM_PAINT, WM_QUIT, WM_SETFOCUS, WM_TIMER, WNDCLASSEXW, WS_OVERLAPPEDWINDOW,
};

const WINDOW_CLASS_NAME: windows::core::PCWSTR = windows::core::w!("OverstoryWin32Window");
pub(crate) const WAKEUP_TIMER_ID: usize = 1;

/// Enables per-monitor-v2 DPI awareness for this process.
///
/// Must run before any window is created.
pub(crate) fn enable_per_monitor_dpi_awareness() {
    // SAFETY: `SetProcessDpiAwarenessContext` has no preconditions beyond being called early
    //          in process startup, before any window is created.
    let _ = unsafe {
        HiDpi::SetProcessDpiAwarenessContext(HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
    };
}

/// Registers this crate's window class, idempotently.
#[expect(
    clippy::cast_possible_truncation,
    reason = "`WNDCLASSEXW` size fits its u32 size field"
)]
fn register_window_class() -> windows::core::Result<HINSTANCE> {
    // SAFETY: `None` requests the module containing the running process.
    let instance: HINSTANCE = unsafe { GetModuleHandleW(None) }?.into();
    let class = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as _,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(wndproc),
        hInstance: instance,
        lpszClassName: WINDOW_CLASS_NAME,
        ..Default::default()
    };

    // SAFETY: `class` remains valid for the duration of the call.
    if unsafe { RegisterClassExW(&class) } == 0 {
        // SAFETY: read immediately after the failed Win32 call above.
        let error = unsafe { GetLastError() };
        if error != ERROR_CLASS_ALREADY_EXISTS {
            return Err(windows::core::Error::from_hresult(
                windows::core::HRESULT::from_win32(error.0),
            ));
        }
    }

    Ok(instance)
}

/// Creates this crate's top-level window.
///
/// # Safety
///
/// The calling thread must be the thread that will run the message loop ([`run_message_loop`]).
pub(crate) unsafe fn create_window(options: super::WindowOptions) -> windows::core::Result<HWND> {
    let instance = register_window_class()?;

    let (width, height) = options.size();
    let title = windows::core::HSTRING::from(options.title());

    // The requested size is a logical client-area size. Scale it for the
    // process's initial monitor before adding the non-client frame.
    // SAFETY: DPI awareness was established before this function was called.
    let dpi = match unsafe { HiDpi::GetDpiForSystem() } {
        0 => 96,
        dpi => dpi,
    };
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: logical_to_physical(width, dpi)?,
        bottom: logical_to_physical(height, dpi)?,
    };
    // SAFETY: `rect` is a valid, fully initialized `RECT`.
    unsafe {
        HiDpi::AdjustWindowRectExForDpi(
            &mut rect,
            WS_OVERLAPPEDWINDOW,
            false,
            WINDOW_EX_STYLE::default(),
            dpi,
        )
    }?;
    let adjusted_width = rect.right - rect.left;
    let adjusted_height = rect.bottom - rect.top;

    // SAFETY: `title` is valid null-terminated wide strings for the duration of this call.
    let hwnd = unsafe {
        CreateWindowExW(
            // Match AdjustWindowRectExForDpi. WS_EX_OVERLAPPEDWINDOW
            // adds a recessed client edge inside the actual resize frame.
            WINDOW_EX_STYLE::default(),
            WINDOW_CLASS_NAME,
            &title,
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            adjusted_width,
            adjusted_height,
            None,
            None,
            Some(instance),
            None,
        )
    }?;

    // SAFETY: `hwnd` was created above and remains on this thread.
    if let Err(error) = unsafe { RegisterTouchWindow(hwnd, REGISTER_TOUCH_WINDOW_FLAGS::default()) }
    {
        // SAFETY: creation succeeded, but the window has not escaped this function.
        let _ = unsafe { DestroyWindow(hwnd) };
        return Err(error);
    }

    Ok(hwnd)
}

fn logical_to_physical(value: u32, dpi: u32) -> windows::core::Result<i32> {
    const BASE_DPI: u64 = 96;
    let scaled = (u64::from(value) * u64::from(dpi) + BASE_DPI / 2) / BASE_DPI;
    i32::try_from(scaled).map_err(|_| {
        windows::core::Error::new(
            E_INVALIDARG,
            "initial logical window size exceeds Win32 limits",
        )
    })
}

/// Shows a created window.
///
/// # Safety
///
/// `hwnd` must be a valid window handle.
pub(crate) unsafe fn show_window(hwnd: HWND) {
    // SAFETY: `hwnd` is valid.
    let _ = unsafe { ShowWindow(hwnd, SW_SHOW) };
}

/// Returns the client-area size of `hwnd` in physical pixels.
///
/// # Safety
///
/// `hwnd` must be a valid window handle.
pub(crate) unsafe fn client_size(hwnd: HWND) -> windows::core::Result<(u32, u32)> {
    let mut rect = RECT::default();
    // SAFETY: `hwnd` is valid, `rect` is zero initialized.
    unsafe { GetClientRect(hwnd, &mut rect) }?;
    Ok((
        (rect.right - rect.left).cast_unsigned(),
        (rect.bottom - rect.top).cast_unsigned(),
    ))
}

/// Applies the bounds Windows recommends after a per-monitor DPI change.
///
/// # Safety
///
/// `hwnd` must be valid and `lparam` must be the value from the current
/// `WM_DPICHANGED` message.
pub(crate) unsafe fn apply_dpi_change(hwnd: HWND, lparam: LPARAM) -> windows::core::Result<()> {
    let rect = ptr::with_exposed_provenance::<RECT>(lparam.0.cast_unsigned());
    // SAFETY: Win32 guarantees that `lparam` points to a `RECT` for the
    // duration of `WM_DPICHANGED`.
    let rect = unsafe { &*rect };
    // SAFETY: `hwnd` is valid and the suggested rectangle came from Win32.
    unsafe {
        SetWindowPos(
            hwnd,
            None,
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
            SWP_NOACTIVATE | SWP_NOZORDER,
        )
    }
}

/// Invalidates the window so the message loop receives `WM_PAINT`.
///
/// # Safety
///
/// `hwnd` must be a valid window handle.
pub(crate) unsafe fn request_paint(hwnd: HWND) -> windows::core::Result<()> {
    // SAFETY: `hwnd` is valid; `None` invalidates the whole client area.
    if unsafe { InvalidateRect(Some(hwnd), None, false) }.as_bool() {
        Ok(())
    } else {
        Err(windows::core::Error::from_thread())
    }
}

/// Validates the update region associated with `WM_PAINT`.
///
/// # Safety
///
/// `hwnd` must be valid and this must run while handling `WM_PAINT`.
unsafe fn validate_paint(hwnd: HWND) {
    let mut paint = PAINTSTRUCT::default();
    // SAFETY: `paint` is valid for both calls and this is the `WM_PAINT`
    // handler for `hwnd`.
    unsafe {
        BeginPaint(hwnd, &mut paint);
        let _ = EndPaint(hwnd, &paint);
    }
}

/// Runs the Win32 message loop until `WM_QUIT`.
///
/// # Safety
///
/// Must be called on the thread that created the window this loop is pumping messages for.
pub(crate) unsafe fn run_message_loop(hwnd: HWND) -> windows::core::Result<()> {
    let timer = super::wake::DeadlineTimer::new();
    let mut msg = MSG::default();
    loop {
        // SAFETY: pump all messages for this thread, including WM_QUIT.
        if unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
            if msg.message == WM_QUIT {
                return Ok(());
            }
            // SAFETY: the queue supplied a valid message.
            unsafe {
                _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            continue;
        }
        // PeekMessage can dispatch sent messages. Re-read the deadline after
        // it returns, and release the state guard before any reentrant call.
        // SAFETY: this thread owns the host window until WM_DESTROY posts quit.
        let delay = unsafe { super::WindowState::fetch(hwnd) }
            .and_then(|state| state.duration_until_next_wakeup());
        if timer.wait(delay)? {
            // SAFETY: the window proc will check the actual monotonic deadline.
            unsafe {
                SendMessageW(hwnd, WM_TIMER, Some(WPARAM(WAKEUP_TIMER_ID)), None);
            }
        }
    }
}

/// Returns the DPI scale factor for `hwnd` (1.0 at 96 DPI).
///
/// # Safety
///
/// `hwnd` must be a valid window handle.
pub(crate) unsafe fn dpi_scale_factor(hwnd: HWND) -> f64 {
    const BASE_DPI: f64 = 96.;
    // SAFETY: `hwnd` is valid.
    let dpi = unsafe { HiDpi::GetDpiForWindow(hwnd) };
    if dpi == 0 { 1. } else { dpi as f64 / BASE_DPI }
}

/// Native menu and sizing loops take over message dispatch. Only those
/// nested loops need a `WM_TIMER` fallback.
pub(crate) fn arm_modal_wakeup(
    hwnd: HWND,
    duration: Option<std::time::Duration>,
) -> windows::core::Result<()> {
    match duration {
        Some(duration) => {
            let millis = u32::try_from(duration.as_nanos().div_ceil(1_000_000))
                .unwrap_or(u32::MAX)
                .max(1);
            // SAFETY: `hwnd` is a window owned by this crate, on this thread.
            if unsafe { SetTimer(Some(hwnd), WAKEUP_TIMER_ID, millis, None) } == 0 {
                return Err(windows::core::Error::from_thread());
            }
        }
        None => {
            // SAFETY: `hwnd` is a window owned by this crate, on this thread.
            //          Killing a timer that isn't currently set is a no-op.
            let _ = unsafe { KillTimer(Some(hwnd), WAKEUP_TIMER_ID) };
        }
    }
    Ok(())
}

// A callback may synchronously send input while the window state is borrowed.
// Defer only committed characters and focus boundaries, which return zero.
// Never retain a pointer, touch handle or a reference to mutable IMM32 data.
enum PendingInput {
    Char(WPARAM, LPARAM),
    Focus(bool),
}

thread_local! {
    // A callback can enter another window on the same UI thread. Keep each
    // window's FIFO scoped to its own outer dispatch, including while draining.
    static DISPATCHES: RefCell<Vec<(HWND, VecDeque<PendingInput>)>> = const { RefCell::new(Vec::new()) };
}

struct InputDispatch {
    editor: Option<ElementId>,
}

impl InputDispatch {
    fn begin(hwnd: HWND, editor: Option<ElementId>) -> Self {
        DISPATCHES.with_borrow_mut(|stack| stack.push((hwnd, VecDeque::new())));
        Self { editor }
    }

    fn defer(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> bool {
        let input = match msg {
            WM_CHAR => PendingInput::Char(wparam, lparam),
            WM_SETFOCUS | WM_KILLFOCUS => PendingInput::Focus(msg == WM_SETFOCUS),
            _ => return false,
        };
        DISPATCHES.with_borrow_mut(|stack| {
            let Some((_, queue)) = stack.iter_mut().rev().find(|(window, _)| *window == hwnd)
            else {
                return false;
            };
            queue.push_back(input);
            true
        })
    }

    fn next(&self, editor: Option<ElementId>) -> Option<(u32, WPARAM, LPARAM)> {
        DISPATCHES.with_borrow_mut(|stack| {
            let (_, queue) = stack.last_mut()?;
            while let Some(input) = queue.pop_front() {
                match input {
                    // A callback that moved focus must not redirect text to a new field.
                    PendingInput::Char(w, l) if editor.is_some() && editor == self.editor => {
                        return Some((WM_CHAR, w, l));
                    }
                    PendingInput::Char(..) => {}
                    PendingInput::Focus(focused) => {
                        let msg = if focused { WM_SETFOCUS } else { WM_KILLFOCUS };
                        return Some((msg, WPARAM(0), LPARAM(0)));
                    }
                }
            }
            None
        })
    }
}

impl Drop for InputDispatch {
    fn drop(&mut self) {
        DISPATCHES.with_borrow_mut(|stack| {
            stack.pop();
        });
    }
}

/// The `WNDPROC` for this crate's window class.
///
/// # Safety
///
/// This function is only ever called by the Win32 message dispatcher via the function pointer
/// installed in [`register_window_class`], which guarantees the standard `WNDPROC` contract
/// (valid `hwnd`, message dispatched on the window's owning thread).
unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_GETOBJECT {
        // SAFETY: `hwnd` is valid, and any retained pointer was installed by
        // `WindowState::attach`.
        if let Some(state) = unsafe { super::WindowState::fetch(hwnd) }
            && let Some(result) = state.handle_wm_getobject(wparam, lparam)
        {
            return result;
        }
        // SAFETY: always valid to call from a window procedure.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }

    if msg == WM_PAINT {
        // SAFETY: this is `hwnd`'s `WM_PAINT` handler.
        unsafe { validate_paint(hwnd) };
    }

    let mut accesskit_events = Vec::new();
    let outcome = if super::state::would_handle_message(msg, wparam)
        // SAFETY: `hwnd` is valid.
        && let Some(mut state) = unsafe { super::WindowState::fetch(hwnd) }
    {
        let dispatch = InputDispatch::begin(hwnd, state.focused());
        let outcome = state.handle_message(msg, wparam, lparam);
        while let Some((msg, wparam, lparam)) = dispatch.next(state.focused()) {
            // The nested sender already received zero. Keep the original
            // message's disposition and process any further sends in order.
            state.handle_message(msg, wparam, lparam);
        }
        accesskit_events = state.take_accesskit_events();
        outcome
    } else if InputDispatch::defer(hwnd, msg, wparam, lparam) {
        super::state::MessageOutcome::Handled(0)
    } else if msg == WM_DESTROY {
        // SAFETY: `hwnd` is valid.
        if let Some(state) = unsafe { super::WindowState::fetch(hwnd) } {
            state.destroy();
            // This host has one top-level window, so destroying its attached
            // state ends the active message loop.
            // SAFETY: always valid to call from a window procedure.
            unsafe { PostQuitMessage(0) };
            super::state::MessageOutcome::Handled(0)
        } else {
            // Initialization and error cleanup can destroy a window before
            // state is attached; no message loop belongs to that window yet.
            super::state::MessageOutcome::Forward
        }
    } else {
        super::state::MessageOutcome::Forward
    };

    // Raising UIA events can synchronously dispatch `WM_GETOBJECT`, so the
    // state guard must be gone before this point.
    for events in accesskit_events {
        events.raise();
    }

    match outcome {
        super::state::MessageOutcome::Forward => {
            // SAFETY: always valid to call from a window procedure.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        super::state::MessageOutcome::ForwardWithParameters(wparam, lparam) => {
            // SAFETY: the reducer supplied replacement parameters for this message.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        super::state::MessageOutcome::Handled(result) => LRESULT(result),
        super::state::MessageOutcome::Close => {
            // The state guard has been dropped and restored before this call.
            // That lets the nested `WM_DESTROY` retrieve and drop it exactly once.
            // SAFETY: `hwnd` is this live window.
            if let Err(error) = unsafe { DestroyWindow(hwnd) } {
                eprintln!("overstory_host_windows: failed to destroy window: {error}");
            }
            LRESULT(0)
        }
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::UI::WindowsAndMessaging::{PM_REMOVE, PeekMessageW, WM_QUIT};

    use super::*;

    #[test]
    fn logical_client_size_scales_for_the_initial_dpi() {
        assert_eq!(logical_to_physical(800, 96).unwrap(), 800);
        assert_eq!(logical_to_physical(800, 144).unwrap(), 1_200);
        assert_eq!(logical_to_physical(1, 120).unwrap(), 1);
    }

    #[test]
    fn oversized_client_dimensions_are_rejected() {
        assert!(logical_to_physical(u32::MAX, u32::MAX).is_err());
    }

    #[test]
    fn client_edges_meet_the_resize_frame() {
        use windows::Win32::Foundation::POINT;
        use windows::Win32::Graphics::Gdi::ClientToScreen;
        use windows::Win32::UI::WindowsAndMessaging::{
            GetWindowRect, HTBOTTOM, HTBOTTOMRIGHT, HTLEFT, HTRIGHT, WM_NCHITTEST,
        };
        // SAFETY: the hidden window belongs to this test thread and remains
        // alive through all coordinate queries and synchronous hit tests.
        unsafe {
            let hwnd = create_window(super::super::WindowOptions::default().initial_size(600, 400))
                .unwrap();
            let (width, height) = client_size(hwnd).unwrap();
            let right = i32::try_from(width).unwrap();
            let bottom = i32::try_from(height).unwrap();
            let hit_test = |point: POINT| {
                let param = LPARAM(((point.y << 16) | (point.x & 0xffff)) as isize);
                SendMessageW(hwnd, WM_NCHITTEST, None, Some(param)).0
            };
            for (x, y, expected) in [
                (-1, bottom / 2, HTLEFT),
                (right, bottom / 2, HTRIGHT),
                (right / 2, bottom, HTBOTTOM),
            ] {
                let mut point = POINT { x, y };
                assert!(ClientToScreen(hwnd, &mut point).as_bool());
                assert_eq!(
                    hit_test(point),
                    expected as isize,
                    "client point ({x}, {y})"
                );
            }

            // Windows can classify the first pixel outside both client edges
            // as HTRIGHT. Probe the diagonal grip at the outer frame corner.
            let mut frame = RECT::default();
            GetWindowRect(hwnd, &mut frame).unwrap();
            let corner = POINT {
                x: frame.right - 1,
                y: frame.bottom - 1,
            };
            assert_eq!(hit_test(corner), HTBOTTOMRIGHT as isize);
            DestroyWindow(hwnd).unwrap();
        }
    }

    #[test]
    fn sent_characters_reach_the_editor_once_between_compositions() {
        use super::super::input;
        use ui_events::text::TextInputEvent as Text;
        use ui_events_windows::WindowMessageReducer;

        // SAFETY: this thread owns the hidden window, and drops the reducer
        // before destroying it. Only WM_CHAR values from its wndproc are reduced.
        unsafe {
            let hwnd = create_window(super::super::WindowOptions::default()).unwrap();
            let mut ui = overstory::Ui::new();
            let field = ui.append(ui.root(), overstory::TextInput::new());
            ui.set_focus(Some(field));
            let mut host = input::create_host(ui);
            {
                let mut reducer = WindowMessageReducer::new(hwnd.0, 1.);
                let dispatch = InputDispatch::begin(hwnd, host.ui().focused());
                let _ = host.dispatch_text_input_at(
                    &[
                        Text::composition("ni"),
                        Text::CompositionEnd,
                        Text::insert("你"),
                    ],
                    1,
                );
                SendMessageW(hwnd, WM_CHAR, Some(WPARAM(32)), Some(LPARAM(1)));
                assert_eq!(host.text_input_document_snapshot().unwrap().text, "你");
                while let Some((msg, w, l)) = dispatch.next(host.ui().focused()) {
                    for event in reducer.reduce(msg, w.0, l.0, 2).events {
                        assert!(input::dispatch(&mut host, event, 2).handled);
                    }
                }
                let _ = host.dispatch_text_input_at(
                    &[
                        Text::composition("hao"),
                        Text::CompositionEnd,
                        Text::insert("好"),
                    ],
                    3,
                );
                assert_eq!(host.text_input_document_snapshot().unwrap().text, "你 好");
            }
            DestroyWindow(hwnd).unwrap();
        }
    }

    #[test]
    fn sent_characters_wait_for_the_callback_and_keep_their_order() {
        let mut ui = overstory::Ui::new();
        let editor = Some(ui.append(ui.root(), overstory::TextInput::new()));
        let other = Some(ui.append(ui.root(), overstory::TextInput::new()));
        // SAFETY: this thread owns the hidden window throughout synchronous delivery.
        unsafe {
            let hwnd = create_window(super::super::WindowOptions::default()).unwrap();
            let dispatch = InputDispatch::begin(hwnd, editor);
            let send = |unit| SendMessageW(hwnd, WM_CHAR, Some(WPARAM(unit)), Some(LPARAM(1)));
            send(32);
            send(0xd83d);
            assert_eq!(
                dispatch.next(editor),
                Some((WM_CHAR, WPARAM(32), LPARAM(1)))
            );
            // Another sent character can arrive during dispatch of the first.
            send(0xde42);
            for unit in [0xd83d, 0xde42] {
                assert_eq!(
                    dispatch.next(editor),
                    Some((WM_CHAR, WPARAM(unit), LPARAM(1)))
                );
            }
            assert_eq!(dispatch.next(editor), None);
            SendMessageW(hwnd, WM_KILLFOCUS, None, None);
            send(32);
            assert_eq!(
                dispatch.next(editor),
                Some((WM_KILLFOCUS, WPARAM(0), LPARAM(0)))
            );
            assert_eq!(dispatch.next(other), None);
            drop(dispatch);
            assert!(!InputDispatch::defer(hwnd, WM_CHAR, WPARAM(32), LPARAM(1)));
            DestroyWindow(hwnd).unwrap();
        }
    }

    #[test]
    fn destroying_an_unattached_window_does_not_end_a_future_message_loop() {
        // SAFETY: this test creates and destroys the window on one thread.
        let hwnd = unsafe { create_window(super::super::WindowOptions::default()) }
            .expect("window should be created");
        // SAFETY: `hwnd` was just created on this thread.
        unsafe { DestroyWindow(hwnd) }.expect("window should be destroyed");

        let mut message = MSG::default();
        // SAFETY: `message` is initialized and this inspects the current
        // thread's queue.
        let found_quit =
            unsafe { PeekMessageW(&mut message, None, WM_QUIT, WM_QUIT, PM_REMOVE) }.as_bool();
        assert!(!found_quit, "cleanup must not post `WM_QUIT`");
    }
}
