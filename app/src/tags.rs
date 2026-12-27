//! What our Finder remembers about files of the user: colour tags, a comment, and the program that opens just this one.
//! It is kept by path in tags.json in the data folder; the files themselves are not touched.
use crate::{commands::run, finder, state::{self, lock, AppState}};
use serde_json::{json, Map, Value};
use std::{collections::BTreeMap, io::{ErrorKind, Write}, path::{Path, PathBuf}, sync::Mutex, time::Duration};
use tauri::{AppHandle, Emitter, Manager};
use vt_files::{details::key, folder::{self, Entry}};

const COLORS: [&str; 7] = ["Red", "Orange", "Yellow", "Green", "Blue", "Purple", "Gray"];
const FILE: &str = "tags.json";
const UNREAD: &str = "The tags cannot be read right now. Try again.";
const UNSAVED: &str = "The tags could not be saved. Try again.";
const GONE: &str = "This item is not there any more.";
const LONGEST: usize = 4000;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mark { path: String, pub tags: Vec<String>, pub note: String, /** How `details::open_with` finds the program. */ pub app: String }
impl Mark { fn is_empty(&self) -> bool { self.tags.is_empty() && self.note.is_empty() && self.app.is_empty() } }
/// By `key`: the case of the letters does not matter.
type Marks = BTreeMap<String, Mark>;

/// A file went from one path to another, or away for good. `copy`: the old one stays.
#[derive(Debug, Clone, PartialEq)]
pub struct Step { pub was: PathBuf, pub now: Option<PathBuf>, pub copy: bool }

/// Those we know, each once, in the order they were given.
fn known<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for n in names { if COLORS.contains(&n) && !all.iter().any(|a| a == n) { all.push(n.into()); } }
    all
}

/// What the file says, and whether we understood all of it. None: it is broken.
fn read(bytes: &[u8]) -> Option<(Marks, bool)> {
    const PARTS: [&str; 3] = ["of", "notes", "apps"];
    let all: Value = serde_json::from_slice(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes)).ok()?;
    let all = all.as_object()?;
    let (mut marks, mut whole) = (Marks::new(), all.keys().all(|k| k == "version" || PARTS.contains(&k.as_str())));
    for part in PARTS {
        let Some(list) = all.get(part) else { continue };
        let Some(list) = list.as_object() else { whole = false; continue };
        for (path, v) in list {
            let mut mark = marks.remove(&key(path)).unwrap_or_else(|| Mark { path: path.clone(), ..Mark::default() });
            whole &= match part {
                "of" => { mark.tags = known(v.as_array().into_iter().flatten().filter_map(Value::as_str)); v.as_array().is_some_and(|a| a.len() == mark.tags.len()) }
                "notes" => { mark.note = v.as_str().unwrap_or_default().into(); v.is_string() }
                _ => { mark.app = v.as_str().unwrap_or_default().into(); v.is_string() }
            };
            if !mark.is_empty() { marks.insert(key(path), mark); }
        }
    }
    Some((marks, whole))
}
fn written(all: &Marks) -> Value {
    let part = |get: &dyn Fn(&Mark) -> Option<Value>| all.values().filter_map(|m| Some((m.path.clone(), get(m)?))).collect::<Map<String, Value>>();
    let words = |w: &str| if w.is_empty() { None } else { Some(json!(w)) };
    json!({ "version": 1, "of": part(&|m| if m.tags.is_empty() { None } else { Some(json!(m.tags)) }), "notes": part(&|m| words(&m.note)), "apps": part(&|m| words(&m.app)) })
}

/// Another program, often a virus scanner, may hold a file for a moment.
fn again<T>(mut f: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    let mut tries = 0;
    loop {
        match f() {
            Err(e) if tries < 5 && e.kind() != ErrorKind::NotFound => { tries += 1; std::thread::sleep(Duration::from_millis(10 << tries)); }
            done => return done,
        }
    }
}
/// All of it or nothing: a temp file, then its name.
fn write(dir: &Path, all: &Marks) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(&written(all)).map_err(|_| UNSAVED)?;
    let temp = dir.join(format!("{FILE}.tmp"));
    again(|| {
        let mut f = std::fs::File::create(&temp)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&temp, dir.join(FILE))
    })
    .map_err(|e| { state::log(&format!("{FILE}: {e}")); UNSAVED.into() })
}

/// Read when it is first needed.
struct Book(Option<Marks>);
static BOOK: Mutex<Book> = Mutex::new(Book(None));
impl Book {
    /// An error: there is a file, and it can neither be read nor kept aside. Then nothing may be written over it.
    fn open(&mut self, dir: &Path) -> Result<&mut Marks, String> {
        if self.0.is_none() {
            let file = dir.join(FILE);
            let bytes = match again(|| std::fs::read(&file)) {
                Ok(b) => b,
                Err(e) if e.kind() == ErrorKind::NotFound => return Ok(self.0.insert(Marks::new())),
                Err(e) => { state::log(&format!("{FILE}: {e}")); return Err(UNREAD.into()); }
            };
            let (marks, whole) = read(&bytes).unwrap_or_default();
            if !whole {
                let aside = (1..1000).map(|n| dir.join(if n == 1 { "tags.bad.json".into() } else { format!("tags.bad-{n}.json") })).find(|p| !p.exists()).ok_or(UNREAD)?;
                again(|| std::fs::rename(&file, &aside)).or_else(|_| std::fs::write(&aside, &bytes)).map_err(|e| { state::log(&format!("{FILE} could not be kept aside: {e}")); UNREAD })?;
                state::log(&format!("{FILE} was damaged or of another version; it is kept as {}", aside.display()));
                if !marks.is_empty() { let _ = write(dir, &marks); }
            }
            self.0 = Some(marks);
        }
        self.0.as_mut().ok_or_else(|| UNREAD.into())
    }
    /// True when something is different now. What could not be saved did not happen, so that nobody sees a tag that is gone tomorrow.
    fn change(&mut self, dir: &Path, work: impl FnOnce(&mut Marks)) -> Result<bool, String> {
        let old = self.open(dir)?;
        let mut new = old.clone();
        work(&mut new);
        new.retain(|_, m| !m.is_empty());
        if new == *old { return Ok(false); }
        write(dir, &new)?;
        self.0 = Some(new);
        Ok(true)
    }
    /// The files have moved whether we can save it or not: it stays in memory then, and the next change saves both.
    fn follow(&mut self, dir: &Path, steps: &[Step]) -> bool {
        let Ok(all) = self.open(dir) else { return false };
        let old = all.clone();
        for s in steps { step(all, s); }
        if *all == old { return false; }
        let _ = write(dir, all);
        true
    }
}

/// Everything in a folder goes along.
fn step(all: &mut Marks, s: &Step) {
    let was = key(&s.was.to_string_lossy());
    let inside: Vec<String> = all.range(format!("{was}\\")..format!("{was}]")).map(|(k, _)| k.clone()).collect(); // ] comes right after \
    let depth = s.was.components().count();
    for k in all.contains_key(&was).then_some(was).into_iter().chain(inside) {
        let Some(mark) = (if s.copy { all.get(&k).cloned() } else { all.remove(&k) }) else { continue };
        let Some(now) = &s.now else { continue };
        let rest: PathBuf = Path::new(&mark.path).components().skip(depth).collect();
        let path = if rest.as_os_str().is_empty() { now.clone() } else { now.join(rest) }.to_string_lossy().into_owned();
        all.insert(key(&path), Mark { path, ..mark });
    }
}

fn dir(app: &AppHandle) -> PathBuf { app.state::<AppState>().dir.clone() }
fn told(all: &Marks) -> Value {
    json!({ "colors": COLORS, "of": all.values().filter(|m| !m.tags.is_empty()).map(|m| (m.path.clone(), json!(m.tags))).collect::<Map<String, Value>>() })
}
fn tell(app: &AppHandle, book: &Book) { if let Some(all) = &book.0 { let _ = app.emit("tags-changed", told(all)); } }

/// What is known about one file.
pub fn of(app: &AppHandle, path: &str) -> Mark { lock(&BOOK).open(&dir(app)).ok().and_then(|all| all.get(&key(path)).cloned()).unwrap_or_default() }
/// Gives each of these entries its tags.
pub fn dress(app: &AppHandle, items: &mut [Entry]) { if let Ok(all) = lock(&BOOK).open(&dir(app)) { dress_with(all, items); } }
fn dress_with(all: &Marks, items: &mut [Entry]) {
    if all.is_empty() { return; }
    for e in items { if let Some(m) = all.get(&key(&e.path)) { e.tags = m.tags.clone(); } }
}
/// The files with this tag, those in the Trash left out.
pub fn with(app: &AppHandle, tag: &str) -> Result<Vec<PathBuf>, String> {
    Ok(lock(&BOOK).open(&dir(app))?.values().filter(|m| m.tags.iter().any(|t| t == tag)).map(|m| PathBuf::from(&m.path)).collect())
}
/// Files went somewhere, by our own hand.
pub fn went(app: &AppHandle, steps: &[Step]) {
    if steps.is_empty() { return; }
    let mut book = lock(&BOOK);
    if book.follow(&dir(app), steps) { tell(app, &book); }
}
/// The Trash was emptied.
pub fn forget_trash(app: &AppHandle) { let _ = lock(&BOOK).change(&dir(app), |all| all.retain(|k, _| !k.contains("\\$recycle.bin\\"))); }

/// Only things on a disk can be remembered.
fn whole(path: &str) -> Result<String, String> {
    if folder::is_special(path) || path.starts_with("shell:") { return Err("Only files and folders can be tagged.".into()); }
    Ok(folder::full(path)?.to_string_lossy().into_owned())
}
/// Only when Windows is sure of it.
fn is_there(path: &str) -> bool { !std::fs::symlink_metadata(folder::verb(Path::new(path))).is_err_and(|e| e.kind() == ErrorKind::NotFound) }
/// `paths`: and whether they are there. One that is gone gets nothing new, which nobody would ever see again; what is known about it can still be taken away.
/// Returns how many got nothing.
fn give(all: &mut Marks, paths: Vec<(String, bool)>, work: impl Fn(&mut Mark)) -> usize {
    let mut missed = 0;
    for (path, there) in paths {
        let old = all.get(&key(&path)).cloned().unwrap_or_else(|| Mark { path: path.clone(), ..Mark::default() });
        let mut new = old.clone();
        work(&mut new);
        let less = new.tags.iter().all(|t| old.tags.contains(t)) && (new.note.is_empty() || new.note == old.note) && (new.app.is_empty() || new.app == old.app);
        if there || less { all.insert(key(&path), new); } else { missed += 1; }
    }
    missed
}
fn set(app: &AppHandle, paths: &[String], work: impl Fn(&mut Mark)) -> Result<Value, String> {
    let paths = paths.iter().map(|p| whole(p)).collect::<Result<Vec<_>, _>>()?;
    let count = paths.len();
    let paths = finder::in_time(&finder::slowest(paths.iter()), move || paths.into_iter().map(|p| { let there = is_there(&p); (p, there) }).collect::<Vec<_>>())?;
    let (mut book, dir, mut missed) = (lock(&BOOK), dir(app), 0);
    let new = book.change(&dir, |all| missed = give(all, paths, work))?;
    if missed > 0 && missed == count { return Err(GONE.into()); }
    if new { tell(app, &book); }
    Ok(told(book.open(&dir)?))
}
pub fn set_note(app: &AppHandle, path: &str, note: &str) -> Result<(), String> {
    let note: String = note.trim_end().chars().take(LONGEST).collect();
    set(app, &[path.into()], |m| m.note.clone_from(&note)).map(|_| ())
}
/// Empty: the usual program again.
pub fn set_app(app: &AppHandle, path: &str, program: &str) -> Result<(), String> { set(app, &[path.into()], |m| m.app = program.into()).map(|_| ()) }

/// { colors: ["Red", ...], of: { path: ["Red"] } }
#[tauri::command]
pub async fn tags_get(app: AppHandle) -> Result<Value, String> { run(move || Ok(told(lock(&BOOK).open(&dir(&app))?))).await }
/// Gives the files these tags in place of those they had. The answer is the new list, which also goes out as event `tags-changed`.
#[tauri::command]
pub async fn tags_set(app: AppHandle, paths: Vec<String>, tags: Vec<String>) -> Result<Value, String> {
    run(move || {
        let good = known(tags.iter().map(String::as_str));
        if tags.iter().any(|t| !good.contains(t)) { return Err("There is no such tag.".into()); }
        set(&app, &paths, |m| m.tags.clone_from(&good))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering::SeqCst};

    struct Temp(PathBuf);
    impl Drop for Temp { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
    fn temp() -> Temp {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let d = std::env::temp_dir().join(format!("mac_into_pc-tags-{}-{}", std::process::id(), NEXT.fetch_add(1, SeqCst)));
        std::fs::create_dir_all(&d).unwrap();
        Temp(d)
    }
    fn give(book: &mut Book, dir: &Path, path: &str, tags: &[&str], note: &str) {
        book.change(dir, |all| { let m = all.entry(key(path)).or_insert_with(|| Mark { path: path.into(), ..Mark::default() }); m.tags = known(tags.iter().copied()); m.note = note.into(); }).unwrap();
    }
    fn went(was: &str, now: Option<&str>, copy: bool) -> Step { Step { was: was.into(), now: now.map(PathBuf::from), copy } }
    fn list(book: &Book) -> Vec<(String, String)> { book.0.as_ref().unwrap().values().map(|m| (m.path.clone(), m.tags.join(" "))).collect() }
    fn pair(a: &str, b: &str) -> (String, String) { (a.into(), b.into()) }

    #[test]
    fn what_is_gone_gets_nothing_new() {
        let t = temp();
        let (file, gone) = (t.0.join("a.txt").to_string_lossy().into_owned(), t.0.join("b.txt").to_string_lossy().into_owned());
        std::fs::write(&file, "words").unwrap();
        assert!(is_there(&file) && !is_there(&gone));
        let look = |p: &String| (p.clone(), is_there(p));
        let (mut b, mut missed) = (Book(None), 0);
        b.change(&t.0, |all| missed = super::give(all, vec![look(&file), look(&gone)], |m| m.tags = known(["Green"].into_iter()))).unwrap();
        assert_eq!((missed, list(&b)), (1, vec![pair(&file, "Green")]), "the one that is there gets it");
        assert!(!b.change(&t.0, |all| missed = super::give(all, vec![look(&gone)], |m| m.note = "ask Sam".into())).unwrap() && missed == 1);
        // A tag of a file that somebody else has deleted can be taken away.
        give(&mut b, &t.0, &gone, &["Red", "Blue"], "");
        b.change(&t.0, |all| missed = super::give(all, vec![look(&gone)], |m| m.tags = known(["Blue"].into_iter()))).unwrap();
        assert_eq!((missed, list(&b)), (0, vec![pair(&file, "Green"), pair(&gone, "Blue")]));
        b.change(&t.0, |all| missed = super::give(all, vec![look(&gone)], |m| m.tags.clear())).unwrap();
        assert_eq!((missed, list(&b)), (0, vec![pair(&file, "Green")]));
    }

    #[test]
    fn tags_survive_renaming_and_moving() {
        let t = temp();
        let mut b = Book(None);
        give(&mut b, &t.0, r"C:\Work\Plan.pdf", &["Red", "Blue", "Red", "Pink"], "ask Sam");
        give(&mut b, &t.0, r"C:\Work\Site\Photos\a.jpg", &["Green"], "");
        give(&mut b, &t.0, r"C:\Workshop\b.txt", &["Gray"], "");
        // Whatever the case of the letters, and with everything that lies in a folder. A neighbour with a longer name stays.
        assert!(b.follow(&t.0, &[went(r"c:\work\plan.PDF", Some(r"C:\Work\Plan 2027.pdf"), false), went(r"C:\WORK\Site", Some(r"D:\Old Site"), false)]));
        assert_eq!(list(&b), [pair(r"C:\Work\Plan 2027.pdf", "Red Blue"), pair(r"C:\Workshop\b.txt", "Gray"), pair(r"D:\Old Site\Photos\a.jpg", "Green")]);
        assert!(b.follow(&t.0, &[went(r"C:\Work", Some(r"C:\Workshop\Work"), false), went(r"C:\Workshop\b.txt", Some(r"C:\Workshop\B.txt"), false)]));
        assert_eq!(list(&b)[0].0, r"C:\Workshop\B.txt");
        // A copy has the same tags; into the Trash and back they stay; what is deleted for good is forgotten.
        b.follow(&t.0, &[went(r"D:\Old Site", Some(r"D:\Old Site copy"), true), went(r"C:\Workshop\Work\Plan 2027.pdf", Some(r"C:\$Recycle.Bin\S-1\$R1.pdf"), false)]);
        assert_eq!(b.0.as_ref().unwrap().len(), 4);
        b.follow(&t.0, &[went(r"C:\$Recycle.Bin\S-1\$R1.pdf", Some(r"C:\Work\Plan.pdf"), false), went(r"D:\Old Site", None, false)]);
        assert_eq!(list(&b), [pair(r"C:\Work\Plan.pdf", "Red Blue"), pair(r"C:\Workshop\B.txt", "Gray"), pair(r"D:\Old Site copy\Photos\a.jpg", "Green")]);
        assert!(!b.follow(&t.0, &[went(r"C:\else.txt", Some(r"C:\other.txt"), false)]));
        // Read anew it is all there.
        let mut new = Book(None);
        assert_eq!(new.open(&t.0).unwrap(), b.0.as_ref().unwrap());
        assert_eq!(new.0.as_ref().unwrap()[r"c:\work\plan.pdf"].note, "ask Sam");
        assert!(!t.0.join("tags.json.tmp").exists());
    }

    /// The whole way: Windows renames and moves, says so, and the list shows the tags at the new place.
    #[test]
    fn tags_go_along_when_the_finder_renames_and_moves() {
        use vt_files::ops::{self, Talk, What};
        #[derive(Default)]
        struct Steps(Mutex<Vec<Step>>);
        impl Talk for Steps { fn went(&self, was: &Path, now: Option<&Path>, copy: bool) { lock(&self.0).push(Step { was: was.into(), now: now.map(PathBuf::from), copy }); } }
        let (t, text) = (temp(), |p: &Path| p.to_string_lossy().into_owned());
        let (box_, to) = (t.0.join("Box"), t.0.join("to"));
        for d in [&box_, &to] { std::fs::create_dir(d).unwrap(); }
        std::fs::write(box_.join("a.txt"), "x").unwrap();
        let mut b = Book(None);
        give(&mut b, &t.0, &text(&box_), &["Orange"], "");
        give(&mut b, &t.0, &text(&box_.join("a.txt")), &["Red"], "");
        let steps = std::sync::Arc::new(Steps::default());
        let talk: std::sync::Arc<dyn Talk> = steps.clone();
        let mut act = |what, path: &Path, to: Option<&Path>, name: Option<&str>| {
            let new = ops::act_told(&talk, 0, what, &[text(path)], to.map(text).as_deref(), name).unwrap();
            b.follow(&t.0, &std::mem::take(&mut *lock(&steps.0)));
            PathBuf::from(&new[0])
        };
        let new = act(What::RenameWhole, &box_.join("a.txt"), None, Some("b.md"));
        assert_eq!(new, box_.join("b.md"));
        let new = act(What::Move, &box_, Some(&to), None);
        let new = act(What::Rename, &new, None, Some("Crate"));
        assert_eq!(new, to.join("Crate"));
        for (dir, name, tag) in [(&to, "Crate", "Orange"), (&new, "b.md", "Red")] {
            let mut f = folder::list(&text(dir), false).unwrap();
            dress_with(b.0.as_ref().unwrap(), &mut f.items);
            assert_eq!(f.items.iter().map(|e| (Path::new(&e.path).file_name().unwrap().to_str().unwrap(), e.tags.join(" "))).collect::<Vec<_>>(), [(name, tag.to_string())]);
        }
        assert_eq!(list(&b).len(), 2);
    }

    #[test]
    fn a_damaged_file_is_kept_aside() {
        let t = temp();
        let file = t.0.join(FILE);
        // Cut off in the middle.
        let half = br#"{ "version": 1, "of": { "C:\\a.txt": ["Red"], "C:\\b"#;
        std::fs::write(&file, half).unwrap();
        let mut b = Book(None);
        assert!(b.open(&t.0).unwrap().is_empty());
        assert_eq!(std::fs::read(t.0.join("tags.bad.json")).unwrap(), half);
        give(&mut b, &t.0, r"C:\new.txt", &["Blue"], "");
        // The next one does not replace the first.
        std::fs::write(&file, "[]").unwrap();
        assert!(Book(None).open(&t.0).unwrap().is_empty());
        assert_eq!((std::fs::read(t.0.join("tags.bad.json")).unwrap(), std::fs::read(t.0.join("tags.bad-2.json")).unwrap()), (half.to_vec(), b"[]".to_vec()));
        // Understood in part: that part goes on, and the whole of it is aside.
        let odd = r#"{ "version": 2, "of": { "C:\\a.txt": ["Red", "Turquoise"], "C:\\b.txt": 7, "C:\\c.txt": ["Gray"] }, "notes": { "C:\\b.txt": "hello" }, "sizes": {} }"#;
        std::fs::write(&file, odd).unwrap();
        let mut b = Book(None);
        b.open(&t.0).unwrap();
        assert_eq!(list(&b), [pair(r"C:\a.txt", "Red"), pair(r"C:\b.txt", ""), pair(r"C:\c.txt", "Gray")]);
        assert_eq!(std::fs::read_to_string(t.0.join("tags.bad-3.json")).unwrap(), odd);
        let mut b = Book(None);
        b.open(&t.0).unwrap();
        assert_eq!((list(&b).len(), t.0.join("tags.bad-4.json").exists()), (3, false));
        // A mark at the start from another editor is no damage.
        std::fs::write(&file, [b"\xEF\xBB\xBF".as_slice(), br#"{ "of": { "C:\\a.txt": ["Red"] } }"#].concat()).unwrap();
        assert_eq!((Book(None).open(&t.0).unwrap().len(), t.0.join("tags.bad-4.json").exists()), (1, false));
    }

    #[test]
    fn a_file_that_cannot_be_read_or_written_is_left_alone() {
        use std::os::windows::fs::OpenOptionsExt;
        let t = temp();
        let mut b = Book(None);
        give(&mut b, &t.0, r"C:\a.txt", &["Red"], "");
        let before = std::fs::read(t.0.join(FILE)).unwrap();
        {
            let _held = std::fs::OpenOptions::new().read(true).share_mode(0).open(t.0.join(FILE)).unwrap();
            assert_eq!(Book(None).change(&t.0, |all| all.clear()).unwrap_err(), UNREAD);
            // Not saved, so not done; but a file that has moved has moved.
            assert_eq!(b.change(&t.0, |all| all.clear()).unwrap_err(), UNSAVED);
            assert_eq!(list(&b), [pair(r"C:\a.txt", "Red")]);
            assert!(b.follow(&t.0, &[went(r"C:\a.txt", Some(r"C:\b.txt"), false)]));
        }
        assert_eq!(std::fs::read(t.0.join(FILE)).unwrap(), before);
        give(&mut b, &t.0, r"C:\c.txt", &["Blue"], "");
        assert_eq!(list(&b), [pair(r"C:\b.txt", "Red"), pair(r"C:\c.txt", "Blue")]);
        let mut new = Book(None);
        new.open(&t.0).unwrap();
        assert_eq!(list(&new), list(&b));
        for s in [UNREAD, UNSAVED, &whole("mac_into_pc:trash").unwrap_err()] { assert_eq!(state::plain(s.into(), ""), s); }
    }

    #[test]
    fn entries_get_their_tags() {
        let t = temp();
        std::fs::write(t.0.join("a.txt"), "x").unwrap();
        std::fs::write(t.0.join("b.txt"), "x").unwrap();
        let path = t.0.join("A.TXT").to_string_lossy().into_owned();
        let mut b = Book(None);
        give(&mut b, &t.0, &path, &["Purple", "Yellow"], "");
        let mut f = folder::list(&t.0.to_string_lossy(), false).unwrap();
        dress_with(b.0.as_ref().unwrap(), &mut f.items);
        let tags = |n: &str| f.items.iter().find(|e| Path::new(&e.path).file_name().unwrap() == n).unwrap();
        assert_eq!((tags("a.txt").tags.clone(), tags("b.txt").tags.len()), (vec!["Purple".to_string(), "Yellow".into()], 0));
        assert!(serde_json::to_value(tags("a.txt")).unwrap()["tags"].is_array() && serde_json::to_value(tags("b.txt")).unwrap().get("tags").is_none());
        let list = folder::these("mac_into_pc:tag:Purple", "Purple", vec![PathBuf::from(&path), t.0.join("gone.txt")]);
        assert_eq!((list.items.len(), list.name.as_str()), (1, "Purple"));
    }
}
