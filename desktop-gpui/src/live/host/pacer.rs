//! Single capture worker per grant. A wake posted before a wait remains set.
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    time::Duration,
};
use windows::Win32::{
    Foundation::{HANDLE, WAIT_FAILED},
    System::Threading::{
        CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateEventW, CreateWaitableTimerExW,
        SYNCHRONIZATION_SYNCHRONIZE, SetEvent, SetWaitableTimer, TIMER_MODIFY_STATE,
        WaitForMultipleObjects, WaitForSingleObject,
    },
};

pub(super) struct Pacer {
    event: OwnedHandle,
    timer: OwnedHandle,
}

impl Pacer {
    pub(super) fn new() -> windows::core::Result<Self> {
        // Each unnamed kernel handle is owned here until the last Flow drops.
        unsafe {
            let timer = OwnedHandle::from_raw_handle(
                CreateWaitableTimerExW(
                    None,
                    None,
                    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                    (TIMER_MODIFY_STATE | SYNCHRONIZATION_SYNCHRONIZE).0,
                )?
                .0,
            );
            let event = OwnedHandle::from_raw_handle(CreateEventW(None, false, false, None)?.0);
            Ok(Self { event, timer })
        }
    }

    pub(super) fn wake(&self) -> bool {
        unsafe { SetEvent(HANDLE(self.event.as_raw_handle())).is_ok() }
    }

    pub(super) fn wait(&self, delay: Duration) -> bool {
        let event = HANDLE(self.event.as_raw_handle());
        let timer = HANDLE(self.timer.as_raw_handle());
        // Negative relative due time in 100 ns units. The capture loop always
        // rechecks its monotonic deadline, also after a spurious wake-up.
        let due = -(delay.as_nanos().div_ceil(100).clamp(1, i64::MAX as u128) as i64);
        let ms = (delay.as_millis() + 1).min(u128::from(u32::MAX - 1)) as u32;
        unsafe {
            if SetWaitableTimer(timer, &due, 0, None, None, false).is_ok()
                && WaitForMultipleObjects(&[event, timer], false, ms) != WAIT_FAILED
            {
                return true;
            }
            // Preserve the same wake token if arming just this tick failed.
            WaitForSingleObject(event, ms) != WAIT_FAILED
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::WAIT_TIMEOUT;

    #[test]
    fn a_pending_input_wake_is_consumed_once() {
        // Unsupported hosts use the normal thread parking path.
        let Ok(pacer) = Pacer::new() else { return };
        assert!(pacer.wake());
        assert!(pacer.wake());
        assert!(pacer.wait(Duration::from_millis(100)));
        // SAFETY: The pacer owns this auto-reset event throughout the poll.
        let ready = unsafe { WaitForSingleObject(HANDLE(pacer.event.as_raw_handle()), 0) };
        assert_eq!(ready, WAIT_TIMEOUT);
    }
}
