//! COM for the current thread, switched off again afterwards.
use std::marker::PhantomData;
use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};

/// Runs `work` with COM on. Every COM object must stay inside `work`: a closure drops all of its objects and temporaries before
/// COM goes off, while a guard next to them in one function can go first and leave a crash. Return plain data only.
pub(crate) fn with_com<T>(work: impl FnOnce() -> Option<T>) -> Option<T> {
    let _com = Com::start()?;
    work()
}

/// Tied to its thread, so not `Send`.
struct Com {
    ours: bool,
    _thread: PhantomData<*const ()>,
}

impl Com {
    fn start() -> Option<Com> {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        // S_OK and S_FALSE both need a matching CoUninitialize. With RPC_E_CHANGED_MODE the thread
        // already runs COM in the other mode: usable, but not ours to switch off.
        if hr.is_ok() || hr == RPC_E_CHANGED_MODE {
            Some(Com { ours: hr.is_ok(), _thread: PhantomData })
        } else {
            None
        }
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.ours {
            unsafe { CoUninitialize() }
        }
    }
}
