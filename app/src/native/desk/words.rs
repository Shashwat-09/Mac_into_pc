//! Names, as ui/finder/select.js and the end of ui/desktop/places.js have them: their order, how they are cut, what a rename chooses.
//! Order, letters and accents come from the ICU library of Windows, which is the one that Chromium has inside.
use std::{cmp::Ordering, ffi::c_void, sync::OnceLock};
use vt_files::folder::Entry;
use windows::core::{s, w, PCSTR};
use windows::Win32::Globalization::{NormalizationD, NormalizeString};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};

type Collate = unsafe extern "C" fn(*const c_void, *const u16, i32, *const u16, i32) -> i32;
type OpenBreaks = unsafe extern "C" fn(i32, PCSTR, *const u16, i32, *mut i32) -> *mut c_void;
type Next = unsafe extern "C" fn(*mut c_void) -> i32;
type Close = unsafe extern "C" fn(*mut c_void);
type Sort = unsafe extern "C" fn(i32) -> i8;
struct Icu { order: *const c_void, collate: Collate, breaks: OpenBreaks, next: Next, close: Close, sort: Sort }
// The collator is never changed after it was made, and to compare is allowed from any thread.
unsafe impl Send for Icu {}
unsafe impl Sync for Icu {}

fn icu() -> Option<&'static Icu> {
    static I: OnceLock<Option<Icu>> = OnceLock::new();
    I.get_or_init(|| unsafe {
        let lib = LoadLibraryExW(w!("icu.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let f = |name: PCSTR| GetProcAddress(lib, name);
        let open: unsafe extern "C" fn(PCSTR, *mut i32) -> *mut c_void = std::mem::transmute(f(s!("ucol_open"))?);
        let strength: unsafe extern "C" fn(*mut c_void, i32) = std::mem::transmute(f(s!("ucol_setStrength"))?);
        let set: unsafe extern "C" fn(*mut c_void, i32, i32, *mut i32) = std::mem::transmute(f(s!("ucol_setAttribute"))?);
        let mut bad = 0;
        let order = open(s!("en"), &mut bad);
        if bad > 0 || order.is_null() { return None; }
        strength(order, 0); // sensitivity: "base"
        set(order, 7, 17, &mut bad); // numeric: true
        if bad > 0 { return None; }
        Some(Icu {
            order, collate: std::mem::transmute::<unsafe extern "system" fn() -> isize, Collate>(f(s!("ucol_strcoll"))?), breaks: std::mem::transmute::<unsafe extern "system" fn() -> isize, OpenBreaks>(f(s!("ubrk_open"))?),
            next: std::mem::transmute::<unsafe extern "system" fn() -> isize, Next>(f(s!("ubrk_next"))?), close: std::mem::transmute::<unsafe extern "system" fn() -> isize, Close>(f(s!("ubrk_close"))?),
            sort: std::mem::transmute::<unsafe extern "system" fn() -> isize, Sort>(f(s!("u_charType"))?),
        })
    }).as_ref()
}
fn wide(s: &str) -> Vec<u16> { s.encode_utf16().collect() }

/// `Intl.Collator("en", { numeric: true, sensitivity: "base" })`
pub fn collate(a: &str, b: &str) -> Ordering {
    let Some(i) = icu() else { return a.to_lowercase().cmp(&b.to_lowercase()) };
    let (a, b) = (wide(a), wide(b));
    unsafe { (i.collate)(i.order, a.as_ptr(), a.len() as i32, b.as_ptr(), b.len() as i32) }.cmp(&0)
}
/// Letters as they are counted by JavaScript.
fn plain(a: &str, b: &str) -> Ordering { a.encode_utf16().cmp(b.encode_utf16()) }
pub fn by_name(a: &Entry, b: &Entry) -> Ordering { collate(&a.name, &b.name).then_with(|| plain(&a.name, &b.name)).then_with(|| plain(&a.path, &b.path)) }

/// Same value: by name, always from A.
pub fn sort_entries<T: AsRef<Entry>>(items: &mut [T], by: &str, down: bool) {
    let way = |o: Ordering| if down { o.reverse() } else { o };
    items.sort_by(|a, b| {
        let (a, b) = (a.as_ref(), b.as_ref());
        match by {
            "size" => way(a.size.map_or(-1, |s| s as i128).cmp(&b.size.map_or(-1, |s| s as i128))).then_with(|| by_name(a, b)),
            "modified" => way(a.modified.cmp(&b.modified)).then_with(|| by_name(a, b)),
            "created" => way(a.created.cmp(&b.created)).then_with(|| by_name(a, b)),
            "kind" => way(collate(&a.type_name, &b.type_name)).then_with(|| by_name(a, b)),
            _ => way(by_name(a, b)),
        }
    });
}

// ---------- cutting ----------
fn space(c: char) -> bool { c.is_whitespace() && c != '\u{85}' || c == '\u{feff}' }
/// `.replace(/\s+/g, " ")`
pub fn one_space(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() { if !space(c) { out.push(c); } else if !out.ends_with(' ') { out.push(' '); } }
    out
}
/// What a person sees as one letter.
pub fn letters(s: &str) -> Vec<&str> {
    let each = || s.char_indices().map(|(i, c)| &s[i..i + c.len_utf8()]).collect();
    if s.bytes().all(|b| (b' '..=b'~').contains(&b)) { return each(); }
    let Some(i) = icu() else { return each() };
    let (text, mut bad) = (wide(s), 0);
    let it = unsafe { (i.breaks)(0, s!("en"), text.as_ptr(), text.len() as i32, &mut bad) };
    if bad > 0 || it.is_null() { return each(); }
    let (mut out, mut from, mut at, mut units) = (Vec::new(), 0, 0, 0);
    let mut chars = s.chars();
    loop {
        let end = unsafe { (i.next)(it) };
        if end < 0 { break; }
        while units < end as usize { let Some(c) = chars.next() else { break }; units += c.len_utf16(); at += c.len_utf8(); }
        if at > from { out.push(&s[from..at]); from = at; }
    }
    unsafe { (i.close)(it) };
    if from < s.len() { out.push(&s[from..]); }
    out
}
/// Where a line may be broken, in bytes: behind spaces, behind a dash in the middle of a word, and where ICU allows it in other languages.
pub fn breaks(s: &str) -> Vec<usize> {
    let all: Vec<(usize, char)> = s.char_indices().collect();
    let mut out: Vec<usize> = all.windows(2).enumerate().filter(|(i, w)| match w[0].1 {
        ' ' => w[1].1 != ' ',
        '-' => *i > 0 && all[i - 1].1.is_alphanumeric() && w[1].1 != ' ' && w[1].1 != '-',
        _ => false,
    }).map(|(_, w)| w[1].0).collect();
    if s.is_ascii() { return out; }
    if let Some(i) = icu() {
        let (text, mut bad) = (wide(s), 0);
        let it = unsafe { (i.breaks)(2, s!("en"), text.as_ptr(), text.len() as i32, &mut bad) };
        if bad <= 0 && !it.is_null() {
            let (mut chars, mut units, mut at) = (s.chars(), 0, 0);
            loop {
                let end = unsafe { (i.next)(it) };
                if end < 0 { break; }
                while units < end as usize { let Some(c) = chars.next() else { break }; units += c.len_utf16(); at += c.len_utf8(); }
                if at < s.len() { out.push(at); }
            }
            unsafe { (i.close)(it) };
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}
/// The largest n for which fits(n) holds; fits(0) is taken for granted.
fn most(mut hi: usize, fits: impl Fn(usize) -> bool) -> usize {
    let mut lo = 0;
    while lo < hi { let m = (lo + hi).div_ceil(2); if fits(m) { lo = m } else { hi = m - 1 } }
    lo
}
/// Where the ending begins (".pdf"), or the end of a name without one.
fn ending_at(a: &[&str]) -> usize {
    let s = a.concat();
    let Some(dot) = s.rfind('.').filter(|d| *d > 0) else { return a.len() };
    let e = &s[dot..];
    if e.len() < 2 || e.len() > 10 || !e.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-')) { a.len() } else { a.len() - e.len() }
}
pub fn cut_middle(name: &str, width: f32, measure: &dyn Fn(&str) -> f32) -> String {
    if measure(name) <= width { return name.into(); }
    let a = letters(name);
    if a.is_empty() { return "\u{2026}".into(); }
    let end = a.len() - ending_at(&a);
    let make = |n: usize| {
        let tail = (n / 2).max(end.min(n.saturating_sub(1)));
        format!("{}\u{2026}{}", a[..n - tail].concat().trim_end_matches(space), a[a.len() - tail..].concat().trim_start_matches(space))
    };
    make(most(a.len() - 1, |n| measure(&make(n)) <= width))
}
/// Two lines at most; the second is cut in its middle.
pub fn name_lines(name: &str, width: f32, measure: &dyn Fn(&str) -> f32) -> Vec<String> {
    if measure(name) <= width { return vec![name.into()]; }
    let a = letters(name);
    let n = most(a.len(), |k| measure(a[..k].concat().trim_end_matches(space)) <= width).max(1);
    let mut at = n;
    if a.get(n) != Some(&" ") { if let Some(i) = (1..=n.min(a.len())).rev().find(|i| matches!(a[i - 1], " " | "-")) { at = i; } }
    at = at.min(ending_at(&a));
    vec![a[..at].concat().trim_end_matches(space).into(), cut_middle(a[at..].concat().trim_start_matches(space), width, measure)]
}

// ---------- typing a name ----------
fn fold(s: &str) -> String {
    let text = wide(s);
    if s.is_ascii() { return s.to_ascii_lowercase(); }
    let mut out = vec![0u16; text.len() * 4 + 16];
    let n = unsafe { NormalizeString(NormalizationD, &text, Some(&mut out)) };
    let plain = if n > 0 { String::from_utf16_lossy(&out[..n as usize]) } else { s.to_string() };
    let mark = |c: char| icu().map_or(('\u{300}'..='\u{36f}').contains(&c), |i| matches!(unsafe { (i.sort)(c as i32) }, 6..=8));
    plain.chars().filter(|c| !mark(*c)).collect::<String>().to_lowercase()
}
/// Which of these names a typed text means: the first that begins with it, else the next one in the alphabet.
pub fn typed(rows: &[String], s: &str) -> Option<usize> {
    let (f, most) = (fold(s), s.encode_utf16().count() * 2 + 2);
    let mut next: Option<usize> = None;
    for (i, n) in rows.iter().enumerate() {
        let head = String::from_utf16_lossy(&n.encode_utf16().take(most).collect::<Vec<_>>());
        if fold(&head).starts_with(&f) { return Some(i); }
        if collate(n, s).is_gt() && next.is_none_or(|x| collate(n, &rows[x]).is_lt()) { next = Some(i); }
    }
    next
}

// ---------- paths ----------
fn bare(p: &str) -> &str { p.trim_end_matches('\\') }
pub fn parent_of(p: &str) -> &str { let b = bare(p); match b.rfind('\\') { None => "", Some(2) => &p[..3], Some(i) => &p[..i] } }
pub fn same(a: &str, b: &str) -> bool { bare(a).to_lowercase() == bare(b).to_lowercase() }
/// May these go there? Not into themselves, and moving to where they are is nothing.
pub fn may_drop(paths: &[String], to: &str, copy: bool) -> bool {
    let low = to.to_lowercase();
    !paths.is_empty() && !paths.iter().any(|p| same(p, to) || low.starts_with(&(bare(p).to_lowercase() + "\\"))) && (copy || !paths.iter().all(|p| same(parent_of(p), to)))
}
pub fn last(p: &str) -> &str { p.rsplit('\\').next().unwrap_or(p) }

// ---------- names on the desktop ----------
/// The ending in a name, with its dot. "Version 1.2" and "St. John" have none.
fn ending(name: &str) -> &str {
    let Some(dot) = name.rfind('.').filter(|d| *d > 0) else { return "" };
    let e = &name[dot + 1..];
    if (1..=12).contains(&e.len()) && e.bytes().all(|b| b.is_ascii_alphanumeric()) && e.bytes().any(|b| b.is_ascii_alphabetic()) { &name[dot..] } else { "" }
}
/// What the desktop leaves out: the ending of a shortcut and of an app. Not of "Invoice.pdf.exe", which would pass for a document.
fn unsaid(e: &Entry) -> &str {
    if e.is_dir { return ""; }
    let name = last(&e.path);
    let low = name.to_ascii_lowercase();
    let Some(x) = [".lnk", ".url", ".pif", ".appref-ms", ".exe"].into_iter().find(|x| low.len() > x.len() && low.ends_with(x)) else { return "" };
    let at = name.len() - x.len();
    if x == ".exe" && !ending(&name[..at]).is_empty() { "" } else { &name[at..] }
}
/// The name as the desktop shows it, with its ending as on the Mac, also where Windows hides endings.
pub fn shown_name(e: &Entry) -> &str { if e.is_dir { &e.name } else { let n = last(&e.path); &n[..n.len() - unsaid(e).len()] } }
/// What a rename chooses of the shown name: all before the ending.
pub fn stem(e: &Entry) -> &str { let n = shown_name(e); if e.is_dir { n } else { &n[..n.len() - ending(n).len()] } }
/// The whole new name for what was typed. An ending that was not shown, or not typed, stays.
pub fn whole_name(e: &Entry, typed: &str) -> String {
    if e.is_dir { return typed.into(); }
    let x = unsaid(e);
    if !x.is_empty() { return if typed.to_lowercase().ends_with(&x.to_lowercase()) { typed.into() } else { format!("{typed}{x}") }; }
    if ending(typed).is_empty() { format!("{typed}{}", ending(last(&e.path))) } else { typed.into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vt_files::FileKind;
    fn e(path: &str, dir: bool) -> Entry { Entry { path: path.into(), name: last(path).into(), kind: FileKind::Other, type_name: String::new(), is_dir: dir, size: None, modified: 0, created: 0, hidden: false, online_only: false, tags: vec![] } }

    #[test]
    fn names_are_in_the_order_of_the_page() {
        assert!(icu().is_some(), "the library of Windows");
        let mut all: Vec<Box<Entry>> = ["file 10.txt", "File 2.txt", "\u{e4}pfel", "Zebra", "apple", "_x", "file 2.txt", "(a)"].map(|n| Box::new(e(&format!("C:\\d\\{n}"), false))).into();
        sort_entries(&mut all, "name", false);
        assert_eq!(all.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["_x", "(a)", "\u{e4}pfel", "apple", "File 2.txt", "file 2.txt", "file 10.txt", "Zebra"]);
    }
    #[test]
    fn long_names_are_cut_where_the_page_cuts_them() {
        let m = |s: &str| s.chars().count() as f32;
        assert_eq!(name_lines("To do.txt", 10., &m), ["To do.txt"]);
        assert_eq!(name_lines("Lease draft v4.pdf", 12., &m), ["Lease draft", "v4.pdf"]);
        assert_eq!(name_lines("Tender documents, volume 2, structural.pdf", 17., &m), ["Tender documents,", "volume 2\u{2026}ural.pdf"]);
        assert_eq!(cut_middle("abcdefghijklmnop.pdf", 11., &m), "abcde\u{2026}p.pdf");
        assert_eq!(letters("e\u{301}\u{1f468}\u{200d}\u{1f469}x"), ["e\u{301}", "\u{1f468}\u{200d}\u{1f469}", "x"]);
    }
    #[test]
    fn a_line_breaks_behind_spaces_and_dashes() {
        let l = |s: &str| { let b = breaks(s); let mut from = 0; let mut out: Vec<String> = b.iter().map(|b| { let p = s[from..*b].to_string(); from = *b; p }).collect(); out.push(s[from..].into()); out };
        assert_eq!(l("Screenshot 2026-12-20 at -5.png"), ["Screenshot ", "2026-", "12-", "20 ", "at ", "-5.png"]);
        assert_eq!(l("\u{62a5}\u{544a} a"), ["\u{62a5}", "\u{544a} ", "a"]);
    }
    #[test]
    fn what_a_rename_chooses_and_keeps() {
        let f = |n: &str| e(&format!("C:\\d\\{n}"), false);
        assert_eq!((shown_name(&f("Chrome.lnk")), shown_name(&f("Setup.exe")), shown_name(&f("Invoice.pdf.exe")), shown_name(&f(".lnk"))), ("Chrome", "Setup", "Invoice.pdf.exe", ".lnk"));
        assert_eq!((stem(&f("a.b.txt")), stem(&f("Version 1.2")), stem(&e("C:\\d\\x.y", true))), ("a.b", "Version 1.2", "x.y"));
        assert_eq!((whole_name(&f("Chrome.lnk"), "Web"), whole_name(&f("a.txt"), "b"), whole_name(&f("a.txt"), "b.md"), whole_name(&f("a.txt"), "v 1.2")), ("Web.lnk".into(), "b.txt".into(), "b.md".into(), "v 1.2.txt".into()));
    }
    #[test]
    fn typing_finds_a_name() {
        let rows: Vec<String> = ["Budget", "\u{c9}t\u{e9}", "Notes", "Old"].map(String::from).into();
        assert_eq!((typed(&rows, "ete"), typed(&rows, "n"), typed(&rows, "c"), typed(&rows, "z")), (Some(1), Some(2), Some(1), None));
    }
    #[test]
    fn who_may_go_where() {
        let l = |p: &[&str]| p.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(may_drop(&l(&["C:\\d\\a"]), "C:\\d\\Box", false) && !may_drop(&l(&["C:\\d\\Box"]), "c:\\D\\box\\in", false) && !may_drop(&l(&["C:\\d\\a"]), "C:\\d", false) && may_drop(&l(&["C:\\d\\a"]), "C:\\d", true));
        assert_eq!((parent_of("C:\\a"), parent_of("C:\\a\\b\\"), parent_of("x")), ("C:\\", "C:\\a", ""));
    }
}
