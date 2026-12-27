//! The engine as a whole. Nothing here uses the network.
use super::*;
use std::collections::HashMap;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use windows::core::HSTRING;
use windows::Win32::Storage::FileSystem::{SetFileAttributesW, FILE_ATTRIBUTE_HIDDEN};

const DAY: u32 = 86_400;
const NOW: u32 = 1_797_811_200;

struct TempDir(PathBuf);
impl TempDir {
    fn new(name: &str) -> TempDir {
        let dir = std::env::temp_dir().join(format!("vt-search-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        TempDir(dir)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn app(name: &str) -> AppEntry {
    AppEntry { name: name.into(), target: format!("shell:AppsFolder\\{name}") }
}

fn index(names: &[(&str, u32)]) -> files::FileIndex {
    let mut index = files::FileIndex::default();
    let dir = index.add_dir("C:\\Docs");
    for (name, modified) in names {
        index.add(dir, name, *modified, 0.0, !name.contains('.'));
    }
    index
}

fn engine(apps: &[&str], files: files::FileIndex) -> Engine {
    let engine = Engine::open(Path::new("Z:\\no such folder"), Vec::new());
    swap(&engine.apps, Arc::new(apps::AppList::new(apps.iter().map(|a| app(a)).collect())));
    swap(&engine.files, Arc::new(files));
    engine
}

fn titles(hits: &[Hit], kinds: &[Kind]) -> Vec<String> {
    hits.iter().filter(|h| kinds.contains(&h.kind)).map(|h| h.title.clone()).collect()
}

const FILES: [Kind; 2] = [Kind::File, Kind::Folder];

#[test]
fn match_quality_order() {
    let same = |names: &[&'static str]| index(&names.iter().map(|n| (*n, NOW)).collect::<Vec<_>>());
    let e = engine(&[], same(&["keynotes.pdf", "my notes.txt", "notes old.txt", "other.txt", "Notes"]));
    assert_eq!(titles(&e.query("notes", 10), &FILES), ["Notes", "notes old.txt", "my notes.txt", "keynotes.pdf"]);
    let e = engine(&[], same(&["old studio code of visual arts.txt", "xvscx.txt", "Visual Studio Code.txt"]));
    assert_eq!(titles(&e.query("vsc", 10), &FILES), ["Visual Studio Code.txt", "xvscx.txt"]);
    assert_eq!(titles(&e.query("  VISUAL   code ", 10), &FILES), ["Visual Studio Code.txt", "old studio code of visual arts.txt"]);
    let e = engine(&["Visual Studio Code", "Notepad"], same(&["vsc.txt"]));
    assert_eq!(titles(&e.query("vsc", 10), &[Kind::App]), ["Visual Studio Code"]);
}

#[test]
fn some_kinds_only() {
    let names: Vec<String> = (1..=20).map(|i| format!("report {i}.txt")).collect();
    let e = engine(&["Reporter"], index(&names.iter().map(|n| (n.as_str(), NOW)).collect::<Vec<_>>()));
    let hits = e.query_of("report", 9, &FILES);
    assert_eq!((hits.len(), hits.iter().all(|h| FILES.contains(&h.kind))), (9, true));
    assert_eq!(e.query_of("report", 9, &[Kind::App]).len(), 1);
    assert!(e.query_of("zzqx", 9, &FILES).is_empty(), "no line for the web");
    assert_eq!(e.query_of("report", 9, &[]), e.query("report", 9));
}

#[test]
fn apps_before_files_and_new_before_old() {
    let e = engine(&["Notepad"], index(&[("note a.txt", NOW - 900 * DAY), ("note b.txt", NOW - DAY), ("note c.txt", NOW - 400 * DAY)]));
    let hits = e.query("note", 10);
    assert_eq!(titles(&hits, &[Kind::App, Kind::File]), ["Notepad", "note b.txt", "note c.txt", "note a.txt"]);
    assert_eq!(hits[1].target, "C:\\Docs\\note b.txt");
    assert_eq!(hits[1].subtitle, "C:\\Docs");
    // The date stands in the second line of a file; an app has none, and none is sent for a file without one.
    assert_eq!((hits[0].modified, hits[1].modified), (None, Some(NOW - DAY)));
    assert_eq!(engine(&[], index(&[("note.txt", 0)])).query("note", 2)[0].modified, None);
    assert!(!serde_json::to_string(&hits[0]).unwrap().contains("modified"));
    // A better match in a file still beats a weaker one in an app.
    let e = engine(&["Super Budget"], index(&[("budget", NOW - 900 * DAY)]));
    assert_eq!(e.query("budget", 10)[0].kind, Kind::Folder);
}

#[test]
fn an_app_wins_over_a_file_that_matches_one_step_better() {
    let e = engine(&["Google Chrome", "Monochrome Tool"], index(&[("Chrome.png", 0), ("chrome notes.txt", 0)]));
    let hits = e.query("chrome", 12);
    let all = titles(&hits, &[Kind::App, Kind::File]);
    assert_eq!(all[0], "Google Chrome");
    // Two steps better still wins: an app that only contains the text stays below the files that start with it.
    assert_eq!(all.last().map(String::as_str), Some("Monochrome Tool"));
}

#[test]
fn limits_and_web_line() {
    let apps: Vec<String> = (0..9).map(|i| format!("sound app {i}")).collect();
    let files: Vec<String> = (0..9).map(|i| format!("sound {i}.mp3")).collect();
    let files: Vec<(&str, u32)> = files.iter().map(|f| (f.as_str(), NOW)).collect();
    let e = engine(&apps.iter().map(String::as_str).collect::<Vec<_>>(), index(&files));
    let hits = e.query("sound", 50);
    let count = |k: &[Kind]| hits.iter().filter(|h| k.contains(&h.kind)).count();
    assert_eq!((count(&[Kind::App]), count(&FILES), count(&[Kind::Setting]), count(&[Kind::Web])), (4, 5, 2, 1));
    assert!(hits.windows(2).all(|w| w[0].score >= w[1].score));
    for limit in 0..15 {
        let hits = e.query("sound", limit);
        assert_eq!(hits.len(), limit.min(12));
        assert_eq!(hits.last().map(|h| h.kind == Kind::Web), (limit > 0).then_some(limit > 1), "limit {limit}");
    }
    assert!(e.query("", 10).is_empty() && e.query("   ", 10).is_empty());

    let web = e.query("caf\u{e9} & \u{20b9}5+1?", 10).pop().expect("web hit");
    assert_eq!(web.title, "Search the web for \u{201c}caf\u{e9} & \u{20b9}5+1?\u{201d}");
    assert_eq!(web.target, "https://www.google.com/search?q=caf%C3%A9%20%26%20%E2%82%B95%2B1%3F");

    let calc = e.query("2+2*3", 10);
    assert_eq!((calc.len(), calc[0].kind, calc[0].title.as_str(), calc[1].kind), (2, Kind::Calc, "8", Kind::Web));
    assert_eq!(e.query("2+2*3", 1).iter().map(|h| h.kind).collect::<Vec<_>>(), [Kind::Calc]);
    for text in ["5/0", "7"] {
        assert_eq!(e.query(text, 10).iter().map(|h| h.kind).collect::<Vec<_>>().last(), Some(&Kind::Web), "{text}");
        assert!(e.query(text, 10).iter().all(|h| h.kind != Kind::Calc), "{text}");
    }
    let convert = e.query("10 km to miles", 10);
    assert_eq!((convert[0].kind, convert[convert.len() - 1].kind), (Kind::Convert, Kind::Web));
}

#[test]
fn settings_pages_are_found() {
    let e = engine(&[], index(&[]));
    for (typed, uri) in [
        ("display", "ms-settings:display"), ("wifi", "ms-settings:network-wifi"), ("dark mode", "ms-settings:personalization-colors"),
        ("Windows Update", "ms-settings:windowsupdate"), ("wallpaper", "ms-settings:personalization-background"),
        ("startup", "ms-settings:startupapps"), ("bluetooth", "ms-settings:bluetooth"), ("mic perm", "ms-settings:privacy-microphone"),
    ] {
        let hits = e.query(typed, 10);
        assert_eq!((hits[0].kind, hits[0].target.as_str()), (Kind::Setting, uri), "{typed}");
    }
    let mut uris: Vec<&str> = settings_pages::PAGES.iter().map(|p| p.2).collect();
    let total = uris.len();
    uris.sort();
    uris.dedup();
    assert_eq!(uris.len(), total);
    assert!(total >= 45 && uris.iter().all(|u| u.starts_with("ms-settings:")));
}

#[test]
fn two_hundred_thousand_files_are_searched_in_time() {
    let words = ["report", "invoice", "holiday", "Budget", "photo", "\u{dc}bersicht", "screenshot", "final", "draft", "music"];
    let mut files = files::FileIndex::default();
    let dir = files.add_dir("C:\\Docs");
    for i in 0..200_000usize {
        let name = format!("{} {}-{i} {}.pdf", words[i % 10], words[i / 10 % 10], words[i / 100 % 10]);
        files.add(dir, &name, NOW - (i as u32 % 1000) * DAY, 0.0, false);
    }
    let e = engine(&["Notepad"], files);
    let allowed = Duration::from_millis(if cfg!(debug_assertions) { 150 } else { 30 });
    let mut worst = Duration::ZERO;
    let (many, long) = ("a ".repeat(5000), "report ".repeat(40));
    let letters = "a b c d e f g h i j k l m";
    for q in ["r", "report", "invoice 1999", "draft music budget", "zzzz", "rir", "nothing like this at all", "199999", "\u{fc}bersicht",
        "a e i o u", letters, &many, &long, "a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a"] {
        // Best of five: other programs on the machine are not what is measured.
        let time = (0..5).map(|_| { let t = Instant::now(); std::hint::black_box(e.query(q, 12)); t.elapsed() }).min().unwrap_or_default();
        println!("{:>26}: {time:?}", q.chars().take(26).collect::<String>());
        worst = worst.max(time);
    }
    println!("slowest query over 200,000 names: {worst:?} (allowed {allowed:?})");
    assert!(worst < allowed, "{worst:?}");
    assert_eq!(titles(&e.query("199999", 12), &FILES).len(), 1);
}

#[test]
fn queries_answer_while_a_refresh_runs() {
    let dir = TempDir::new("busy");
    let e = engine(&["Notepad"], index(&[("note.txt", NOW)]));
    let e = Engine { data_dir: dir.0.clone(), ..e };
    // Each source reports that it is running, then waits until the test lets it go on.
    let (running, is_running) = mpsc::channel::<&str>();
    let (go, wait) = mpsc::channel::<()>();
    let asked = |q: &str| {
        let start = Instant::now();
        let hits = e.query(q, 10);
        assert!(start.elapsed() < Duration::from_secs(2));
        titles(&hits, &[Kind::App, Kind::File, Kind::Convert])
    };
    std::thread::scope(|s| {
        let e = &e;
        let refresh = s.spawn(move || {
            let pause = |stage| {
                running.send(stage).expect("test is listening");
                wait.recv_timeout(Duration::from_secs(20)).expect("test lets go");
            };
            e.refresh_with(
                &|| { pause("apps"); Some(vec![app("Note Taker")]) },
                &|_| { pause("files"); index(&[("note new.txt", NOW)]) },
                &|| { pause("rates"); Some(" time='2026-12-21' <a currency='USD' rate='2'/>".into()) },
            )
        });
        let next = || is_running.recv_timeout(Duration::from_secs(20)).expect("refresh is running");
        assert_eq!(next(), "apps");
        assert_eq!(asked("note"), ["Notepad", "note.txt"]);
        go.send(()).expect("refresh waits");
        assert_eq!(next(), "files");
        assert_eq!(asked("note"), ["Note Taker", "note.txt"]);
        go.send(()).expect("refresh waits");
        assert_eq!(next(), "rates");
        assert_eq!(asked("note"), ["Note Taker", "note new.txt"]);
        assert!(asked("10 eur to usd").is_empty());
        assert!(!refresh.is_finished());
        go.send(()).expect("refresh waits");
        refresh.join().expect("refresh ends");
    });
    assert_eq!(asked("10 eur to usd"), ["20.00 USD"]);
}

#[test]
fn walk_skips_what_it_should() {
    let dir = TempDir::new("walk");
    let root = dir.0.join("Root");
    for folder in ["Work\\Deep", "node_modules\\x", ".git", "Target\\debug", "AppData", "Hidden", "Second"] {
        std::fs::create_dir_all(root.join(folder)).expect("folder");
    }
    for file in ["a.txt", "Work\\b.txt", "Work\\Deep\\c.txt", "z.txt", "node_modules\\x\\no.js", "Target\\no.txt", "Hidden\\no.txt", "secret.txt", "Second\\d.txt"] {
        std::fs::write(root.join(file), "x").expect("file");
    }
    for hidden in ["Hidden", "secret.txt"] {
        // SAFETY: the string outlives the call.
        unsafe { SetFileAttributesW(&HSTRING::from(root.join(hidden).as_path()), FILE_ATTRIBUTE_HIDDEN) }.expect("hide");
    }
    // The same root twice, and one root inside another: every name still comes once.
    let roots = vec![root.clone(), root.join("Second"), PathBuf::from(root.to_string_lossy().to_uppercase()), dir.0.join("missing")];
    let index = files::walk(&roots, &files::FileIndex::default());
    let mut found: Vec<(Kind, String)> = [".txt", "o", "e"].iter()
        .flat_map(|q| index.search(&rank::Needle::new(q), 100)).map(|h| (h.kind, h.target)).collect();
    found.sort_by(|a, b| a.1.cmp(&b.1));
    found.dedup();
    let at = |kind, rest: &str| (kind, format!("{}{rest}", root.display()));
    let want = [
        at(Kind::Folder, ""), at(Kind::Folder, "\\Second"), at(Kind::File, "\\Second\\d.txt"), at(Kind::Folder, "\\Work"),
        at(Kind::Folder, "\\Work\\Deep"), at(Kind::File, "\\Work\\Deep\\c.txt"), at(Kind::File, "\\Work\\b.txt"),
        at(Kind::File, "\\a.txt"), at(Kind::File, "\\z.txt"),
    ];
    assert_eq!(found, want);
    assert_eq!(index.len(), want.len());
}

#[test]
fn sizes_are_read_and_kept() {
    let dir = TempDir::new("sizes");
    let (data, root) = (dir.0.join("data"), dir.0.join("Plans"));
    std::fs::create_dir_all(&root).expect("folder");
    std::fs::write(root.join("plan a.txt"), [b'x'; 3400]).expect("file");
    std::fs::write(root.join("plan b.txt"), "").expect("file");
    let sizes = |index: &files::FileIndex| {
        let mut found: Vec<_> = index.search(&rank::Needle::new("plan"), 9).into_iter().map(|h| (h.title, h.size)).collect();
        found.sort();
        found
    };
    let want = |a| [("Plans".to_string(), None), ("plan a.txt".to_string(), a), ("plan b.txt".to_string(), None)];
    let index = files::walk(std::slice::from_ref(&root), &files::FileIndex::default());
    assert_eq!(sizes(&index), want(Some(3400)));
    std::fs::create_dir_all(&data).expect("folder");
    files::save(&data, &index);
    assert_eq!(sizes(&files::load(&data).expect("the list that was just written")), want(Some(3400)));
    // A list from before there were sizes is read as it is.
    let list = data.join("files.txt");
    let old: Vec<String> = std::fs::read_to_string(&list).expect("list").split('\n').map(|l| match l.split_once('\t') {
        Some((info, name)) if info.split(' ').count() == 4 => format!("{}\t{name}", info.rsplit_once(' ').expect("four numbers").0),
        _ => l.to_string(),
    }).collect();
    std::fs::write(&list, old.join("\n")).expect("list");
    assert_eq!(sizes(&files::load(&data).expect("the older list")), want(None));
}

#[test]
fn damaged_caches_are_rebuilt() {
    let dir = TempDir::new("damaged");
    let (data, root) = (dir.0.join("data"), dir.0.join("docs"));
    std::fs::create_dir_all(&root).expect("folder");
    std::fs::write(root.join("plan \u{fc}ber.txt"), "x").expect("file");
    let refresh = |e: &Engine| e.refresh_with(
        &|| Some(vec![app("Planner")]),
        &|old| files::walk(&e.roots, old),
        &|| Some(" time='2026-12-21' <a currency='USD' rate='2'/>".into()),
    );
    let good = |e: &Engine| {
        assert_eq!(titles(&e.query("plan", 10), &[Kind::App, Kind::File]), ["Planner", "plan \u{fc}ber.txt"]);
        assert_eq!(e.query("10 eur to usd", 10)[0].title, "20.00 USD");
    };
    // First start: no folder at all, then a normal restart from the cache.
    let e = Engine::open(&data, vec![root.clone()]);
    assert!(e.apps().is_empty());
    refresh(&e);
    good(&e);
    good(&Engine::open(&data, vec![root.clone()]));

    let caches = ["apps.json", "files.txt", "rates.json"].map(|f| data.join(f));
    let whole = caches.clone().map(|f| std::fs::read(f).expect("cache was written"));
    for cut in [0, 1, 2] {
        for (file, bytes) in caches.iter().zip(&whole) {
            let part = match cut { 0 => &bytes[..0], 1 => &bytes[..bytes.len() / 2], _ => &[0xff, 0xfe, 0x00, b'{'][..] };
            std::fs::write(file, part).expect("damage");
        }
        let e = Engine::open(&data, vec![root.clone()]);
        assert!(titles(&e.query("plan", 10), &[Kind::App, Kind::File]).is_empty() && e.apps().is_empty());
        assert_eq!(e.query("10 eur to usd", 10)[0].kind, Kind::Web);
        refresh(&e);
        good(&e);
        good(&Engine::open(&data, vec![root.clone()]));
    }
    // Every possible half-written file list is refused.
    for end in 0..whole[1].len() {
        std::fs::write(&caches[1], &whole[1][..end]).expect("damage");
        assert!(files::load(&data).is_none(), "cut at {end}");
    }
    let left_over = std::fs::read_dir(&data).expect("data folder").flatten().filter(|f| f.path().extension().is_some_and(|e| e.to_string_lossy().starts_with("tmp"))).count();
    assert_eq!(left_over, 0);
}

#[test]
fn rates_are_fetched_only_when_old_and_kept_on_failure() {
    let dir = TempDir::new("rates");
    let fetched = std::cell::Cell::new(0);
    let refresh = |answer: Option<&str>| {
        let e = Engine::open(&dir.0, Vec::new());
        e.refresh_with(&|| None, &|_| files::FileIndex::default(), &|| { fetched.set(fetched.get() + 1); answer.map(String::from) });
        e.query("34 usd to inr", 10)[0].clone()
    };
    let fixture = r#"{"date":"2026-12-21","rates":{"USD":1.0707,"INR":98.9060}}"#;
    let file = dir.0.join("rates.json");
    std::fs::write(&file, fixture).expect("fixture");
    let hit = refresh(None);
    assert_eq!((hit.title.as_str(), hit.target.as_str(), fetched.get()), ("3,140.75 INR", "3140.75", 0));
    assert!(hit.subtitle.starts_with("34 USD, European Central Bank rate of 21 December"), "{}", hit.subtitle);

    let old = std::time::SystemTime::now() - Duration::from_secs(13 * 3600);
    std::fs::File::options().write(true).open(&file).and_then(|f| f.set_modified(old)).expect("age the file");
    for failure in [None, Some("<html>Service unavailable</html>")] {
        assert_eq!(refresh(failure).title, "3,140.75 INR");
    }
    assert_eq!(fetched.get(), 2);
    assert_eq!(refresh(Some(" time='2026-12-22' <a currency='USD' rate='1'/><a currency='INR' rate='100'/>")).title, "3,400.00 INR");
    refresh(None);
    assert_eq!(fetched.get(), 3, "the new copy is fresh");
}

#[test]
fn the_shell_lists_apps() {
    fn shared<T: Send + Sync>() {}
    shared::<Engine>();
    // Twice on one thread: COM is closed properly in between.
    let (first, second) = (apps::enumerate().expect("apps"), apps::enumerate().expect("apps"));
    assert!(first.len() > 5);
    assert_eq!(first.len(), second.len());
    assert!(first.iter().all(|a| a.target.starts_with("shell:AppsFolder\\") && !a.name.to_lowercase().starts_with("uninstall")));
}

#[test]
fn a_name_without_its_extension_is_exact() {
    let e = engine(&[], index(&[("budget 2019 notes draft final.xlsx", NOW), ("budget.xlsx", NOW - 1200 * DAY), ("budget.2019.xlsx", NOW)]));
    assert_eq!(titles(&e.query("budget", 10), &FILES)[0], "budget.xlsx");
    let quality = |q: &str, name: &str| rank::Needle::new(q).quality(name);
    assert_eq!(quality("budget", "budget.xlsx"), rank::EXACT_BUT_EXTENSION);
    assert_eq!(quality("budget.xlsx", "budget.xlsx"), rank::EXACT);
    assert_eq!(quality("budget", "budget.2019.xlsx"), rank::PREFIX);
    assert_eq!(quality("budget", "budget. notes"), rank::PREFIX);
}

#[test]
fn typed_words_are_trimmed() {
    let needle = rank::Needle::new("a a  B apple a b");
    assert_eq!((needle.text.as_str(), needle.words.clone()), ("a a b apple a b", vec!["b".to_string(), "apple".to_string()]));
    assert_eq!(rank::Needle::new("a b c d e f g h i j k l m").words.len(), 8);
    assert_eq!(rank::Needle::new(&"a ".repeat(100_000)).words, ["a"]);
    // Too long to be a name: only the web line.
    let e = engine(&["Notepad"], index(&[("report.txt", NOW)]));
    assert_eq!(e.query(&"report ".repeat(40), 10).iter().map(|h| h.kind).collect::<Vec<_>>(), [Kind::Web]);
}

#[test]
fn a_missing_or_empty_root_keeps_its_old_entries() {
    let dir = TempDir::new("keep");
    let (data, one, two) = (dir.0.join("data"), dir.0.join("One"), dir.0.join("Two"));
    for (root, name) in [(&one, "first.txt"), (&two, "second.txt")] {
        std::fs::create_dir_all(root).expect("folder");
        std::fs::write(root.join(name), "x").expect("file");
    }
    let e = Engine::open(&data, vec![one.clone(), two.clone()]);
    let refresh = || e.refresh_with(&|| None, &|old| files::walk(&e.roots, old), &|| None);
    let found = || {
        let mut names = titles(&e.query("txt", 10), &FILES);
        names.sort();
        names
    };
    refresh();
    assert_eq!(found(), ["first.txt", "second.txt"]);
    // Two is empty, then gone; One changes. Two keeps its names, One shows the change.
    std::fs::remove_file(two.join("second.txt")).expect("remove");
    std::fs::write(one.join("third.txt"), "x").expect("file");
    refresh();
    assert_eq!(found(), ["first.txt", "second.txt", "third.txt"]);
    std::fs::remove_dir_all(&two).expect("remove");
    std::fs::remove_file(one.join("first.txt")).expect("remove");
    refresh();
    assert_eq!(found(), ["second.txt", "third.txt"]);
    // And the same after a restart from the cache.
    let e = Engine::open(&data, vec![one.clone(), two.clone()]);
    let mut names = titles(&e.query("txt", 10), &FILES);
    names.sort();
    assert_eq!(names, ["second.txt", "third.txt"]);
}

#[test]
fn a_root_inside_another_root_is_listed_once() {
    let dir = TempDir::new("nested");
    let (data, outer) = (dir.0.join("data"), dir.0.join("Outer"));
    let inner = outer.join("Inner");
    std::fs::create_dir_all(&inner).expect("folder");
    std::fs::write(inner.join("deep.txt"), "x").expect("file");
    std::fs::write(outer.join("top.txt"), "x").expect("file");
    // The inner root written another way: other case, forward slashes, trailing slash.
    let other_spelling = PathBuf::from(format!("{}/", inner.to_string_lossy().to_uppercase().replace('\\', "/")));
    let e = Engine::open(&data, vec![outer.clone(), other_spelling]);
    let refresh = || e.refresh_with(&|| None, &|old| files::walk(&e.roots, old), &|| None);
    let found = || {
        let mut names = titles(&e.query("txt", 10), &FILES);
        names.sort();
        names
    };
    for _ in 0..3 {
        refresh();
        assert_eq!(found(), ["deep.txt", "top.txt"]);
        assert_eq!(read(&e.files).len(), 4);
    }
    // A deleted file goes, also when the outer root then holds nothing but the inner one.
    std::fs::remove_file(outer.join("top.txt")).expect("remove");
    refresh();
    assert_eq!(found(), ["deep.txt"]);
    assert_eq!(read(&e.files).len(), 3, "Outer, Inner, deep.txt");
}

#[test]
fn a_new_empty_root_is_found_by_its_name() {
    let dir = TempDir::new("newempty");
    let (data, outer) = (dir.0.join("data"), dir.0.join("Outer"));
    let inner = outer.join("Zebras");
    std::fs::create_dir_all(&inner).expect("folder");
    let e = Engine::open(&data, vec![outer, inner]);
    for _ in 0..2 {
        e.refresh_with(&|| None, &|old| files::walk(&e.roots, old), &|| None);
        assert_eq!(titles(&e.query("zebras", 10), &FILES), ["Zebras"]);
    }
}

#[test]
fn switches_stand_between_apps_and_files() {
    let files = || index(&[("bluetooth", NOW), ("bluetooth.txt", NOW), ("mute", NOW), ("weather", NOW)]);
    let kinds = |e: &Engine, q: &str| {
        let mut kinds: Vec<Kind> = e.query(q, 12).iter().map(|h| h.kind).collect();
        kinds.dedup();
        kinds
    };
    let e = engine(&["Bluetooth", "Mute", "Weather"], files());
    assert_eq!(titles(&e.query("bluetooth", 12), &[Kind::Toggle]), ["Turn Bluetooth on", "Turn Bluetooth off"]);
    e.set_state(State { bluetooth: Some(true), ..State::default() });
    assert_eq!(titles(&e.query("bluetooth", 12), &[Kind::Toggle]), ["Turn Bluetooth off"]);
    assert_eq!(kinds(&e, "bluetooth"), [Kind::App, Kind::Setting, Kind::Toggle, Kind::Folder, Kind::File, Kind::Web]);
    assert_eq!(kinds(&e, "mute"), [Kind::App, Kind::Toggle, Kind::Folder, Kind::Web]);
    // Said in full it is an order: first.
    assert_eq!(e.query("turn off bluetooth", 12)[0].target, "bluetooth=false");

    assert_eq!(kinds(&e, "weather"), [Kind::App, Kind::Weather, Kind::Folder, Kind::Web]);
    let place = weather::Place { name: "Rajkot".into(), ..Default::default() };
    let day = weather::Day { max: 28.2, min: 12.8, ..Default::default() };
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("clock").as_secs() as i64;
    let now = weather::Weather { place, at, temp: 21.4, code: 2, days: vec![day], ..Default::default() };
    e.set_weather(Some(now), false);
    let hit = e.query("weather rajkot", 12)[0].clone();
    assert_eq!((hit.kind, hit.title.as_str(), hit.subtitle.as_str(), hit.target.as_str()), (Kind::Weather, "21\u{b0} in Rajkot", "Partly cloudy, 28\u{b0} / 13\u{b0}", ""));
    assert_eq!(e.query("weather", 12)[0].kind, Kind::Weather);
    e.set_weather(None, false);
    assert_eq!(titles(&e.query("weather", 12), &[Kind::Weather]), ["Choose a place for the weather"]);
}

/// Anything a hand or a cat can type: no panic, no wait, and every number that is copied is a number.
#[test]
fn a_hundred_thousand_random_texts() {
    const PARTS: &[&str] = &[
        "0", "1", "2", "5", "7", "9", "12", "100", "1,00,000", "1,000", ".", ",", "+", "-", "*", "/", "^", "%", "(", ")", "=", "'", "\"", ":", "x",
        "\u{d7}", "\u{f7}", "\u{2212}", "\u{3c0}", "\u{20b9}", "$", "\u{20ac}", "\u{a3}", "\u{b0}", "\u{b2}", "\u{2019}", "\u{130}", "\u{df}", "\u{1f600}", " ", " ", " ", " ",
        "rs", "rs.", "usd", "inr", "eur", "lakh", "crore", "k", "million", "of", "on", "gst", "sqrt", "pi", "to", "in", "km", "miles", "ft", "sqft", "sq", "m",
        "cm", "kg", "lb", "c", "f", "acre", "vigha", "gb", "mb", "min", "h", "mph", "am", "pm", "time", "london", "tokyo", "india", "the", "here",
        "dark mode", "wifi", "mute", "turn", "off", "weather", "rajkot", "in ",
    ];
    let e = engine(&["Notepad"], index(&[("5 lakh.txt", NOW), ("time in london.txt", NOW)]));
    e.set_weather(Some(weather::Weather { at: 1, ..Default::default() }), true);
    *e.rates.write().expect("lock") = convert::parse_xml(" time='2026-12-21' <a currency='USD' rate='2'/><a currency='INR' rate='99'/>").map(Arc::new);
    time::warm_up();
    let allowed = Duration::from_millis(if cfg!(debug_assertions) { 30 } else { 5 });
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    let mut random = |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % below as u64) as usize
    };
    let (mut slowest, mut slow, mut answers) = (Duration::ZERO, String::new(), HashMap::new());
    for _ in 0..100_000 {
        // Every other text is short and has spaces, so that many of them mean something.
        let (length, space) = [(1 + random(12), ""), (2 + random(4), " ")][random(2)];
        let q = (0..length).map(|_| PARTS[random(PARTS.len())]).collect::<Vec<_>>().join(space);
        let ask = || { let t = Instant::now(); let hits = e.query(&q, 9); (t.elapsed(), hits) };
        let (mut time, hits) = ask();
        if time > slowest {
            // Other programs on the machine are not what is measured.
            time = (0..3).map(|_| ask().0).min().unwrap_or(time).min(time);
        }
        if time > slowest {
            (slowest, slow) = (time, q.clone());
        }
        for h in &hits {
            assert!(h.score.is_finite() && !h.title.is_empty(), "{q}");
            if matches!(h.kind, Kind::Calc | Kind::Convert) {
                assert!(h.target.parse::<f64>().is_ok_and(f64::is_finite), "{q}: {}", h.target);
            }
            *answers.entry(h.kind).or_insert(0) += 1;
        }
    }
    println!("slowest: {slowest:?} for {slow:?} (allowed {allowed:?}); hits: {answers:?}");
    assert!(slowest < allowed, "{slowest:?} for {slow:?}");
}
