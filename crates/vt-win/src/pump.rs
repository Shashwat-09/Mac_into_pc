//! A thread with a Windows message loop, for hooks that need one.
use std::sync::{mpsc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, PeekMessageW, PostThreadMessageW, MSG, PM_NOREMOVE, WM_QUIT, WM_USER,
};

pub(crate) type Stop = Box<dyn Fn() + Send + Sync>;

/// Start a thread, run `setup` on it, then pump messages until the returned closure is called.
/// What `setup` returns is dropped on that same thread when the loop ends, so hooks are removed where they were made.
/// The closure waits for the thread to finish, except when it is called from that very thread.
pub(crate) fn spawn<T: 'static>(
    name: &str,
    setup: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<Stop, String> {
    let (tx, rx) = mpsc::channel::<Result<u32, String>>();
    let handle = thread::Builder::new()
        .name(name.to_string())
        .spawn(move || {
            let mut msg = MSG::default();
            // The first look at the queue creates it, so a WM_QUIT sent right after start is not lost.
            let _ = unsafe { PeekMessageW(&mut msg, None, WM_USER, WM_USER, PM_NOREMOVE) };
            let guard = match setup() {
                Ok(guard) => guard,
                Err(e) => {
                    let _ = tx.send(Err(e));
                    return;
                }
            };
            let _ = tx.send(Ok(unsafe { GetCurrentThreadId() }));
            // 0 = WM_QUIT, -1 = error: both end the loop.
            while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
                unsafe { DispatchMessageW(&msg) };
            }
            drop(guard);
        })
        .map_err(|e| format!("could not start the {name} thread: {e}"))?;

    let tid = match rx.recv() {
        Ok(Ok(tid)) => tid,
        Ok(Err(e)) => {
            let _ = handle.join();
            return Err(e);
        }
        Err(_) => {
            let _ = handle.join();
            return Err(format!("the {name} thread stopped while starting"));
        }
    };

    let slot = Mutex::new(Some(handle));
    Ok(Box::new(move || {
        // Holding the handle keeps the thread id from being reused.
        let Some(handle) = slot.lock().unwrap_or_else(PoisonError::into_inner).take() else { return };
        let mut asked = false;
        for _ in 0..100 {
            asked = unsafe { PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0)) }.is_ok();
            if asked || handle.is_finished() {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let own_thread = handle.thread().id() == thread::current().id();
        if !own_thread && (asked || handle.is_finished()) {
            let _ = handle.join();
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    struct Flag(Arc<AtomicBool>);
    impl Drop for Flag {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    #[test]
    fn stop_ends_the_thread_and_drops_the_guard() {
        let dropped = Arc::new(AtomicBool::new(false));
        let flag = Flag(dropped.clone());
        let stop = spawn("test pump", move || Ok(flag)).expect("pump starts");
        assert!(!dropped.load(Ordering::SeqCst));
        stop();
        assert!(dropped.load(Ordering::SeqCst));
        stop(); // a second call does nothing
    }

    #[test]
    fn a_failed_setup_is_reported() {
        let r = spawn::<()>("test pump", || Err("no".into()));
        assert_eq!(r.err().as_deref(), Some("no"));
    }
}
