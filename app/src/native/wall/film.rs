//! Films, played by Media Foundation and decoded by the chip. Only the pictures: the sound is not even opened.
//!
//! Its functions are looked up when the first film is there: a program that names them for the loader does not start at all on the editions
//! of Windows that come without Media Foundation, and it would carry them along for everybody who has no film.
use super::reel::{Cells, Feed, Info, Shot, Step, SOFT};
use std::{ffi::c_void, fs::File, os::windows::fs::FileExt, path::Path, sync::{atomic::{AtomicU64, Ordering::SeqCst}, Arc, Mutex, OnceLock}};
use windows::core::{implement, s, w, Interface, Ref, Result, GUID, HRESULT, HSTRING, Owned, PCSTR, PCWSTR};
use windows::Win32::Foundation::{E_FAIL, E_NOTIMPL, HANDLE, HMODULE, S_FALSE, S_OK, WAIT_OBJECT_0};
use windows::Win32::Graphics::{Direct3D::{D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0}, Direct3D11::*, Dxgi::{IDXGIAdapter, IDXGIDevice2, IDXGIDevice3, IDXGIResource}};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, ISequentialStream_Impl, IStream, IStream_Impl, COINIT_MULTITHREADED, LOCKTYPE, STATFLAG, STATSTG, STGC, STGTY_STREAM, STREAM_SEEK, STREAM_SEEK_CUR, STREAM_SEEK_SET};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::{LibraryLoader::{GetProcAddress, LoadLibraryW}, Threading::{CreateEventW, WaitForSingleObject}};

// ---------- its functions ----------
type Out = *mut *mut c_void;
struct Mf {
    begin: unsafe extern "system" fn(u32, u32) -> HRESULT,
    end: unsafe extern "system" fn() -> HRESULT,
    attributes: unsafe extern "system" fn(Out, u32) -> HRESULT,
    kind: unsafe extern "system" fn(Out) -> HRESULT,
    manager: unsafe extern "system" fn(*mut u32, Out) -> HRESULT,
    bytes: unsafe extern "system" fn(*mut c_void, Out) -> HRESULT,
    reader: unsafe extern "system" fn(*mut c_void, *mut c_void, Out) -> HRESULT,
}
fn mf() -> Result<&'static Mf> {
    static MF: OnceLock<Option<Mf>> = OnceLock::new();
    // Safe as long as each field has the type that the headers of Windows give its function.
    unsafe fn find<T: Copy>(dll: PCWSTR, name: PCSTR) -> Option<T> {
        const { assert!(size_of::<T>() == size_of::<usize>()) };
        unsafe { GetProcAddress(LoadLibraryW(dll).ok()?, name).map(|f| std::mem::transmute_copy(&f)) }
    }
    MF.get_or_init(|| unsafe {
        let plat = w!("mfplat.dll");
        Some(Mf {
            begin: find(plat, s!("MFStartup"))?,
            end: find(plat, s!("MFShutdown"))?,
            attributes: find(plat, s!("MFCreateAttributes"))?,
            kind: find(plat, s!("MFCreateMediaType"))?,
            manager: find(plat, s!("MFCreateDXGIDeviceManager"))?,
            bytes: find(plat, s!("MFCreateMFByteStreamOnStreamEx"))?,
            reader: find(w!("mfreadwrite.dll"), s!("MFCreateSourceReaderFromByteStream"))?,
        })
    }).as_ref().ok_or_else(|| windows::core::Error::new(E_NOTIMPL, "this Windows has no Media Foundation"))
}
/// What such a function hands out.
fn new<T: Interface>(f: impl FnOnce(Out) -> HRESULT) -> Result<T> {
    let mut p = std::ptr::null_mut();
    f(&mut p).ok()?;
    if p.is_null() { return Err(E_FAIL.into()); }
    Ok(unsafe { T::from_raw(p) })
}

/// While one of these is there Media Foundation runs. It counts them.
pub struct Runs(());
impl Runs {
    fn new() -> Result<Runs> { unsafe { (mf()?.begin)(MF_VERSION, MFSTARTUP_LITE).ok()? }; Ok(Runs(())) }
}
impl Drop for Runs { fn drop(&mut self) { if let Ok(m) = mf() { let _ = unsafe { (m.end)() }; } } }

/// The chip that draws, for whoever wants to open it a second time.
pub struct Adapter(pub IDXGIAdapter);
// These belong to no thread.
unsafe impl Send for Adapter {}

/// The chip once more, for the decoders alone. What they leave behind in it (8 MB, and nothing brings that back) goes with it, while the one that
/// draws has to stay for the picture on the screen.
#[derive(Clone)]
pub struct Lab(Arc<Inside>);
struct Inside { shared: bool, manager: IMFDXGIDeviceManager, dev: ID3D11Device, ctx: ID3D11DeviceContext, rooms: Mutex<(u64, Vec<Arc<Room>>)>, _runs: Runs }
/// A picture that both see: written by the decoders' side, read by the one that draws.
pub struct Room { tex: ID3D11Texture2D, done: Owned<HANDLE>, pub handle: HANDLE, used: AtomicU64 }
// The device is protected against more than one thread, and textures belong to none.
unsafe impl Send for Inside {}
unsafe impl Sync for Inside {}
unsafe impl Send for Room {}
unsafe impl Sync for Room {}

impl Lab {
    pub fn open(on: &Adapter) -> Result<Lab> {
        let runs = Runs::new()?;
        let shared = unsafe { on.0.GetDesc()? }.DedicatedVideoMemory < 512 << 20;
        let (mut dev, mut ctx, mut token) = (None, None, 0);
        let how = D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS;
        unsafe { D3D11CreateDevice(&on.0, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(), how, Some(&[D3D_FEATURE_LEVEL_11_0]), D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx))? };
        let (dev, ctx): (ID3D11Device, ID3D11DeviceContext) = (dev.ok_or(E_FAIL)?, ctx.ok_or(E_FAIL)?);
        let _ = unsafe { ctx.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true) };
        let make = mf()?.manager;
        let manager: IMFDXGIDeviceManager = new(|p| unsafe { make(&mut token, p) })?;
        unsafe { manager.ResetDevice(&dev, token)? };
        Ok(Lab(Arc::new(Inside { shared, manager, dev, ctx, rooms: Mutex::new((0, Vec::new())), _runs: runs })))
    }
    /// Copies a picture out of what belongs to the decoder, into a room that nobody looks at any more.
    fn copy(&self, from: &ID3D11Texture2D, layer: u32) -> Result<Arc<Room>> {
        unsafe {
            let (mut d, mut own) = (D3D11_TEXTURE2D_DESC::default(), D3D11_TEXTURE2D_DESC::default());
            from.GetDesc(&mut d);
            let room = {
                let mut all = self.0.rooms.lock().unwrap_or_else(|e| e.into_inner());
                all.0 += 1;
                // Of those that are free the one that was free the longest: the chip may still be drawing with the last.
                let free: Vec<_> = all.1.iter().filter(|r| Arc::strong_count(r) == 1 && { r.tex.GetDesc(&mut own); (own.Format, own.Width, own.Height) == (d.Format, d.Width, d.Height) }).cloned().collect();
                let room = match free.iter().min_by_key(|r| r.used.load(SeqCst)) {
                    Some(r) if free.len() > 1 => r.clone(),
                    _ => {
                        let desc = D3D11_TEXTURE2D_DESC { MipLevels: 1, ArraySize: 1, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32, CPUAccessFlags: 0, MiscFlags: D3D11_RESOURCE_MISC_SHARED.0 as u32, ..d };
                        let mut tex = None;
                        self.0.dev.CreateTexture2D(&desc, None, Some(&mut tex))?;
                        let tex: ID3D11Texture2D = tex.ok_or(E_FAIL)?;
                        let r = Arc::new(Room { handle: tex.cast::<IDXGIResource>()?.GetSharedHandle()?, tex, done: Owned::new(CreateEventW(None, false, false, None)?), used: AtomicU64::new(0) });
                        all.1.push(r.clone());
                        r
                    }
                };
                room.used.store(all.0, SeqCst);
                room
            };
            self.0.ctx.CopySubresourceRegion(&room.tex, 0, 0, 0, 0, from, layer, None);
            // The other side does not know when it is finished, so it only gets what is.
            self.0.dev.cast::<IDXGIDevice2>()?.EnqueueSetEvent(*room.done)?;
            if WaitForSingleObject(*room.done, 2000) != WAIT_OBJECT_0 { return Err(windows::core::Error::new(E_FAIL, "the chip does not answer")); }
            Ok(room)
        }
    }
    /// What the opening of a film has left behind.
    pub fn tidy(&self) { if let Ok(d) = self.0.dev.cast::<IDXGIDevice3>() { unsafe { d.Trim() }; } }
}
impl Drop for Inside { fn drop(&mut self) { unsafe { self.ctx.ClearState(); self.ctx.Flush(); } } }

// ---------- the file ----------
/// The file as Media Foundation reads it. Opened by us, because it would lock it: the user could neither delete nor rename the film.
#[implement(IStream)]
struct Bytes { file: File, at: Mutex<u64> }
impl ISequentialStream_Impl for Bytes_Impl {
    fn Read(&self, to: *mut c_void, n: u32, read: *mut u32) -> HRESULT {
        let mut at = self.at.lock().unwrap_or_else(|e| e.into_inner());
        let room = if n == 0 { &mut [][..] } else { unsafe { std::slice::from_raw_parts_mut(to.cast::<u8>(), n as usize) } };
        let mut done = 0;
        while done < room.len() {
            match self.file.seek_read(&mut room[done..], *at) {
                Ok(0) => break,
                Ok(k) => { done += k; *at += k as u64; }
                Err(_) => return E_FAIL,
            }
        }
        if !read.is_null() { unsafe { *read = done as u32 }; }
        if done == room.len() { S_OK } else { S_FALSE }
    }
    fn Write(&self, _: *const c_void, _: u32, _: *mut u32) -> HRESULT { E_NOTIMPL }
}
impl IStream_Impl for Bytes_Impl {
    fn Seek(&self, by: i64, from: STREAM_SEEK, now: *mut u64) -> Result<()> {
        let mut at = self.at.lock().unwrap_or_else(|e| e.into_inner());
        let start = match from { STREAM_SEEK_SET => 0, STREAM_SEEK_CUR => *at, _ => self.file.metadata().map_err(|_| E_FAIL)?.len() };
        *at = start.checked_add_signed(by).ok_or(E_FAIL)?;
        if !now.is_null() { unsafe { *now = *at }; }
        Ok(())
    }
    fn Stat(&self, to: *mut STATSTG, _: &STATFLAG) -> Result<()> {
        let size = self.file.metadata().map_err(|_| E_FAIL)?.len();
        unsafe { to.write(STATSTG { r#type: STGTY_STREAM.0 as u32, cbSize: size, ..Default::default() }) };
        Ok(())
    }
    fn SetSize(&self, _: u64) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn CopyTo(&self, _: Ref<IStream>, _: u64, _: *mut u64, _: *mut u64) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn Commit(&self, _: &STGC) -> Result<()> { Ok(()) }
    fn Revert(&self) -> Result<()> { Ok(()) }
    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn Clone(&self) -> Result<IStream> { Err(E_NOTIMPL.into()) }
}

// ---------- the reader ----------
const FILM: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

/// `any`: also with a detour over a converter, for what no decoder hands out as we want it.
fn reader(path: &Path, lab: Option<&Lab>, any: bool) -> Result<IMFSourceReader> {
    let m = mf()?;
    unsafe {
        let file = File::open(path).map_err(|e| windows::core::Error::new(E_FAIL, e.to_string()))?;
        let stream: IStream = Bytes { file, at: Mutex::new(0) }.into();
        let bytes: IMFByteStream = new(|p| (m.bytes)(stream.as_raw(), p))?;
        // Some kinds of file are only known by their name.
        if let Ok(a) = bytes.cast::<IMFAttributes>() { let _ = a.SetString(&MF_BYTESTREAM_ORIGIN_NAME, &HSTRING::from(path)); }
        let how: IMFAttributes = new(|p| (m.attributes)(p, 5))?;
        how.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
        if let Some(l) = lab {
            how.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &l.0.manager)?;
            // No pictures in store: a third less memory, and they come in the right order all the same. Without a chip the last ones would be missing.
            how.SetUINT32(&MF_LOW_LATENCY, 1)?;
        }
        if any { how.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?; }
        let r: IMFSourceReader = new(|p| (m.reader)(bytes.as_raw(), how.as_raw(), p))?;
        r.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        r.SetStreamSelection(FILM, true)?;
        let mut done = Err(E_FAIL.into());
        // First as it is in the film: with ten bits when it has them.
        for kind in [MFVideoFormat_NV12, MFVideoFormat_P010] {
            let t: IMFMediaType = new(|p| (m.kind)(p))?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            t.SetGUID(&MF_MT_SUBTYPE, &kind)?;
            done = r.SetCurrentMediaType(FILM, None, &t);
            if done.is_ok() { break; }
        }
        done.map(|_| r)
    }
}

/// Two numbers in one attribute.
fn pair(t: &IMFMediaType, key: &GUID) -> Option<(u32, u32)> { unsafe { t.GetUINT64(key) }.ok().map(|v| ((v >> 32) as u32, v as u32)) }

fn describe(r: &IMFSourceReader, length: Option<f64>) -> Result<(Info, (u32, u32), bool)> {
    unsafe {
        let (now, own) = (r.GetCurrentMediaType(FILM)?, r.GetNativeMediaType(FILM, 0)?);
        // The decoder says it, or the file, or nobody.
        let said = |key: &GUID| now.GetUINT32(key).or_else(|_| own.GetUINT32(key)).ok().filter(|v| *v != 0);
        let whole = pair(&now, &MF_MT_FRAME_SIZE).ok_or(E_FAIL)?;
        let mut part = [0.0, 0.0, whole.0 as f64, whole.1 as f64];
        let mut area = [0u8; size_of::<MFVideoArea>()];
        if [&now, &own].iter().any(|t| t.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, &mut area, None).is_ok()) {
            let a: MFVideoArea = std::ptr::read_unaligned(area.as_ptr().cast());
            let (x, y) = (a.OffsetX.value as f64 + a.OffsetX.fract as f64 / 65536.0, a.OffsetY.value as f64 + a.OffsetY.fract as f64 / 65536.0);
            if a.Area.cx > 0 && a.Area.cy > 0 && x + a.Area.cx as f64 <= part[2] && y + a.Area.cy as f64 <= part[3] { part = [x, y, x + a.Area.cx as f64, y + a.Area.cy as f64]; }
        }
        let wide = pair(&now, &MF_MT_PIXEL_ASPECT_RATIO).or_else(|| pair(&own, &MF_MT_PIXEL_ASPECT_RATIO)).filter(|p| p.0 > 0 && p.1 > 0).map_or(1.0, |p| p.0 as f64 / p.1 as f64);
        let turns = own.GetUINT32(&MF_MT_VIDEO_ROTATION).unwrap_or(0) / 90 % 4;
        let (sw, sh) = ((part[2] - part[0]) * wide, part[3] - part[1]);
        let deep = now.GetGUID(&MF_MT_SUBTYPE)? == MFVideoFormat_P010;
        let (colour, gamut) = colours(said(&MF_MT_YUV_MATRIX), said(&MF_MT_VIDEO_NOMINAL_RANGE), said(&MF_MT_VIDEO_PRIMARIES), said(&MF_MT_TRANSFER_FUNCTION), sh < 720.0, deep);
        let soft = length.is_some_and(|l| l > SOFT && l < 1e6);
        Ok((Info { size: if turns % 2 == 1 { (sh, sw) } else { (sw, sh) }, part, turns, colour: Some(colour), gamut, length, soft }, whole, deep))
    }
}

/// How numbers of the film become red, green and blue. Who says nothing means the old television when it is small, and the new one otherwise:
/// the browser takes it like that too.
fn colours(matrix: Option<u32>, range: Option<u32>, primaries: Option<u32>, curve: Option<u32>, small: bool, deep: bool) -> ([[f32; 4]; 3], [[f32; 4]; 3]) {
    let is = |v: Option<u32>, k: i32| v == Some(k as u32);
    // Some decoders only name the primaries, and take those of the new one when the film does not say.
    let older = [MFVideoPrimaries_SMPTE170M, MFVideoPrimaries_BT470_2_SysBG, MFVideoPrimaries_BT470_2_SysM].iter().any(|p| is(primaries, p.0));
    let old = is(matrix, MFVideoTransferMatrix_BT601.0) || (matrix.is_none() && (small || older));
    let new = is(matrix, MFVideoTransferMatrix_BT2020_10.0) || is(matrix, MFVideoTransferMatrix_BT2020_12.0);
    let (kr, kb) = if new { (0.2627, 0.0593) } else if old { (0.299, 0.114) } else { (0.2126, 0.0722) };
    let kg = 1.0 - kr - kb;
    // Of the largest number of a texture, how much are the smallest and the largest light, and how far colour goes to each side of its middle.
    let (top, k) = if deep { (65535.0, 64.0 * 4.0) } else { (255.0, 1.0) };
    let full = is(range, MFNominalRange_0_255.0);
    let (black, light, colour) = if full { (0.0, if deep { 1023.0 * 64.0 } else { 255.0 }, if deep { 1023.0 * 64.0 } else { 255.0 }) } else { (16.0 * k, 219.0 * k, 224.0 * k) };
    let (y, y0, c, c0) = (top / light, -black / light, top / colour, -128.0 * k / colour);
    let (rv, bu) = (2.0 * (1.0 - kr), 2.0 * (1.0 - kb));
    let (gu, gv) = (-bu * kb / kg, -rv * kr / kg);
    let row = |u: f64, v: f64| [y, u * c, v * c, y0 + (u + v) * c0].map(|n| n as f32);
    let rows = [row(0.0, rv), row(gu, gv), row(bu, 0.0)];
    // The curve: 2 for PQ, 3 for HLG, else like that of our own colours.
    let how = if is(curve, MFVideoTransFunc_2084.0) { 2.0 } else if is(curve, MFVideoTransFunc_HLG.0) { 3.0 } else { 1.0 };
    // Between the primaries of older films and ours the browser makes no difference. Those of the newest are much further apart.
    let wide = is(primaries, MFVideoPrimaries_BT2020.0) || (primaries.is_none() && new);
    if !wide && how < 2.0 { return (rows, [[0.0; 4]; 3]); }
    let gamut = if wide { [[1.6605, -0.5876, -0.0728], [-0.1246, 1.1329, -0.0083], [-0.0182, -0.1006, 1.1187f64]] } else { [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] };
    (rows, gamut.map(|r| [r[0] as f32, r[1] as f32, r[2] as f32, how]))
}

/// The bytes of a picture that a decoder without the chip has made, without gaps.
fn plain(sample: &IMFSample, kind: &IMFMediaType, (w, h): (u32, u32), deep: bool) -> Result<Cells> {
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer()?;
        let line = w as usize * if deep { 2 } else { 1 };
        let (rows, colour) = (h as usize, h.div_ceil(2) as usize);
        let mut bytes = Vec::with_capacity(line * (rows + colour));
        let mut copy = |from: *const u8, pitch: isize| for y in 0..rows + colour { bytes.extend_from_slice(std::slice::from_raw_parts(from.offset(y as isize * pitch), line)); };
        if let Ok(b) = buffer.cast::<IMF2DBuffer>() {
            let (mut from, mut pitch) = (std::ptr::null_mut(), 0);
            b.Lock2D(&mut from, &mut pitch)?;
            let all = b.GetContiguousLength().is_ok_and(|n| n as usize >= line * (rows + colour)) && pitch.unsigned_abs() as usize >= line;
            if all { copy(from, pitch as isize); }
            b.Unlock2D()?;
            if !all { return Err(E_FAIL.into()); }
        } else {
            let (mut from, mut n) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut from, None, Some(&mut n))?;
            let pitch = kind.GetUINT32(&MF_MT_DEFAULT_STRIDE).map_or(line, |p| p as i32 as usize);
            let all = pitch >= line && n as usize >= pitch * (rows + colour - 1) + line;
            if all { copy(from, pitch as isize); }
            buffer.Unlock()?;
            if !all { return Err(E_FAIL.into()); }
        }
        Ok(Cells::Plain { w, h, deep, bytes })
    }
}
fn cells(sample: &IMFSample, kind: &IMFMediaType, whole: (u32, u32), deep: bool, lab: Option<&Lab>) -> Result<Cells> {
    unsafe {
        let (Some(lab), Ok(b)) = (lab, sample.GetBufferByIndex(0).and_then(|b| b.cast::<IMFDXGIBuffer>())) else { return plain(sample, kind, whole, deep) };
        let mut room = std::ptr::null_mut();
        b.GetResource(&ID3D11Texture2D::IID, &mut room)?;
        if room.is_null() { return Err(E_FAIL.into()); }
        Ok(Cells::Chip(lab.copy(&ID3D11Texture2D::from_raw(room), b.GetSubresourceIndex()?)?))
    }
}

struct Com;
impl Com { fn new() -> Com { let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }; Com } }
impl Drop for Com { fn drop(&mut self) { unsafe { CoUninitialize() } } }

/// Hands over one picture after the other until nobody takes them any more.
pub fn play(path: &Path, from: f64, lab: Option<&Lab>, to: &Feed) -> std::result::Result<(), String> {
    let _com = Com::new();
    let _runs = Runs::new().map_err(|e| e.message())?;
    run(path, from, lab, to).map_err(|e| format!("{e}"))
}
fn run(path: &Path, from: f64, lab: Option<&Lab>, to: &Feed) -> Result<()> {
    unsafe {
        let r = reader(path, lab, false).or_else(|e| reader(path, lab, true).map_err(|_| e))?;
        let length = r.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION).ok().and_then(|v| u64::try_from(&v).ok()).map(|n| n as f64 / 1e7).filter(|l| *l > 0.0);
        let (mut info, mut whole, mut deep) = describe(&r, length)?;
        // Those that wait lie in the memory of the chip. Where that is ours, or they are large, there are only a few.
        let many = lab.is_some_and(|l| !l.0.shared) && whole.0 * whole.1 <= 1920 * 1088;
        if many { to.room(10, 6) } else { to.room(3, 2) }
        if !to.send(Step::Is(info)) { return Ok(()); }
        // Where the round begins that is played now. A long film has only one: whoever draws goes over into the next.
        let (mut base, mut start) = (0.0, from.max(0.0));
        if let Some(l) = length { if info.soft { start = start.min((l - 0.2).max(0.0)); } else { base = (start / l).floor() * l; } }
        // Wanted are the picture of `start` and all after it; the reader begins at a full picture some time before.
        let (mut held, mut any, mut end) = (None::<Shot>, false, 0.0f64);
        if start > base { r.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(((start - base) * 1e7) as i64))?; }
        loop {
            let (mut flags, mut at, mut sample) = (0u32, 0i64, None);
            r.ReadSample(FILM, 0, None, Some(&mut flags), Some(&mut at), Some(&mut sample))?;
            if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 { return Err(windows::core::Error::new(E_FAIL, "the film is damaged")); }
            if flags & (MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 | MF_SOURCE_READERF_NATIVEMEDIATYPECHANGED.0) as u32 != 0 {
                (info, whole, deep) = describe(&r, length)?;
                if !to.send(Step::Is(info)) { return Ok(()); }
            }
            if let Some(s) = sample {
                let shot = Shot { at: base + at as f64 / 1e7, cells: cells(&s, &r.GetCurrentMediaType(FILM)?, whole, deep, lab)? };
                any = true;
                end = at as f64 / 1e7 + s.GetSampleDuration().unwrap_or(0) as f64 / 1e7;
                if shot.at <= start { held = Some(shot); } else {
                    for s in [held.take(), Some(shot)].into_iter().flatten() { if !to.send(Step::Shot(s)) { return Ok(()); } }
                }
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                if let Some(s) = held.take() { if !to.send(Step::Shot(s)) { return Ok(()); } }
                if !any { return Err(windows::core::Error::new(E_FAIL, "there is no picture in it")); }
                if info.soft { to.send(Step::Over); return Ok(()); }
                base += length.unwrap_or(end).max(0.01);
                any = false;
                r.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(0i64))?;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgb(m: &[[f32; 4]; 3], y: f32, u: f32, v: f32) -> [i32; 3] { m.map(|r| ((r[0] * y + r[1] * u + r[2] * v + r[3]) * 255.0).round().clamp(0.0, 255.0) as i32) }

    #[test]
    fn light_and_colour_become_red_green_and_blue() {
        let t = |m: i32| Some(m as u32);
        let hd = colours(t(MFVideoTransferMatrix_BT709.0), None, t(MFVideoPrimaries_BT709.0), None, true, false);
        assert_eq!(hd.1, [[0.0; 4]; 3], "the colours are ours already");
        let at = |y: f32, u: f32, v: f32| rgb(&hd.0, y / 255.0, u / 255.0, v / 255.0);
        assert_eq!([at(16.0, 128.0, 128.0), at(235.0, 128.0, 128.0)], [[0; 3], [255; 3]]);
        assert_eq!(at(63.0, 102.0, 240.0), [255, 1, 0], "red of 709");
        let sd = colours(None, None, None, None, true, false).0;
        assert_eq!(rgb(&sd, 81.0 / 255.0, 90.0 / 255.0, 240.0 / 255.0), [254, 0, 0], "red of 601");
        assert_eq!(colours(None, None, t(MFVideoPrimaries_SMPTE170M.0), None, false, false).0, sd, "a large film for the old television");
        assert_eq!(colours(None, None, t(MFVideoPrimaries_BT709.0), None, true, false).0, sd, "what the decoder says when nobody knows");
        let full = colours(t(MFVideoTransferMatrix_BT601.0), t(MFNominalRange_0_255.0), None, None, false, false).0;
        assert_eq!(rgb(&full, 1.0, 128.0 / 255.0, 128.0 / 255.0), [255; 3]);
        let deep = colours(t(MFVideoTransferMatrix_BT709.0), None, None, None, false, true).0;
        let ten = |n: f32| n * 64.0 / 65535.0;
        assert_eq!([rgb(&deep, ten(64.0), ten(512.0), ten(512.0)), rgb(&deep, ten(940.0), ten(512.0), ten(512.0))], [[0; 3], [255; 3]]);
    }
}
