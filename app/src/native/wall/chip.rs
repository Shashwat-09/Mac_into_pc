//! The graphics chip: opened with little memory, the shaders of a scene, and its layers at one size.
//!
//! The light is dear and moves slowly. So it is drawn for a key picture every third of a second, one strip of it with each picture on the
//! screen, and the screen fades from key to key. That makes it ten times cheaper and nobody can tell.
//! Where the chip has no memory of its own each layer costs main memory. So there are two key pictures and not three: every strip has
//! keys at times of its own, a tenth of the step after the strip above, and just when its older key is no longer seen the next one is
//! drawn in its place. The times are fixed (multiples of the step), so a second always gives the same picture, however one came there.
use super::{film::{Adapter, Room}, flow::tide, reel::{Cells, Info}, scenes::Scene};
use crate::state::log;
use std::{mem::size_of, sync::{Arc, OnceLock}};
#[cfg(test)]
use std::sync::atomic::Ordering::SeqCst;
use windows::core::{s, Interface, Result, PCSTR};
use windows::Win32::Foundation::{E_FAIL, HMODULE, HWND, POINT, RECT};
use windows::Win32::Graphics::Direct3D::{Fxc::{D3DCompile, D3DCOMPILE_OPTIMIZATION_LEVEL1}, ID3DBlob, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST, D3D_DRIVER_TYPE_UNKNOWN, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0, D3D11_SRV_DIMENSION_TEXTURE2D};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::{Common::*, *};
use windows::Win32::Graphics::{Dwm::DwmFlush, Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY}};

/// Seconds between two key pictures, and in how many strips each is drawn: one with each picture at 30 a second.
const KEY: f64 = 1.0 / 3.0;
const STRIPS: usize = 10;
/// Rows around a strip that its tidy pass looks at.
const EDGE: u32 = 3;
/// Pixels: on larger screens the picture is enlarged a little. The second is for a chip that takes its memory from ours: there every
/// layer counts, and at 1.3 million it still looks the same from where one sits.
const MOST: [f64; 2] = [1.9e6, 1.3e6];
/// The coarse look that tells which rows have land, and how many of its rows are added above and below to be sure.
const COARSE: u32 = 8;
const SPARE: u32 = 3;
/// Pixels of the land that are worked out at once. More, and the whole desktop would stand still for a moment.
const BIT: u32 = 90_000;

// ---------- shaders ----------
/// What the compiler made of one scene. Small, so it is kept while the chip is given back.
pub struct Code { geo: Option<Vec<u8>>, light: Vec<u8>, tidy: Vec<u8>, last: Vec<u8> }

fn translate(text: &str, name: &str, entry: PCSTR, kind: PCSTR) -> std::result::Result<Vec<u8>, String> {
    unsafe {
        let (mut code, mut said) = (None::<ID3DBlob>, None::<ID3DBlob>);
        let done = D3DCompile(text.as_ptr().cast(), text.len(), PCSTR::null(), None, None, entry, kind, D3DCOMPILE_OPTIMIZATION_LEVEL1, 0, &mut code, Some(&mut said));
        let bytes = |b: &ID3DBlob| std::slice::from_raw_parts(b.GetBufferPointer().cast::<u8>(), b.GetBufferSize()).to_vec();
        match (done, code) {
            (Ok(()), Some(c)) => Ok(bytes(&c)),
            (e, _) => Err(format!("{name} {:?} {}", e.err(), said.map(|s| String::from_utf8_lossy(&bytes(&s)).into_owned()).unwrap_or_default())),
        }
    }
}
/// The two that every chip needs, translated once; some ms.
fn plain() -> Result<&'static [Vec<u8>; 2]> {
    static CODE: OnceLock<Option<[Vec<u8>; 2]>> = OnceLock::new();
    let text = include_str!("plain.hlsl");
    some(CODE.get_or_init(|| Some([translate(text, "plain", s!("whole"), s!("vs_5_0")).ok()?, translate(text, "plain", s!("plain"), s!("ps_5_0")).ok()?])).as_ref())
}

/// Slow, half a second and more: never on a thread that somebody waits for.
pub fn compile(scene: &Scene) -> std::result::Result<Code, String> {
    let text = format!("#define STRIPS {STRIPS}\n{}\n{}\n{}", include_str!("head.hlsl"), scene.code, include_str!("tail.hlsl"));
    let ps = |entry| translate(&text, scene.id, entry, s!("ps_5_0"));
    Ok(Code {
        geo: scene.land.then(|| ps(s!("geo_pass"))).transpose()?,
        light: ps(s!("light_pass"))?, tidy: ps(s!("tidy_pass"))?, last: ps(s!("last_pass"))?,
    })
}

fn film_code() -> Result<&'static [u8]> {
    static CODE: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    CODE.get_or_init(|| translate(include_str!("film.hlsl"), "film", s!("film"), s!("ps_5_0")).map_err(|e| log(&e)).ok()).as_deref().ok_or_else(|| E_FAIL.into())
}

/// Points along an edge of the cube with the colours of the screen.
const CUBE: u32 = 33;

/// `U` in head.hlsl.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Told {
    size: [f32; 2], t: f32, dark: f32, hour: f32, first: f32, zoom: f32, raw: f32, land: [f32; 2], layer: [f32; 2], keys: [f32; 12], cube: f32, rest: [f32; 3],
    // From here on in film.hlsl.
    across: [f32; 4], down: [f32; 4], limit: [f32; 4], colour: [[f32; 4]; 3], gamut: [[f32; 4]; 3], ready: f32, more: [f32; 3],
}

// ---------- the chip ----------
/// Plays a chip that is gone.
#[cfg(test)]
pub static LOST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub struct Chip {
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    maker: IDXGIFactory2,
    told: ID3D11Buffer,
    soft: ID3D11SamplerState,
    cut: ID3D11RasterizerState,
    over: ID3D11BlendState,
    whole: ID3D11VertexShader,
    plain: ID3D11PixelShader,
    film: Option<ID3D11PixelShader>,
    adapter: IDXGIAdapter,
    /// The colours of the screen. Only for what goes there: the pictures for others stay as they are.
    cube: Option<ID3D11ShaderResourceView>,
    colours: Option<Vec<u8>>,
    done: ID3D11Query,
    waits: bool,
    /// No chip at all: Windows does its work with the processor. Good for a picture that stands still, and for nothing else.
    pub weak: bool,
    /// It has no memory of its own.
    shared: bool,
    id: (i32, u32),
    pub name: String,
}

/// One picture of a film: light and colour, or all in one. `of`: it lies in a room of the decoders, which they do not touch as long as this is here.
pub struct Plate { rooms: Vec<ID3D11Texture2D>, see: [Option<ID3D11ShaderResourceView>; 2], w: u32, h: u32, format: DXGI_FORMAT, handle: isize, of: Option<Arc<Room>> }
/// Those that a film has used so far, and which of them is seen.
#[derive(Default)]
pub struct Plates { all: Vec<Plate>, now: usize }
impl Plates { pub fn now(&self) -> Option<&Plate> { self.all.get(self.now) } }

pub struct Layer { room: ID3D11Texture2D, to: ID3D11RenderTargetView, from: ID3D11ShaderResourceView, pub w: u32, pub h: u32 }

/// The cube as the chip reads it.
fn cube(dev: &ID3D11Device, rgba: &[u8]) -> Result<ID3D11ShaderResourceView> {
    if rgba.len() != (CUBE * CUBE * CUBE * 4) as usize { return Err(E_FAIL.into()); }
    let desc = D3D11_TEXTURE3D_DESC { Width: CUBE, Height: CUBE, Depth: CUBE, MipLevels: 1, Format: DXGI_FORMAT_R8G8B8A8_UNORM, Usage: D3D11_USAGE_IMMUTABLE, BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32, ..Default::default() };
    let data = D3D11_SUBRESOURCE_DATA { pSysMem: rgba.as_ptr().cast(), SysMemPitch: CUBE * 4, SysMemSlicePitch: CUBE * CUBE * 4 };
    let (mut room, mut from) = (None, None);
    unsafe {
        dev.CreateTexture3D(&desc, Some(&data), Some(&mut room))?;
        dev.CreateShaderResourceView(&some(room)?, None, Some(&mut from))?;
    }
    some(from)
}

fn some<T>(v: Option<T>) -> Result<T> { v.ok_or_else(|| E_FAIL.into()) }

impl Chip {
    /// The chip that saves power, if it drives the main screen. Where that hangs on the other one, a picture of the first would have to be
    /// carried across through main memory (three more pictures there), and the other one is awake anyway.
    pub fn open() -> Result<Chip> {
        #[cfg(test)]
        if LOST.load(SeqCst) { return Err(E_FAIL.into()); }
        #[cfg(test)]
        if let Ok(name) = std::env::var("WALL_CHIP") { return Chip::named(&name); }
        Chip::with(Some(&Chip::right_one()?))
    }
    pub fn weak() -> Result<Chip> { Chip::with(None) }
    /// False after the main screen has moved to the other chip.
    pub fn is_right(&self) -> bool {
        Chip::right_one().and_then(|c| unsafe { c.GetDesc1() }).is_ok_and(|d| (d.AdapterLuid.HighPart, d.AdapterLuid.LowPart) == self.id)
    }
    fn right_one() -> Result<IDXGIAdapter1> {
        unsafe {
            let maker: IDXGIFactory6 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
            let main = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
            let real = |a: &IDXGIAdapter1| a.GetDesc1().is_ok_and(|d| d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0);
            let chips: Vec<IDXGIAdapter1> = (0..8).map_while(|i| maker.EnumAdapterByGpuPreference(i, DXGI_GPU_PREFERENCE_MINIMUM_POWER).ok()).filter(real).collect();
            let drives = |a: &&IDXGIAdapter1| (0..16).map_while(|i| a.EnumOutputs(i).ok()).any(|o| o.GetDesc().is_ok_and(|d| d.Monitor == main));
            some(chips.iter().find(drives).or(chips.first()).cloned())
        }
    }

    /// By a part of its name.
    #[cfg(test)]
    fn named(part: &str) -> Result<Chip> {
        unsafe {
            let maker: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
            let is = |a: &IDXGIAdapter1| a.GetDesc1().is_ok_and(|d| String::from_utf16_lossy(&d.Description).contains(part));
            let chip = some((0..8).map_while(|i| maker.EnumAdapters1(i).ok()).find(is))?;
            Chip::with(Some(&chip))
        }
    }

    fn with(chip: Option<&IDXGIAdapter1>) -> Result<Chip> {
        unsafe {
            let (mut dev, mut ctx) = (None, None);
            // Only the thread that opened it uses it, and it needs no helpers.
            let how = D3D11_CREATE_DEVICE_SINGLETHREADED | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS;
            let kind = if chip.is_some() { D3D_DRIVER_TYPE_UNKNOWN } else { D3D_DRIVER_TYPE_WARP };
            let one = chip.map(|c| c.cast::<IDXGIAdapter>()).transpose()?;
            D3D11CreateDevice(one.as_ref(), kind, HMODULE::default(), how, Some(&[D3D_FEATURE_LEVEL_11_0]), D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx))?;
            let (dev, ctx) = (some(dev)?, some(ctx)?);
            let about_it = dev.cast::<IDXGIDevice1>()?;
            about_it.SetMaximumFrameLatency(1)?;
            let adapter = about_it.GetAdapter()?;
            let (mut told, mut soft, mut cut, mut over, mut done) = (None, None, None, None, None);
            let desc = D3D11_BUFFER_DESC { ByteWidth: size_of::<Told>() as u32, Usage: D3D11_USAGE_DYNAMIC, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32, ..Default::default() };
            dev.CreateBuffer(&desc, None, Some(&mut told))?;
            let clamp = D3D11_TEXTURE_ADDRESS_CLAMP;
            dev.CreateSamplerState(&D3D11_SAMPLER_DESC { Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR, AddressU: clamp, AddressV: clamp, AddressW: clamp, ComparisonFunc: D3D11_COMPARISON_NEVER, ..Default::default() }, Some(&mut soft))?;
            dev.CreateRasterizerState(&D3D11_RASTERIZER_DESC { FillMode: D3D11_FILL_SOLID, CullMode: D3D11_CULL_NONE, ScissorEnable: true.into(), DepthClipEnable: true.into(), ..Default::default() }, Some(&mut cut))?;
            let mut blend = D3D11_BLEND_DESC::default();
            blend.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(), SrcBlend: D3D11_BLEND_SRC_ALPHA, DestBlend: D3D11_BLEND_INV_SRC_ALPHA, BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ZERO, DestBlendAlpha: D3D11_BLEND_ONE, BlendOpAlpha: D3D11_BLEND_OP_ADD, RenderTargetWriteMask: 7,
            };
            dev.CreateBlendState(&blend, Some(&mut over))?;
            dev.CreateQuery(&D3D11_QUERY_DESC { Query: D3D11_QUERY_EVENT, MiscFlags: 0 }, Some(&mut done))?;
            let mut about = D3D11_FEATURE_DATA_D3D11_OPTIONS2::default();
            let _ = dev.CheckFeatureSupport(D3D11_FEATURE_D3D11_OPTIONS2, (&raw mut about).cast(), size_of_val(&about) as u32);
            let desc = adapter.GetDesc()?;
            let name = String::from_utf16_lossy(&desc.Description).trim_end_matches('\0').to_string();
            let (mut whole, mut picture, [vs, ps]) = (None, None, plain()?);
            dev.CreateVertexShader(vs, None, Some(&mut whole))?;
            dev.CreatePixelShader(ps, None, Some(&mut picture))?;
            let mut chip = Chip { film: None, adapter: adapter.clone(), cube: None, colours: None, dev, ctx, maker: adapter.GetParent()?, whole: some(whole)?, plain: some(picture)?, weak: chip.is_none(), told: some(told)?, soft: some(soft)?, cut: some(cut)?, over: some(over)?, done: some(done)?, waits: false, shared: about.UnifiedMemoryArchitecture.as_bool(), id: (desc.AdapterLuid.HighPart, desc.AdapterLuid.LowPart), name };
            chip.ready();
            chip.recolour();
            Ok(chip)
        }
    }

    /// Takes over what the profile of the screen makes of all colours; the page got that from the browser. True: it is another one than before.
    pub fn recolour(&mut self) -> bool {
        let new = vt_draw::screen::cube(CUBE as usize);
        if new == self.colours { return false; }
        self.cube = new.as_ref().and_then(|c| cube(&self.dev, c).ok());
        self.colours = new;
        true
    }

    /// What every pass needs.
    fn ready(&self) {
        unsafe {
            self.ctx.VSSetShader(&self.whole, None);
            self.ctx.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            self.ctx.PSSetConstantBuffers(0, Some(&[Some(self.told.clone())]));
            self.ctx.PSSetSamplers(0, Some(&[Some(self.soft.clone())]));
            self.ctx.RSSetState(&self.cut);
        }
    }
    /// It may have been lost while nobody drew.
    pub fn lives(&self) -> bool { unsafe { self.dev.GetDeviceRemovedReason() }.is_ok() }

    fn room(&self, format: DXGI_FORMAT, w: u32, h: u32) -> Result<Layer> {
        unsafe {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: w, Height: h, MipLevels: 1, ArraySize: 1, Format: format, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT, BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32, ..Default::default()
            };
            let (mut room, mut to, mut from) = (None, None, None);
            self.dev.CreateTexture2D(&desc, None, Some(&mut room))?;
            let room = some(room)?;
            self.dev.CreateRenderTargetView(&room, None, Some(&mut to))?;
            self.dev.CreateShaderResourceView(&room, None, Some(&mut from))?;
            Ok(Layer { room, to: some(to)?, from: some(from)?, w, h })
        }
    }

    /// Draws a picture on the screen.
    pub fn lay(&self, l: &Layer, on: &Screen) -> Result<()> {
        let told = Told { size: [on.w as f32, on.h as f32], t: 1.0, cube: self.edge(), ..Default::default() };
        self.pass(&self.plain, std::slice::from_ref(&on.to), (on.w, on.h), (0, on.h), &[Some(l.from.clone()), None, None, None, None, self.cube.clone()], &told)
    }
    /// 0: no cube.
    fn edge(&self) -> f32 { if self.cube.is_some() { CUBE as f32 } else { 0.0 } }
    /// Draws one that was on the screen already over what is there, `much` of it.
    pub fn lay_over(&self, l: &Layer, on: &Screen, much: f64) -> Result<()> {
        let told = Told { size: [on.w as f32, on.h as f32], t: much as f32, ..Default::default() };
        unsafe { self.ctx.OMSetBlendState(&self.over, None, u32::MAX) };
        let done = self.pass(&self.plain, std::slice::from_ref(&on.to), (on.w, on.h), (0, on.h), &[Some(l.from.clone())], &told);
        unsafe { self.ctx.OMSetBlendState(None, None, u32::MAX) };
        done
    }
    // ---------- films ----------
    /// For the decoders. None: they work with the processor.
    pub fn adapter(&self) -> Option<Adapter> { (!self.weak).then(|| Adapter(self.adapter.clone())) }
    /// The last film is gone.
    pub fn no_film(&mut self) { self.film = None; }
    /// Makes a picture the one that is seen.
    pub fn take_in(&self, into: &mut Plates, from: Cells) -> Result<()> {
        match from {
            Cells::Chip(room) => {
                for p in &mut into.all { p.of = None; }
                let handle = room.handle.0 as isize;
                into.now = match into.all.iter().position(|p| p.handle == handle) {
                    Some(i) => i,
                    None => {
                        let (mut tex, mut d) = (None::<ID3D11Texture2D>, D3D11_TEXTURE2D_DESC::default());
                        unsafe { self.dev.OpenSharedResource(room.handle, &mut tex)? };
                        let tex = some(tex)?;
                        unsafe { tex.GetDesc(&mut d) };
                        let (light, colour) = match d.Format { DXGI_FORMAT_P010 => (DXGI_FORMAT_R16_UNORM, DXGI_FORMAT_R16G16_UNORM), DXGI_FORMAT_NV12 => (DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_R8G8_UNORM), _ => return Err(E_FAIL.into()) };
                        into.all.push(Plate { see: [Some(self.look(&tex, light)?), Some(self.look(&tex, colour)?)], w: d.Width, h: d.Height, format: d.Format, rooms: vec![tex], handle, of: None });
                        into.all.len() - 1
                    }
                };
                into.all[into.now].of = Some(room);
            }
            Cells::Plain { w, h, deep, bytes } => {
                let (light, colour, n) = if deep { (DXGI_FORMAT_R16_UNORM, DXGI_FORMAT_R16G16_UNORM, 2) } else { (DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_R8G8_UNORM, 1) };
                let line = w * n;
                self.write(into, (w, h), &[(light, 1, line, &bytes), (colour, 2, line, &bytes[(line * h) as usize..])])?;
            }
            Cells::Rgba { w, h, bytes } => self.write(into, (w, h), &[(DXGI_FORMAT_R8G8B8A8_UNORM, 1, w * 4, &bytes)])?,
        }
        Ok(())
    }
    /// Pictures from our memory, always into the same plate. `parts`: format, smaller by, bytes in a row, and the bytes.
    fn write(&self, into: &mut Plates, (w, h): (u32, u32), parts: &[(DXGI_FORMAT, u32, u32, &[u8])]) -> Result<()> {
        if !into.now().is_some_and(|p| (p.format, p.w, p.h, p.rooms.len()) == (parts[0].0, w, h, parts.len())) {
            let (mut rooms, mut see) = (Vec::new(), [None, None]);
            for (i, (format, less, ..)) in parts.iter().enumerate() {
                let d = D3D11_TEXTURE2D_DESC { Width: w.div_ceil(*less), Height: h.div_ceil(*less), MipLevels: 1, ArraySize: 1, Format: *format, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32, ..Default::default() };
                let mut room = None;
                unsafe { self.dev.CreateTexture2D(&d, None, Some(&mut room))? };
                let room = some(room)?;
                see[i] = Some(self.look(&room, *format)?);
                rooms.push(room);
            }
            *into = Plates { all: vec![Plate { rooms, see, w, h, format: parts[0].0, handle: 0, of: None }], now: 0 };
        }
        for (room, (_, _, line, bytes)) in into.all[0].rooms.iter().zip(parts) { unsafe { self.ctx.UpdateSubresource(room, 0, None, bytes.as_ptr().cast(), *line, 0) }; }
        Ok(())
    }
    fn look(&self, room: &ID3D11Texture2D, format: DXGI_FORMAT) -> Result<ID3D11ShaderResourceView> {
        let d = D3D11_SHADER_RESOURCE_VIEW_DESC { Format: format, ViewDimension: D3D11_SRV_DIMENSION_TEXTURE2D, Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_SRV { MostDetailedMip: 0, MipLevels: 1 } } };
        let mut v = None;
        unsafe { self.dev.CreateShaderResourceView(room, Some(&d), Some(&mut v))? };
        some(v)
    }
    /// Draws one picture of a film, `much` of it, as large as it must be to fill the screen.
    pub fn project(&mut self, p: &Plate, i: &Info, on: &Screen, much: f64) -> Result<()> {
        if self.film.is_none() { self.film = Some(self.shader(film_code()?)?); }
        let Some(film) = &self.film else { return Ok(()) };
        // From the screen (0 to 1) to the part of the film that is seen, there turned back, and then to its place in the texture.
        let (w, h) = (on.w as f64, on.h as f64);
        let k = (w / i.size.0).max(h / i.size.1);
        let (sx, sy) = (w / (k * i.size.0), h / (k * i.size.1));
        let seen = |x: f64, y: f64| (0.5 + (x - 0.5) * sx, 0.5 + (y - 0.5) * sy);
        let turned = |(x, y): (f64, f64)| match i.turns { 1 => (y, 1.0 - x), 2 => (1.0 - x, 1.0 - y), 3 => (1.0 - y, x), _ => (x, y) };
        let (tw, th, [l, t, r, b]) = (p.w as f64, p.h as f64, i.part);
        let place = |x: f64, y: f64| { let (x, y) = turned(seen(x, y)); ((l + x * (r - l)) / tw, (t + y * (b - t)) / th) };
        let (o, x, y) = (place(0.0, 0.0), place(1.0, 0.0), place(0.0, 1.0));
        let told = Told {
            size: [on.w as f32, on.h as f32], t: much as f32, cube: self.edge(),
            across: [x.0 - o.0, y.0 - o.0, o.0, 0.0].map(|v| v as f32), down: [x.1 - o.1, y.1 - o.1, o.1, 0.0].map(|v| v as f32),
            limit: [(l + 0.5) / tw, (t + 0.5) / th, (r - 0.5) / tw, (b - 0.5) / th].map(|v| v as f32),
            colour: i.colour.unwrap_or_default(), gamut: i.gamut, ready: if i.colour.is_none() { 1.0 } else { 0.0 }, ..Default::default()
        };
        if much < 1.0 { unsafe { self.ctx.OMSetBlendState(&self.over, None, u32::MAX) }; }
        let done = self.pass(film, std::slice::from_ref(&on.to), (on.w, on.h), (0, on.h), &[p.see[0].clone(), p.see[1].clone(), None, None, None, self.cube.clone()], &told);
        unsafe { self.ctx.OMSetBlendState(None, None, u32::MAX) };
        done
    }

    /// A picture for `lay`, BGRA.
    pub fn hand_over(&self, bgra: &[u8], w: u32, h: u32) -> Result<Layer> {
        if bgra.len() < (w * h * 4) as usize { return Err(E_FAIL.into()); }
        let l = self.room(DXGI_FORMAT_B8G8R8A8_UNORM, w, h)?;
        unsafe { self.ctx.UpdateSubresource(&l.room, 0, None, bgra.as_ptr().cast(), w * 4, 0) };
        Ok(l)
    }

    fn shader(&self, code: &[u8]) -> Result<ID3D11PixelShader> {
        let mut s = None;
        unsafe { self.dev.CreatePixelShader(code, None, Some(&mut s))? };
        some(s)
    }

    /// Fills the rows from..to of a target.
    fn pass(&self, with: &ID3D11PixelShader, to: &[Option<ID3D11RenderTargetView>], (w, h): (u32, u32), (from, end): (u32, u32), see: &[Option<ID3D11ShaderResourceView>], told: &Told) -> Result<()> {
        unsafe {
            let mut at = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx.Map(&self.told, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut at))?;
            at.pData.cast::<Told>().write(*told);
            self.ctx.Unmap(&self.told, 0);
            self.ctx.OMSetRenderTargets(Some(to), None);
            self.ctx.PSSetShaderResources(0, Some(see));
            self.ctx.PSSetShader(with, None);
            self.ctx.RSSetViewports(Some(&[D3D11_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: w as f32, Height: h as f32, MinDepth: 0.0, MaxDepth: 1.0 }]));
            self.ctx.RSSetScissorRects(Some(&[RECT { left: 0, top: from as i32, right: w as i32, bottom: end as i32 }]));
            self.ctx.Draw(3, 0);
            self.ctx.PSSetShaderResources(0, Some(&[None, None, None, None, None, None])); // what was seen may be drawn into next
        }
        Ok(())
    }

    /// Sends off what was drawn and asks to be told when it is done.
    fn go(&mut self) {
        unsafe { self.ctx.End(&self.done); self.ctx.Flush(); }
        self.waits = true;
    }
    /// Is all of it done? An error: the chip is gone.
    pub fn free(&mut self) -> Result<bool> {
        if self.waits {
            let mut yes = windows::core::BOOL(0);
            unsafe {
                self.dev.GetDeviceRemovedReason()?;
                // S_FALSE counts as well done, so the answer tells.
                self.ctx.GetData(&self.done, Some((&raw mut yes).cast()), size_of::<windows::core::BOOL>() as u32, D3D11_ASYNC_GETDATA_DONOTFLUSH.0 as u32)?;
            }
            self.waits = !yes.as_bool();
        }
        Ok(!self.waits)
    }

    /// The pixels of a layer, a few rows at a time: what is read lies in main memory, and the driver keeps that room.
    pub fn read(&self, l: &Layer, bytes: usize) -> Result<Vec<u8>> {
        const ROWS: u32 = 64;
        unsafe {
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            l.room.GetDesc(&mut desc);
            (desc.Height, desc.Usage, desc.BindFlags, desc.CPUAccessFlags) = (ROWS.min(l.h), D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32);
            let mut copy = None;
            self.dev.CreateTexture2D(&desc, None, Some(&mut copy))?;
            let copy = some(copy)?;
            let row = l.w as usize * bytes;
            let mut out = Vec::with_capacity(row * l.h as usize);
            for y in (0..l.h).step_by(ROWS as usize) {
                let end = (y + ROWS).min(l.h);
                self.ctx.CopySubresourceRegion(&copy, 0, 0, 0, 0, &l.room, 0, Some(&D3D11_BOX { left: 0, top: y, front: 0, right: l.w, bottom: end, back: 1 }));
                let mut at = D3D11_MAPPED_SUBRESOURCE::default();
                self.ctx.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut at))?;
                for i in 0..(end - y) as usize { out.extend_from_slice(std::slice::from_raw_parts(at.pData.cast::<u8>().add(i * at.RowPitch as usize), row)); }
                self.ctx.Unmap(&copy, 0);
            }
            Ok(out)
        }
    }
}
impl Drop for Chip { fn drop(&mut self) { self.settle(); } }
impl Chip {
    /// Waits until all is drawn, half a second at most.
    fn finish(&mut self) {
        self.go();
        for _ in 0..500 {
            if self.free().unwrap_or(true) { break; }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    /// Gives back what was dropped, and what the driver keeps for later. What the chip still works on would go when it likes, and that may be never: so it is waited for.
    pub fn settle(&mut self) {
        unsafe { self.ctx.ClearState() };
        self.finish();
        if let Ok(d) = self.dev.cast::<IDXGIDevice3>() { unsafe { d.Trim() }; }
        self.ready();
    }
}

/// The pictures on a window: two, that take turns. The last one stays on the screen as long as this is there, and nothing else does: in the
/// window of the desktop Windows shows nothing that was painted without a chip.
pub struct Screen { chain: IDXGISwapChain1, to: Option<ID3D11RenderTargetView>, pub w: u32, pub h: u32 }
impl Screen {
    pub fn new(chip: &Chip, window: HWND, (w, h): (u32, u32)) -> Result<Screen> {
        unsafe {
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: w, Height: h, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2, SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, Scaling: DXGI_SCALING_STRETCH, AlphaMode: DXGI_ALPHA_MODE_IGNORE, ..Default::default()
            };
            let chain = chip.maker.CreateSwapChainForHwnd(&chip.dev, window, &desc, None, None)?;
            let _ = chip.maker.MakeWindowAssociation(window, DXGI_MWA_NO_WINDOW_CHANGES | DXGI_MWA_NO_ALT_ENTER);
            let (back, mut to) = (chain.GetBuffer::<ID3D11Texture2D>(0)?, None);
            chip.dev.CreateRenderTargetView(&back, None, Some(&mut to))?;
            Ok(Screen { chain, to, w, h })
        }
    }
    /// Another size. The picture that is seen stays until the next one is shown, so nobody sees the change.
    pub fn resize(&mut self, chip: &Chip, (w, h): (u32, u32)) -> Result<()> {
        unsafe {
            // Nobody may still hold the old ones, or Windows refuses.
            self.to = None;
            chip.ctx.OMSetRenderTargets(None, None);
            chip.ctx.Flush();
            self.chain.ResizeBuffers(0, w, h, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
            let back = self.chain.GetBuffer::<ID3D11Texture2D>(0)?;
            chip.dev.CreateRenderTargetView(&back, None, Some(&mut self.to))?;
        }
        (self.w, self.h) = (w, h);
        Ok(())
    }
    /// Waits for nobody: the picture comes with the next one of the screen.
    pub fn show(&self, _chip: &Chip) -> Result<()> {
        #[cfg(test)]
        if LOST.load(SeqCst) && !_chip.weak { return Err(DXGI_ERROR_DEVICE_REMOVED.into()); }
        unsafe { self.chain.Present(0, DXGI_PRESENT(0)).ok() }
    }
    /// Waits until the picture that was shown last can really be seen: large ones are late by some pictures of the screen, and whoever takes
    /// away what lies under them before that lets the picture of Windows through. Where nobody can see it Windows does not say so.
    pub fn arrive(&self, chip: &mut Chip) {
        chip.finish();
        let there = || unsafe {
            let mut s = DXGI_FRAME_STATISTICS::default();
            self.chain.GetFrameStatistics(&mut s).is_ok() && self.chain.GetLastPresentCount().is_ok_and(|n| s.PresentCount >= n)
        };
        for _ in 0..20 { if unsafe { DwmFlush() }.is_err() || there() { break; } }
        for _ in 0..2 { let _ = unsafe { DwmFlush() }; }
    }
    /// The picture that is on the screen.
    pub fn last(&self, chip: &Chip) -> Result<Layer> { self.copy(chip, 1) }
    pub fn copy(&self, chip: &Chip, which: u32) -> Result<Layer> {
        let l = chip.room(DXGI_FORMAT_B8G8R8A8_UNORM, self.w, self.h)?;
        unsafe { chip.ctx.CopyResource(&l.room, &self.chain.GetBuffer::<ID3D11Texture2D>(which)?) };
        Ok(l)
    }
}

// ---------- one scene at one size ----------
/// The size of the picture for a window, of its layers, and how much coarser it is than with the first `MOST`: stars stay as large.
fn sizes(scene: &Scene, (w, h): (u32, u32), shared: bool) -> ((u32, u32), (u32, u32), f64) {
    let [usual, k] = [MOST[0], MOST[shared as usize]].map(|m| (m / (w as f64 * h as f64).max(1.0)).sqrt().min(1.0));
    let part = |n: f64, k: f64| ((n * k + 0.5).floor() as u32).max(2);
    let full = (part(w as f64, k), part(h as f64, k));
    (full, (part(full.0 as f64, scene.scale), part(full.1 as f64, scene.scale)), usual / k)
}

/// The size of the screen for a film: as fine as the film itself, and never finer than the window. What is missing Windows adds.
pub fn size_of_film(i: &Info, (w, h): (u32, u32), chip: &Chip) -> (u32, u32) {
    let k = (w as f64 / i.size.0).max(h as f64 / i.size.1).max(1.0);
    let k = if chip.shared { k.max((w as f64 * h as f64 / MOST[0]).sqrt()) } else { k };
    [w, h].map(|n| ((n as f64 / k).round() as u32).max(2)).into()
}

/// The number of the older key that strip `i` shows at second `t`, and how much of the next one it shows by now.
fn key_at(t: f64, i: usize) -> (i64, f64) {
    let x = t / KEY - i as f64 / STRIPS as f64;
    (x.floor() as i64, x - x.floor())
}

enum Land { None, Wanted, Looked(Layer, Layer), There { n: Layer, t: Layer, first: u32, done: u32 } }

pub struct View {
    geo: Option<ID3D11PixelShader>, light: ID3D11PixelShader, tidy: ID3D11PixelShader, last: ID3D11PixelShader,
    /// Of the window, the picture on it, and the layers.
    pub window: (u32, u32),
    pub full: (u32, u32),
    layer: (u32, u32),
    coarser: f64,
    dark: bool,
    land: Land,
    raw: Layer,
    keys: [Layer; 2],
    /// Which key lies in which of the two, for each strip.
    have: [[Option<i64>; 2]; STRIPS],
}

impl View {
    pub fn new(chip: &Chip, scene: &Scene, code: &Code, window: (u32, u32), dark: bool) -> Result<View> {
        let (full, layer, coarser) = sizes(scene, window, chip.shared);
        let room = |h| chip.room(DXGI_FORMAT_R10G10B10A2_UNORM, layer.0, h);
        Ok(View {
            geo: code.geo.as_deref().map(|g| chip.shader(g)).transpose()?, light: chip.shader(&code.light)?, tidy: chip.shader(&code.tidy)?, last: chip.shader(&code.last)?,
            window, full, layer, coarser, dark,
            land: if code.geo.is_some() { Land::Wanted } else { Land::None },
            raw: room((layer.1.div_ceil(STRIPS as u32) + 2 * EDGE).min(layer.1))?,
            keys: [room(layer.1)?, room(layer.1)?],
            have: [[None; 2]; STRIPS],
        })
    }

    fn tells(&self) -> Told {
        let (first, rows) = match &self.land { Land::There { n, first, .. } => (*first, n.h), _ => (0, 0) };
        let (w, h) = (self.layer.0 as f32, self.layer.1 as f32);
        Told { size: [w, h], dark: self.dark as u8 as f32, zoom: 1.0, land: [first as f32, rows as f32], layer: [w, h], ..Default::default() }
    }
    fn sees(&self) -> [Option<ID3D11ShaderResourceView>; 3] {
        match &self.land { Land::There { n, t, .. } => [Some(n.from.clone()), None, Some(t.from.clone())], _ => [None, None, None] }
    }

    /// One bit of what is still missing for the picture of second `t`. True: nothing is.
    pub fn prepare(&mut self, chip: &mut Chip, t: f64, hour: f64) -> Result<bool> {
        if !chip.free()? { return Ok(false); }
        let (w, h) = self.layer;
        match &mut self.land {
            Land::Wanted => {
                let (sw, sh) = (w.div_ceil(COARSE), h.div_ceil(COARSE));
                self.land = Land::Looked(chip.room(DXGI_FORMAT_R10G10B10A2_UNORM, sw, sh)?, chip.room(DXGI_FORMAT_R16_FLOAT, sw, sh)?);
                if let (Land::Looked(n, t), Some(geo)) = (&self.land, &self.geo) {
                    chip.pass(geo, &[Some(n.to.clone()), Some(t.to.clone())], (sw, sh), (0, sh), &[], &Told { zoom: COARSE as f32, ..self.tells() })?;
                }
            }
            Land::Looked(_, far) => {
                // Half floats: a distance is positive, "no land" is -1.
                let (row, seen) = (far.w as usize * 2, chip.read(far, 2)?);
                let has = |r: &[u8]| r.as_chunks::<2>().0.iter().any(|c| (1..0x8000).contains(&u16::from_le_bytes(*c)));
                let rows: Vec<bool> = seen.chunks_exact(row).map(has).collect();
                let (first, end) = (rows.iter().position(|r| *r).unwrap_or(0) as u32, rows.iter().rposition(|r| *r).map_or(1, |r| r as u32 + 1));
                let (first, end) = (first.saturating_sub(SPARE) * COARSE, ((end + SPARE) * COARSE).min(h));
                self.land = Land::There { n: chip.room(DXGI_FORMAT_R10G10B10A2_UNORM, w, end - first)?, t: chip.room(DXGI_FORMAT_R16_FLOAT, w, end - first)?, first, done: 0 };
            }
            Land::There { n, t, first, done } if *done < n.h => {
                let end = (*done + (BIT / w).max(1)).min(n.h);
                let (from, first, to) = (*done, *first, [Some(n.to.clone()), Some(t.to.clone())]);
                let rows = n.h;
                *done = end;
                if let Some(geo) = &self.geo { chip.pass(geo, &to, (w, rows), (from, end), &[], &Told { first: first as f32, ..self.tells() })?; }
            }
            _ => {
                let Some((i, n)) = self.missing(t) else { return Ok(true) };
                self.strip(chip, i, n, hour)?;
            }
        }
        chip.go();
        Ok(false)
    }

    fn missing(&self, t: f64) -> Option<(usize, i64)> {
        (0..STRIPS).find_map(|i| { let n = key_at(t, i).0; [n, n + 1].into_iter().find(|n| self.have[i][(n & 1) as usize] != Some(*n)).map(|n| (i, n)) })
    }

    /// Strip `i` of key `n`: its light, a little more than the strip, and from that the tidy strip.
    fn strip(&mut self, chip: &Chip, i: usize, n: i64, hour: f64) -> Result<()> {
        let (w, h) = self.layer;
        let row = |i: usize| h * i as u32 / STRIPS as u32;
        let (from, end, k) = (row(i), row(i + 1), (n & 1) as usize);
        let first = from.saturating_sub(EDGE).min(h - self.raw.h); // the edge of the picture is the edge of the layer
        let t = tide((n as f64 + i as f64 / STRIPS as f64) * KEY) as f32;
        let told = Told { t, hour: hour as f32, first: first as f32, raw: self.raw.h as f32, ..self.tells() };
        chip.pass(&self.light, &[Some(self.raw.to.clone())], (w, self.raw.h), (from.saturating_sub(EDGE) - first, (end + EDGE).min(h) - first), &self.sees(), &told)?;
        chip.pass(&self.tidy, &[Some(self.keys[k].to.clone())], (w, h), (from, end), &[Some(self.raw.from.clone())], &told)?;
        self.have[i][k] = Some(n);
        Ok(())
    }

    /// Whatever is missing, all of it now, and the picture.
    fn draw_into(&mut self, chip: &Chip, to: &Option<ID3D11RenderTargetView>, t: f64, hour: f64, seen: bool) -> Result<()> {
        while let Some((i, n)) = self.missing(t) { self.strip(chip, i, n, hour)?; }
        let mut told = Told { size: [self.full.0 as f32, self.full.1 as f32], t: tide(t) as f32, hour: hour as f32, zoom: self.coarser as f32, cube: if seen { chip.edge() } else { 0.0 }, ..self.tells() };
        for (i, k) in told.keys.iter_mut().enumerate().take(STRIPS) { let (n, f) = key_at(t, i); *k = (if n & 1 == 0 { f } else { 1.0 - f }) as f32; }
        let [n, _, far] = self.sees();
        chip.pass(&self.last, std::slice::from_ref(to), self.full, (0, self.full.1), &[n, None, far, Some(self.keys[0].from.clone()), Some(self.keys[1].from.clone()), chip.cube.clone()], &told)
    }
    pub fn draw(&mut self, chip: &Chip, on: &Screen, t: f64, hour: f64) -> Result<()> { self.draw_into(chip, &on.to, t, hour, true) }
    /// The picture as a layer.
    pub fn snap(&mut self, chip: &Chip, t: f64, hour: f64) -> Result<Layer> {
        let l = chip.room(DXGI_FORMAT_B8G8R8A8_UNORM, self.full.0, self.full.1)?;
        self.draw_into(chip, &Some(l.to.clone()), t, hour, false)?;
        Ok(l)
    }
    /// The picture for the processor, BGRA.
    pub fn picture(&mut self, chip: &Chip, t: f64, hour: f64) -> Result<Vec<u8>> {
        let l = self.snap(chip, t, hour)?;
        chip.read(&l, 4)
    }
}
