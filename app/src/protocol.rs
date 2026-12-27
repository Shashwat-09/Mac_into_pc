//! http://vt.localhost: icons, thumbnails, the wallpaper, the one film on the desktop, and the one file that is in quick look.
use crate::{native::pics, state::{self, AppState}};
use std::{
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{atomic::{AtomicUsize, Ordering::SeqCst}, mpsc::{channel, SendError, Sender}, Arc, Mutex, OnceLock},
    time::UNIX_EPOCH,
};
use tauri::{http::{header::{ACCESS_CONTROL_ALLOW_ORIGIN, ORIGIN, REFERER, VARY}, response::Builder, HeaderMap, HeaderValue, Request, Response}, AppHandle, Manager, UriSchemeContext, UriSchemeResponder, Wry};
use vt_files::FileKind;

type Bytes = Arc<Vec<u8>>;
type Reply = Response<Vec<u8>>;
const CHUNK: u64 = 4 << 20;
/// A file larger than this is only sent in parts.
const WHOLE: u64 = 512 << 20;
/// No scripts, no network, no forms: a previewed file is a stranger.
const LOCKED: &str = "sandbox; default-src 'none'; style-src 'unsafe-inline'; img-src data:";
/// Where our pages come from in the Windows build. Only they may read the pixels of an icon (the dock does, on a canvas).
const OWN_ORIGIN: &str = "http://tauri.localhost";

type Task = Box<dyn FnOnce() + Send>;
const WORKERS: usize = 5;
/// More than one: a read from a dead network drive can hang inside Windows, and the next preview must not wait for it.
const FILE_WORKERS: usize = 4;
/// The film or picture of the desktop, which may be on such a drive too, for as long as Mac_into_pc runs.
const FILM_WORKERS: usize = 3;
const SHEET_WORKERS: usize = 4;
/// After each block, a read stops when quick look has moved on.
const BLOCK: u64 = 1 << 20;

/// A few threads and a queue for pictures: the app grid asks for 180 icons at once.
/// The file in quick look and the wallpaper have workers of their own, so none of the three holds up another.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Pool { Pictures, File, Film, Sheets }
fn pool_for(url: &str) -> Pool {
    match url.split_once('?').map_or(url, |u| u.0) {
        "/file" => Pool::File,
        "/film" => Pool::Film,
        // Drawn by us in no time. Among the others they would wait for every program whose icon hangs.
        "/icon" if query_value(url, "raw").is_none() && query_value(url, "target").is_some_and(|t| crate::icons::is_quick(&t)) => Pool::Sheets,
        "/wallpaper" if query_value(url, "sharp").is_some() => Pool::Film, // reads the file; the blurred one is kept
        _ => Pool::Pictures,
    }
}
fn pool(which: Pool) -> &'static Sender<Task> {
    static CELLS: [OnceLock<Sender<Task>>; 4] = [const { OnceLock::new() }; 4];
    let workers = match which { Pool::Pictures => WORKERS, Pool::File => FILE_WORKERS, Pool::Film => FILM_WORKERS, Pool::Sheets => SHEET_WORKERS };
    CELLS[which as usize].get_or_init(|| {
        let (tx, rx) = channel::<Task>();
        let rx = Arc::new(Mutex::new(rx));
        for _ in 0..workers {
            let rx = rx.clone();
            crate::background::aside(move || loop {
                let task = state::lock(&rx).recv();
                match task {
                    Ok(task) => task(),
                    Err(_) => return,
                }
            });
        }
        tx
    })
}

pub fn handle(ctx: UriSchemeContext<'_, Wry>, request: Request<Vec<u8>>, responder: UriSchemeResponder) {
    let app = ctx.app_handle().clone();
    let url = request.uri().path_and_query().map_or("/", |p| p.as_str()).to_string();
    let open = Open::new();
    queue(&url, move |pass| serve(&app, &request, pass), move |r| { responder.respond(r); drop(open); });
}

/// A page waits for an answer.
struct Open;
static OPEN: AtomicUsize = AtomicUsize::new(0);
impl Open { fn new() -> Open { OPEN.fetch_add(1, SeqCst); Open } }
impl Drop for Open { fn drop(&mut self) { OPEN.fetch_sub(1, SeqCst); } }
/// Until each has its answer the browser is held by it, see native/browser.rs.
pub fn busy() -> bool { OPEN.load(SeqCst) > 0 }

/// Does the work in the line for this address, then `done`. `work` gets true where it may give None: what is not quick after all, as a folder with an icon
/// of its own, then goes to the line of the programs.
pub(crate) fn queue(url: &str, work: impl Fn(bool) -> Option<Reply> + Send + 'static, done: impl FnOnce(Reply) + Send + 'static) {
    let which = pool_for(url);
    // A crash while making one picture must still answer the page, and must not cost the pool a thread.
    let safe = move |pass| std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(pass))).unwrap_or_else(|_| Some(missing()));
    start(which, Box::new(move || match safe(which == Pool::Sheets) {
        Some(r) => done(r),
        None => start(Pool::Pictures, Box::new(move || done(safe(false).unwrap_or_else(missing)))),
    }));
}
pub(crate) fn start(which: Pool, task: Task) { if let Err(SendError(task)) = pool(which).send(task) { crate::background::aside(task); } }

/// None only with `pass`: see `queue`.
pub(crate) fn serve(app: &AppHandle, request: &Request<Vec<u8>>, pass: bool) -> Option<Reply> {
    let url = request.uri().path_and_query().map_or("/", |p| p.as_str());
    let arg = |name: &str| query_value(url, name);
    // An icon in the style of the settings; the page puts a new number into v when they change. `dir`: it is a folder, with this mark.
    if request.uri().path() != "/icon" || arg("raw").is_some() { return Some(serve_other(app, request)); }
    let Some(target) = arg("target") else { return Some(missing()) };
    let (size, dir) = (pics::icon_size(arg("size").and_then(|s| s.parse().ok()).unwrap_or(64)), arg("dir"));
    let png = if pass { crate::icons::quickly(app, &target, size, dir.as_deref()).ok()? } else { crate::icons::styled(app, &target, size, dir.as_deref()) };
    // An hour: a new icon of an updated program must show on the same day. We keep them ourselves, so asking again is cheap.
    Some(png.map_or_else(missing, |a| icon(&a, crate::icons::settled(app), request.headers().get("origin").and_then(|v| v.to_str().ok()))))
}

fn serve_other(app: &AppHandle, request: &Request<Vec<u8>>) -> Reply {
    let st = app.state::<AppState>();
    let url = request.uri().path_and_query().map_or("/", |p| p.as_str());
    let header = |name: &str| request.headers().get(name).and_then(|v| v.to_str().ok());
    if matches!(request.uri().path(), "/film" | "/wallpaper") && stranger(request.headers()) { return refused(); }
    // Live pictures: what is behind a popup, a window for the dock, a tray icon, a screenshot. Our own pages may read their pixels.
    let live = url.split_once("v=").and_then(|(_, v)| v.split('&').next()?.parse::<u64>().ok());
    let arg = |name: &str| query_value(url, name);
    let live = match request.uri().path() {
        "/backdrop" => Some((live.and_then(|v| crate::backdrop::picture(app, v)), "image/bmp")),
        "/peek" => Some((arg("hwnd").and_then(|h| h.parse().ok()).and_then(pics::peek), "image/jpeg")),
        "/tray" => Some((arg("id").and_then(|id| pics::tray(&id)), "image/png")),
        "/pack" => Some((arg("name").and_then(|n| pics::pack(app, &n, arg("size").and_then(|s| s.parse().ok()).unwrap_or(128))), "image/png")),
        "/note" => Some((arg("app").and_then(|a| pics::note(&a)), "image/png")),
        "/shot" => Some((crate::shots::picture(app, arg("which").as_deref().unwrap_or("")).map(Arc::new), "image/png")),
        _ => None,
    };
    if let Some((data, kind)) = live {
        return data.map_or_else(missing, |d| {
            done(for_us(head(200, kind, "no-store"), header("origin")), d.to_vec())
        });
    }
    if let Some(reply) = film(url, header("origin"), header("range"), || crate::wallpaper::film(app)) { return reply; }
    let current = || state::lock(&st.current).as_ref().map(|p| (PathBuf::from(&p.item.path), p.item.kind));
    let wallpaper = || pics::wallpaper(app, arg("sharp").is_some());
    answer(url, header("origin"), header("range"), current, wallpaper, |target, size, thumb| {
        if thumb { pics::thumb(app, target, size) } else { crate::icons::from_windows(app, target, size) }
    })
}

/// `settled`: the pack is known. Before that every icon only stands in.
fn icon(a: &crate::icons::Answer, settled: bool, origin: Option<&str>) -> Reply {
    let last = a.keep && settled;
    let body = if last { None } else { crate::icons::marked(&a.data) };
    done(for_us(head(200, "image/png", if last && !a.passing { "max-age=3600" } else { "no-store" }), origin), body.unwrap_or_else(|| a.data.to_vec()))
}

fn query_value(url: &str, name: &str) -> Option<String> {
    let raw = url.split_once('?')?.1.split('&').filter_map(|p| p.split_once('=')).find(|p| p.0 == name)?.1.replace('+', " ");
    Some(percent_encoding::percent_decode_str(&raw).decode_utf8_lossy().into_owned()).filter(|v| !v.is_empty())
}

/// `url` is path and query. The file route takes nothing from it: what is in quick look is all there is.
/// Every address may carry `v=` to get past the cache of the page: it is never read.
fn answer(
    url: &str,
    origin: Option<&str>,
    range: Option<&str>,
    current: impl Fn() -> Option<(PathBuf, FileKind)>,
    wallpaper: impl FnOnce() -> Option<Bytes>,
    picture: impl FnOnce(&str, u32, bool) -> Option<Bytes>,
) -> Reply {
    let path = url.split_once('?').map_or(url, |u| u.0);
    let arg = |name: &str| query_value(url, name);
    // A photo in the gallery of the Finder may be as wide as the screen.
    let size = arg("size").and_then(|s| s.parse().ok()).unwrap_or(64);
    let size = if path == "/thumb" { pics::thumb_size(size) } else { pics::icon_size(size) };
    let show = |data: Option<Bytes>, kind: &str, cache: &str| data.map_or_else(missing, |d| done(head(200, kind, cache), d.to_vec()));
    match path {
        "/icon" => match arg("target").and_then(|t| picture(&t, size, false)) {
            None => missing(),
            Some(png) => {
                done(for_us(head(200, "image/png", "max-age=604800"), origin), png.to_vec())
            }
        },
        "/thumb" => show(arg("path").and_then(|p| picture(&p, size, true)), "image/png", "no-cache"),
        "/file" => file(current, range),
        // The bars and the app grid measure it to choose their ink.
        "/wallpaper" => wallpaper().map_or_else(missing, |d| done(for_us(head(200, "image/jpeg", "no-store"), origin), d.to_vec())),
        _ => missing(),
    }
}

fn head(code: u16, kind: &str, cache: &str) -> Builder {
    Response::builder().status(code).header("Content-Type", kind).header("Cache-Control", cache).header("X-Content-Type-Options", "nosniff")
}
/// Our own pages may read the pixels of this one.
fn for_us(head: Builder, origin: Option<&str>) -> Builder {
    let h = head.header("Vary", "Origin");
    if origin == Some(OWN_ORIGIN) { h.header("Access-Control-Allow-Origin", OWN_ORIGIN) } else { h }
}
fn done(head: Builder, body: Vec<u8>) -> Reply { head.body(body).unwrap_or_else(|_| Response::new(Vec::new())) }
fn refused() -> Reply { done(head(403, "text/plain", "no-store"), b"Not for you".to_vec()) }

/// Somebody else's page asks, a file in quick look for example: it says where it comes from. Ours do too, and who says nothing at
/// all is the browser itself.
fn stranger(headers: &HeaderMap) -> bool {
    [ORIGIN, REFERER].iter().filter_map(|name| headers.get(name)).any(|v| {
        let from = v.to_str().unwrap_or("?");
        from.strip_prefix(OWN_ORIGIN).is_none_or(|rest| !rest.is_empty() && !rest.starts_with('/'))
    })
}
fn missing() -> Reply { done(head(404, "text/plain", "no-store"), b"Not found".to_vec()) }

// ---------- the file in quick look ----------
#[derive(Debug, PartialEq)]
enum Span { Whole, Part(u64, u64), Beyond }

/// First and last byte asked for. A header that makes no sense is ignored, as RFC 9110 wants.
fn span(header: Option<&str>, total: u64) -> Span {
    let number = |s: &str| (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse::<u64>().unwrap_or(u64::MAX));
    let Some((from, to)) = header.and_then(|h| h.trim().strip_prefix("bytes=")).and_then(|r| r.trim().split_once('-')) else { return Span::Whole };
    let (start, end) = match (number(from), number(to)) {
        (Some(a), Some(b)) if b >= a => (a, b),
        (Some(a), None) if to.is_empty() => (a, u64::MAX),
        (None, Some(0)) if from.is_empty() => return Span::Beyond,
        (None, Some(n)) if from.is_empty() => (total.saturating_sub(n), u64::MAX),
        _ => return Span::Whole,
    };
    if start >= total { Span::Beyond } else { Span::Part(start, end.min(total - 1)) }
}

/// From a fixed list, by extension only. Nothing that a webview would run (HTML, SVG, scripts) is ever sent as such:
/// the vt address counts as our own, so a page served from it could call our commands.
fn content_type(path: &Path, kind: FileKind) -> &'static str {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" | "jfif" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "avif" => "image/avif",
        "tif" | "tiff" => "image/tiff",
        "heic" | "heif" => "image/heic",
        "mp4" | "m4v" | "mov" => "video/mp4",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "avi" => "video/x-msvideo",
        "wmv" => "video/x-ms-wmv",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "flac" => "audio/flac",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "wma" => "audio/x-ms-wma",
        "pdf" => "application/pdf",
        "svg" => SVG,
        "html" | "htm" | "xhtml" | "mht" | "svgz" | "xml" | "xsl" | "js" | "mjs" | "cjs" | "css" | "json" | "wasm" => TEXT,
        _ if kind == FileKind::Text => TEXT,
        _ => "application/octet-stream",
    }
}
const TEXT: &str = "text/plain; charset=utf-8";
const SVG: &str = "image/svg+xml";
/// An SVG may hold scripts: shown as a picture they never run, and opened as a page they are not allowed to.
const SVG_LOCKED: &str = "default-src 'none'; style-src 'unsafe-inline'; sandbox";

/// Pictures, sound, film and PDF (whose viewer does not work in a sandbox). Everything else is also locked by policy.
fn harmless(kind: &str) -> bool { ["image/", "video/", "audio/"].iter().any(|k| kind.starts_with(k)) || kind == "application/pdf" }

fn policy(kind: &str) -> Option<&'static str> {
    if kind == SVG { Some(SVG_LOCKED) } else if harmless(kind) { None } else { Some(LOCKED) }
}

fn file(current: impl Fn() -> Option<(PathBuf, FileKind)>, range: Option<&str>) -> Reply {
    let Some((path, kind)) = current() else { return missing() };
    let Ok(mut f) = std::fs::File::open(&path) else { return missing() };
    let total = match f.metadata() {
        Ok(m) if m.is_file() => m.len(),
        _ => return missing(),
    };
    let kind = content_type(&path, kind);
    let head = |code: u16| {
        let b = head(code, kind, "no-store").header("Accept-Ranges", "bytes");
        match policy(kind) {
            Some(p) => b.header("Content-Security-Policy", p),
            None => b,
        }
    };
    let (start, len, head) = match span(range, total) {
        Span::Beyond => return done(head(416).header("Content-Range", format!("bytes */{total}")), Vec::new()),
        Span::Whole if total > WHOLE => return done(head(413), Vec::new()),
        Span::Whole => (0, total, head(200)),
        Span::Part(a, z) => {
            let z = z.min(a.saturating_add(CHUNK - 1));
            (a, z - a + 1, head(206).header("Content-Range", format!("bytes {a}-{z}/{total}")))
        }
    };
    let mut body = Vec::with_capacity(len as usize);
    if f.seek(SeekFrom::Start(start)).is_err() { return missing(); }
    while (body.len() as u64) < len {
        let want = BLOCK.min(len - body.len() as u64);
        // Shorter than announced: the file changed under our hands.
        if !f.by_ref().take(want).read_to_end(&mut body).is_ok_and(|n| n as u64 == want) { return missing(); }
        if current().is_none_or(|c| c.0 != path) { return missing(); }
    }
    done(head, body)
}

/// The film or picture of the moving wallpaper; None: another address. Like the file route it takes nothing from the address:
/// `chosen` is what the settings name. Our own pages may read its pixels, for the colours of the rest. A film only ever goes in parts,
/// also when nobody asked for a part: whole ones would fill the memory.
fn film(url: &str, origin: Option<&str>, range: Option<&str>, chosen: impl Fn() -> Option<PathBuf>) -> Option<Reply> {
    if url.split_once('?').map_or(url, |u| u.0) != "/film" { return None; }
    let kind = |p: &PathBuf| content_type(p, FileKind::Other);
    let shown = |p: &PathBuf| ["video/", "image/"].iter().any(|k| kind(p).starts_with(k)) && kind(p) != SVG;
    let film = chosen().is_some_and(|p| kind(&p).starts_with("video/"));
    let range = if film && span(range, u64::MAX) == Span::Whole { Some("bytes=0-") } else { range };
    let mut reply = file(|| chosen().filter(shown).map(|p| (p, FileKind::Other)), range);
    let head = reply.headers_mut();
    head.insert(VARY, HeaderValue::from_static("Origin"));
    if origin == Some(OWN_ORIGIN) { head.insert(ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static(OWN_ORIGIN)); }
    Some(reply)
}

// ---------- icons and thumbnails ----------
/// The last 200 pictures, 48 MB of them at most: a photo in the gallery has several.
#[derive(Default)]
pub struct Pictures { kept: Mutex<Lru> }

impl Pictures {
    pub(crate) fn get(&self, target: &str, size: u32, thumb: bool) -> Option<Bytes> {
        // A thumbnail is out of date as soon as its file is.
        let changed = if thumb { std::fs::metadata(target).and_then(|m| m.modified()).ok() } else { None };
        let age = changed.and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis());
        let key = format!("{thumb}|{size}|{age}|{target}");
        if let Some(p) = state::lock(&self.kept).get(&key) { return Some(p); }
        let png = Arc::new(vt_files::picture_png(target, size, thumb)?);
        state::lock(&self.kept).put(key, png.clone());
        Some(png)
    }
    /// All of them, when the last page has gone.
    pub(crate) fn clear(&self) { *state::lock(&self.kept) = Lru::default(); }
}

/// Oldest first.
#[derive(Default)]
struct Lru(Vec<(String, Bytes)>);
impl Lru {
    const MAX: usize = 200;
    const ROOM: usize = 48 << 20;
    fn get(&mut self, key: &str) -> Option<Bytes> {
        let hit = self.0.remove(self.0.iter().position(|e| e.0 == key)?);
        let data = hit.1.clone();
        self.0.push(hit);
        Some(data)
    }
    fn put(&mut self, key: String, data: Bytes) {
        self.0.retain(|e| e.0 != key);
        let room = Self::ROOM.saturating_sub(data.len());
        let mut held: usize = self.0.iter().map(|e| e.1.len()).sum();
        while !self.0.is_empty() && (self.0.len() >= Self::MAX || held > room) { held -= self.0.remove(0).1.len(); }
        self.0.push((key, data));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str, body: &[u8]) -> PathBuf {
        let p = std::env::temp_dir().join(format!("mac_into_pc-test-{}-{name}", std::process::id()));
        std::fs::write(&p, body).unwrap();
        p
    }
    fn header<'a>(r: &'a Reply, name: &str) -> &'a str { r.headers().get(name).map_or("", |v| v.to_str().unwrap()) }
    fn ask(url: &str, range: Option<&str>, current: Option<(PathBuf, FileKind)>) -> Reply { answer(url, Some(OWN_ORIGIN), range, || current.clone(), || None, |_, _, _| None) }

    #[test]
    fn a_read_stops_when_quick_look_moves_on() {
        let p = temp("long.png", &vec![7u8; 5 << 20]);
        let asked = std::cell::Cell::new(0);
        let r = file(|| { asked.set(asked.get() + 1); Some((if asked.get() < 3 { p.clone() } else { PathBuf::from("other") }, FileKind::Image)) }, None);
        assert_eq!((r.status().as_u16(), asked.get()), (404, 3), "two blocks, not five");
        let r = file(|| Some((p.clone(), FileKind::Image)), None);
        assert_eq!((r.status().as_u16(), r.body().len()), (200, 5 << 20));
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn range_headers() {
        let t = |h| span(h, 1000);
        assert_eq!(t(None), Span::Whole);
        assert_eq!(t(Some("bytes=0-")), Span::Part(0, 999));
        assert_eq!(t(Some("bytes=100-199")), Span::Part(100, 199));
        assert_eq!(t(Some("bytes=900-5000")), Span::Part(900, 999));
        assert_eq!(t(Some("bytes=-500")), Span::Part(500, 999));
        assert_eq!(t(Some("bytes=-5000")), Span::Part(0, 999));
        assert_eq!(t(Some("bytes=1000-")), Span::Beyond);
        assert_eq!(t(Some("bytes=99999999999999999999999-")), Span::Beyond);
        assert_eq!(t(Some("bytes=-0")), Span::Beyond);
        for junk in ["", "bytes", "bytes=", "bytes=-", "bytes=a-b", "bytes=5-2", "bytes=1-x", "bytes=+1-5", "items=0-5", "bytes=0-1,5-6"] {
            assert_eq!(t(Some(junk)), Span::Whole, "{junk}");
        }
        assert_eq!(span(Some("bytes=0-"), 0), Span::Beyond);
    }

    #[test]
    fn only_the_current_item_is_served_whatever_the_address_says() {
        let (shown, secret) = (temp("shown.png", b"shown"), temp("secret.png", b"secret"));
        let path = secret.to_string_lossy().replace('\\', "/");
        let enc = percent_encoding::utf8_percent_encode(&path, percent_encoding::NON_ALPHANUMERIC).to_string();
        for url in [format!("/file?path={path}"), format!("/file?path={enc}&v=1"), format!("/file?target={enc}"), format!("/file?v={enc}")] {
            assert_eq!(ask(&url, None, Some((shown.clone(), FileKind::Image))).body(), b"shown", "{url}");
            assert_eq!(ask(&url, None, None).status(), 404, "nothing open: {url}");
        }
        for url in [format!("/file/{path}"), format!("/file/../{path}"), format!("/{path}"), format!("/file%2F{enc}"), "/".into(), "/files".into(), "//file".into()] {
            assert_eq!(ask(&url, None, Some((shown.clone(), FileKind::Image))).status(), 404, "{url}");
        }
        assert_eq!(ask("/file", None, Some((std::env::temp_dir(), FileKind::Folder))).status(), 404, "a folder is not a file");
        for p in [shown, secret] { let _ = std::fs::remove_file(p); }
    }

    #[test]
    fn the_film_is_the_one_of_the_settings_whatever_the_address_says() {
        let (chosen, secret) = (temp("chosen.mp4", b"0123456789"), temp("secret.mp4", b"secret"));
        let path = secret.to_string_lossy().replace('\\', "/");
        let enc = percent_encoding::utf8_percent_encode(&path, percent_encoding::NON_ALPHANUMERIC).to_string();
        let ask = |url: &str, range| film(url, Some(OWN_ORIGIN), range, || Some(chosen.clone()));
        for url in ["/film".to_string(), "/film?v=3".into(), format!("/film?path={enc}"), format!("/film?v={path}")] {
            let r = ask(&url, None).unwrap();
            assert_eq!((r.status().as_u16(), &r.body()[..], header(&r, "content-type")), (206, &b"0123456789"[..], "video/mp4"), "{url}");
            assert_eq!(film(&url, None, None, || None).unwrap().status(), 404, "no film chosen: {url}");
        }
        for url in [format!("/film/{path}"), format!("/film/../{path}"), format!("/film%2F{enc}"), "/films".into(), "//film".into(), "/file".into(), "/".into()] {
            assert!(ask(&url, None).is_none(), "{url}");
        }
        let r = ask("/film?v=1", Some("bytes=2-4")).unwrap();
        assert_eq!((r.status().as_u16(), &r.body()[..], header(&r, "content-range")), (206, &b"234"[..], "bytes 2-4/10"));
        assert_eq!(header(&r, "access-control-allow-origin"), OWN_ORIGIN);
        assert_eq!(header(&film("/film", Some("http://evil.example"), None, || Some(chosen.clone())).unwrap(), "access-control-allow-origin"), "");
        for name in ["page.html", "drawing.svg", "notes.txt", "sheet.pdf"] {
            let p = temp(name, b"x");
            assert_eq!(film("/film", None, None, || Some(p.clone())).unwrap().status(), 404, "{name} is no wallpaper");
            let _ = std::fs::remove_file(p);
        }
        for p in [chosen, secret] { let _ = std::fs::remove_file(p); }
    }

    #[test]
    fn a_film_never_goes_whole_and_a_picture_does() {
        let (long, picture) = (temp("long.webm", &vec![7u8; 5 << 20]), temp("large.jpg", &vec![7u8; 5 << 20]));
        for range in [None, Some("bytes=0-"), Some("nonsense")] {
            let r = film("/film?v=1", None, range, || Some(long.clone())).unwrap();
            assert_eq!((r.status().as_u16(), r.body().len(), header(&r, "content-range")), (206, 4 << 20, "bytes 0-4194303/5242880"), "{range:?}");
        }
        let r = film("/film?v=1", None, None, || Some(picture.clone())).unwrap();
        assert_eq!((r.status().as_u16(), r.body().len()), (200, 5 << 20));
        for p in [long, picture] { let _ = std::fs::remove_file(p); }
    }

    #[test]
    fn the_wallpaper_is_only_for_our_pages() {
        let from = |origin: Option<&str>, referer: Option<&str>| {
            let mut h = HeaderMap::new();
            if let Some(o) = origin { h.insert(ORIGIN, o.parse().unwrap()); }
            if let Some(r) = referer { h.insert(REFERER, r.parse().unwrap()); }
            stranger(&h)
        };
        assert!(!from(None, None) && !from(Some(OWN_ORIGIN), None) && !from(None, Some("http://tauri.localhost/wallpaper.html")));
        assert!(!from(Some(OWN_ORIGIN), Some("http://tauri.localhost/")));
        for other in ["null", "http://vt.localhost", "http://evil.example", "https://tauri.localhost", "http://tauri.localhost.evil.example", "http://tauri.localhost:81"] {
            assert!(from(Some(other), None) && from(None, Some(other)) && from(Some(OWN_ORIGIN), Some(other)), "{other}");
        }
        assert_eq!(refused().status(), 403);
    }

    #[test]
    fn a_dead_drive_only_holds_up_its_own_kind() {
        for (url, pool) in [("/film?v=1", Pool::Film), ("/wallpaper?sharp=1&v=2", Pool::Film), ("/wallpaper?blur=1", Pool::Pictures), ("/file?v=1", Pool::File), ("/icon?target=/film", Pool::Pictures), ("/thumb?path=x", Pool::Pictures)] {
            assert_eq!(pool_for(url), pool, "{url}");
        }
    }

    #[test]
    fn a_page_that_waits_for_an_answer_is_counted() {
        let (a, b) = (Open::new(), Open::new());
        drop(a);
        assert!(busy());
        drop(b);
    }

    #[test]
    fn sheets_have_a_line_of_their_own() {
        for t in ["C%3A%5Ca%5Cb.docx", "C%3A%5Ca%5CWork&dir=1", "%5C%5Cnas%5Cx%5Ca.pdf", "mac_into_pc%3Abin%3Afull", "C%3A%5C"] { assert_eq!(pool_for(&format!("/icon?target={t}&size=64")), Pool::Sheets, "{t}"); }
        for t in ["C%3A%5Ca%5Cb.exe", "C%3A%5Ca%5Cb.LNK", "shell%3AAppsFolder%5CSome.App", "C%3A%5Ca%5Cb.docx&raw=1"] { assert_eq!(pool_for(&format!("/icon?target={t}&size=64")), Pool::Pictures, "{t}"); }
        // Every worker for programs hangs, and forty more wait.
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        for _ in 0..40 { let s = stop.clone(); pool(Pool::Pictures).send(Box::new(move || while !s.load(std::sync::atomic::Ordering::Relaxed) { std::thread::sleep(std::time::Duration::from_millis(5)); })).unwrap(); }
        let (tx, rx) = channel();
        for _ in 0..60 { let tx = tx.clone(); pool(Pool::Sheets).send(Box::new(move || tx.send(()).unwrap())).unwrap(); }
        let all = (0..60).all(|_| rx.recv_timeout(std::time::Duration::from_secs(5)).is_ok());
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(all, "sixty sheets while forty programs hang");
    }

    #[test]
    fn a_stand_in_can_be_told_from_an_icon() {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(64, 64, image::Rgba([9, 9, 9, 255])).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let data = Arc::new(png.into_inner());
        let sent = |keep, passing, settled| { let r = icon(&crate::icons::Answer { data: data.clone(), keep, passing }, settled, None); let i = image::load_from_memory(r.body()).unwrap().into_rgba8(); (i.dimensions(), i.get_pixel(0, i.height() - 1).0[3], header(&r, "cache-control").to_string()) };
        assert_eq!(sent(true, false, true), ((64, 64), 255, "max-age=3600".into()));
        assert_eq!(sent(true, true, true), ((64, 64), 255, "no-store".into()), "the bin of this moment");
        assert_eq!(sent(false, false, true), ((64, 65), 0, "no-store".into()));
        assert_eq!(sent(true, false, false), ((64, 65), 0, "no-store".into()), "the pack is still being looked for");
    }

    #[test]
    fn parts_of_a_file() {
        let big: Vec<u8> = (0..5 * 1024 * 1024u32).map(|i| i as u8).collect();
        let p = temp("film.mp4", &big);
        let get = |r| ask("/file?v=1", r, Some((p.clone(), FileKind::Video)));
        let r = get(Some("bytes=0-"));
        assert_eq!((r.status().as_u16(), header(&r, "content-range"), r.body().len()), (206, "bytes 0-4194303/5242880", 4 << 20));
        let r = get(Some("bytes=100-199"));
        assert_eq!((r.status().as_u16(), header(&r, "content-range"), &r.body()[..]), (206, "bytes 100-199/5242880", &big[100..200]));
        assert_eq!((header(&r, "content-type"), header(&r, "accept-ranges"), header(&r, "content-security-policy")), ("video/mp4", "bytes", ""));
        let r = get(Some("bytes=5242880-"));
        assert_eq!((r.status().as_u16(), header(&r, "content-range")), (416, "bytes */5242880"));
        let r = get(None);
        assert_eq!((r.status().as_u16(), r.body().len()), (200, big.len()));
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn files_that_can_hold_code_are_locked() {
        for (name, kind, mime, csp) in [
            ("x.svg", FileKind::Image, SVG, SVG_LOCKED),
            ("x.html", FileKind::Text, TEXT, LOCKED),
            ("x.HTM", FileKind::Other, TEXT, LOCKED),
            ("x.js", FileKind::Text, TEXT, LOCKED),
            ("x.weird", FileKind::Other, "application/octet-stream", LOCKED),
            ("noext", FileKind::Text, TEXT, LOCKED),
        ] {
            let p = temp(&format!("locked-{name}"), b"<script>1</script>");
            let r = ask("/file", None, Some((p.clone(), kind)));
            assert_eq!((header(&r, "content-type"), header(&r, "content-security-policy"), header(&r, "x-content-type-options")), (mime, csp, "nosniff"));
            let _ = std::fs::remove_file(p);
        }
    }

    #[test]
    fn content_never_decides_the_type() {
        let p = temp("x.pdf", b"<!doctype html><script>__TAURI__.core.invoke('quit')</script>");
        let r = ask("/file?v=3", None, Some((p.clone(), FileKind::Pdf)));
        assert_eq!((r.status().as_u16(), header(&r, "content-type"), header(&r, "x-content-type-options")), (200, "application/pdf", "nosniff"));
        let _ = std::fs::remove_file(p);
        let p = temp("x.html", b"<!doctype html><script>1</script>");
        assert_eq!(header(&ask("/file", None, Some((p.clone(), FileKind::Text))), "content-type"), TEXT);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn picture_addresses() {
        let got = |url: &str| {
            let mut seen = None;
            let r = answer(url, None, None, || None, || None, |t, s, b| { seen = Some((t.to_string(), s, b)); Some(Arc::new(vec![1])) });
            (r.status().as_u16(), seen)
        };
        assert_eq!(got("/icon?target=C%3A%5CMy+Apps%5CA%2BB.exe&size=48&v=9"), (200, Some(("C:\\My Apps\\A+B.exe".into(), 48, false))));
        assert_eq!(got("/thumb?path=C%3A%5C%C3%A9.jpg&size=99999"), (200, Some(("C:\\é.jpg".into(), 2048, true))));
        assert_eq!(got("/icon?target=x&size=99999"), (200, Some(("x".into(), 1024, false))));
        assert_eq!(got("/icon?size=48"), (404, None));
        assert_eq!(ask("/icon?target=x", None, None).status(), 404);
        assert_eq!(ask("/wallpaper?blur=1", None, None).status(), 404);
    }

    #[test]
    fn only_our_pages_may_read_pixels() {
        let png = |_: &str, _: u32, _: bool| Some(Arc::new(vec![1]));
        let cors = |url: &str, origin| {
            let r = answer(url, origin, None, || None, || Some(Arc::new(vec![1])), png);
            (header(&r, "access-control-allow-origin").to_string(), header(&r, "vary").to_string())
        };
        assert_eq!(cors("/icon?target=a.exe&v=2", Some(OWN_ORIGIN)), (OWN_ORIGIN.into(), "Origin".into()));
        assert_eq!(cors("/icon?target=a.exe", Some("http://evil.example")), ("".into(), "Origin".into()));
        assert_eq!(cors("/icon?target=a.exe", None), ("".into(), "Origin".into()));
        assert_eq!(cors("/wallpaper?blur=1", Some(OWN_ORIGIN)).0, OWN_ORIGIN);
        assert_eq!(cors("/wallpaper?blur=1", Some("http://vt.localhost")).0, "", "a previewed file is not one of our pages");
        assert_eq!(cors("/thumb?path=a.jpg", Some(OWN_ORIGIN)).0, "");
        let p = temp("cors.png", b"x");
        assert_eq!(header(&answer("/file", Some(OWN_ORIGIN), None, || Some((p.clone(), FileKind::Image)), || None, png), "access-control-allow-origin"), "");
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn the_oldest_picture_goes_first() {
        let mut l = Lru::default();
        for i in 0..9 { l.put(format!("photo {i}"), Arc::new(vec![0; 10 << 20])); }
        assert_eq!(l.0.iter().map(|e| e.0.as_str()).collect::<Vec<_>>(), ["photo 5", "photo 6", "photo 7", "photo 8"], "48 MB hold four of 10");
        let mut l = Lru::default();
        for i in 0..200 { l.put(i.to_string(), Arc::new(vec![])); }
        assert!(l.get("0").is_some());
        l.put("new".into(), Arc::new(vec![]));
        assert!(l.get("0").is_some() && l.get("1").is_none() && l.0.len() == 200);
    }
}
