//! Hides the desktop icons of Windows for 8 seconds and shows them again, also on Ctrl+C. Nothing else is touched.
//! Ended by force in between, they come back with a second run of this: it begins with `restore`.
use std::sync::mpsc::{channel, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use vt_win::deskicons::{describe, hide_and_tell, look, restore, Icons};
use windows::core::BOOL;
use windows::Win32::System::Console::SetConsoleCtrlHandler;

static END: Mutex<Option<Sender<()>>> = Mutex::new(None);
unsafe extern "system" fn stop(_: u32) -> BOOL {
    if let Some(end) = END.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = end.send(());
    }
    std::thread::sleep(Duration::from_secs(1)); // Windows ends us as soon as this returns
    true.into()
}

fn wait_for(want: Icons) -> Option<u128> {
    let t = Instant::now();
    while look() != want {
        if t.elapsed() > Duration::from_secs(3) {
            return None;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    Some(t.elapsed().as_millis())
}

fn main() -> Result<(), String> {
    restore();
    std::thread::sleep(Duration::from_millis(200));
    println!("before: {}", describe());
    if look() == Icons::Off {
        println!("You keep the icons of Windows switched off: nothing is changed.");
        return Ok(());
    }
    let (tx, rx) = channel();
    *END.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
    unsafe { SetConsoleCtrlHandler(Some(stop), true) }.map_err(|e| e.to_string())?;
    let hidden = hide_and_tell(|now| println!("told: {now:?}"))?;
    println!("hidden after {:?} ms: {}", wait_for(Icons::Hidden), describe());
    let _ = rx.recv_timeout(Duration::from_secs(8));
    drop(hidden);
    println!("shown after {:?} ms: {}", wait_for(Icons::Shown), describe());
    Ok(())
}
