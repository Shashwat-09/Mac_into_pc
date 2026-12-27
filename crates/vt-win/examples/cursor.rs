//! Our pointers for 6 seconds, then the user's own again; also on Ctrl+C.
use windows::core::BOOL;
use windows::Win32::System::Console::SetConsoleCtrlHandler;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};

unsafe extern "system" fn on_break(_: u32) -> BOOL {
    vt_win::cursor::restore();
    BOOL::from(false) // and end as usual
}

fn main() -> Result<(), String> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        SetConsoleCtrlHandler(Some(on_break), true).map_err(|e| e.to_string())?;
    }
    let scale = vt_win::primary_monitor().1;
    println!("scale {scale}, allowed {}, size {} px", vt_win::cursor::allowed(), vt_win::cursor::size(scale));
    let dir = std::env::temp_dir().join("mac_into_pc-cursor-example");
    let on = vt_win::cursor::start_in(Some(&dir), scale)?;
    println!("on for 6 s: move over text, links and the edges of a window");
    std::thread::sleep(std::time::Duration::from_secs(6));
    drop(on);
    let _ = std::fs::remove_dir_all(dir);
    println!("restored");
    Ok(())
}
