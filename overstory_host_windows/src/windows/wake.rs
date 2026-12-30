// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Wait for a frame or UI deadline without blocking delivery of Win32 input.

#![expect(unsafe_code, reason = "Win32 message and timer waits")]

use core::time::Duration;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, INFINITE, SetWaitableTimer,
    TIMER_ALL_ACCESS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, QS_ALLINPUT,
};

/// Reuse one auto-reset timer per UI thread. Fall back to the message wait's
/// own timeout when high resolution timers are unavailable.
pub(super) struct DeadlineTimer(Option<HANDLE>);

impl DeadlineTimer {
    pub(super) fn new() -> Self {
        // SAFETY: unnamed, unshared handle owned until Drop.
        Self(
            unsafe {
                CreateWaitableTimerExW(
                    None,
                    None,
                    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                    TIMER_ALL_ACCESS.0,
                )
            }
            .ok(),
        )
    }

    /// Returns true when the caller should check the host clock again.
    pub(super) fn wait(&self, delay: Option<Duration>) -> windows::core::Result<bool> {
        let mut timeout = INFINITE;
        let mut armed = false;
        if let Some(delay) = delay {
            if delay.is_zero() {
                return Ok(true);
            }
            if let Some(handle) = self.0 {
                let due = relative_due_time(delay);
                // SAFETY: the timer is live, the relative due time is copied
                // during this call, and no callbacks or periodic wakeups run.
                armed = unsafe { SetWaitableTimer(handle, &due, 0, None, None, false) }.is_ok();
            }
            if !armed {
                timeout = u32::try_from(delay.as_nanos().div_ceil(1_000_000))
                    .unwrap_or(INFINITE - 1)
                    .min(INFINITE - 1);
            }
        }
        let handles = self.0.as_slice();
        // SAFETY: the optional handle remains valid throughout the wait.
        // INPUTAVAILABLE includes messages previously observed by PeekMessage.
        let result = unsafe {
            MsgWaitForMultipleObjectsEx(
                armed.then_some(handles),
                timeout,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            )
        };
        if result == WAIT_FAILED {
            return Err(windows::core::Error::from_thread());
        }
        Ok(result == WAIT_TIMEOUT || (armed && result == WAIT_OBJECT_0))
    }
}

impl Drop for DeadlineTimer {
    fn drop(&mut self) {
        if let Some(handle) = self.0.take() {
            // SAFETY: this is the only owner and the wait has returned.
            let _ = unsafe { CloseHandle(handle) };
        }
    }
}

// A negative count of 100 ns intervals is relative. Round up so a short
// delay cannot turn into zero (an absolute date in the past).
fn relative_due_time(delay: Duration) -> i64 {
    -i64::try_from(delay.as_nanos().div_ceil(100)).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_deadlines_round_up_without_overflow() {
        assert_eq!(relative_due_time(Duration::from_nanos(1)), -1);
        assert_eq!(relative_due_time(Duration::from_nanos(100)), -1);
        assert_eq!(relative_due_time(Duration::from_nanos(101)), -2);
        assert_eq!(relative_due_time(Duration::MAX), -i64::MAX);
    }

    #[test]
    fn queued_input_interrupts_both_wait_paths() {
        use windows::Win32::System::Threading::GetCurrentThreadId;
        use windows::Win32::UI::WindowsAndMessaging::{
            MSG, PM_NOREMOVE, PM_REMOVE, PeekMessageW, PostThreadMessageW, WM_APP,
        };
        let mut msg = MSG::default();
        // SAFETY: use a private message on this test thread's own queue.
        unsafe {
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
            for timer in [DeadlineTimer(None), DeadlineTimer::new()] {
                PostThreadMessageW(
                    GetCurrentThreadId(),
                    WM_APP,
                    windows::Win32::Foundation::WPARAM::default(),
                    windows::Win32::Foundation::LPARAM::default(),
                )
                .unwrap();
                assert!(PeekMessageW(&mut msg, None, WM_APP, WM_APP, PM_NOREMOVE).as_bool());
                assert!(!timer.wait(Some(Duration::from_secs(1))).unwrap());
                assert!(PeekMessageW(&mut msg, None, WM_APP, WM_APP, PM_REMOVE).as_bool());
                assert!(timer.wait(Some(Duration::ZERO)).unwrap());
            }
        }
    }
}
