//! A PC for the model in tests: folders in memory, files that are worked with, a clock. Nothing of the real desktop is touched.
//! `the_same_sessions_as_the_page` plays what the real desktop.js did in random sessions and compares after every step.
use super::{model::*, places::*, words::last};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use vt_files::{folder::Entry, FileKind};

pub const MINE: &str = "C:\\Users\\x\\Desktop";
pub fn entry(path: &str) -> Entry { Entry { path: path.into(), name: last(path).into(), kind: FileKind::Other, type_name: "File".into(), is_dir: false, size: Some(10), modified: 5, created: 1, hidden: false, online_only: false, tags: vec![] } }
pub fn folder(path: &str) -> Entry { Entry { kind: FileKind::Folder, type_name: "Folder".into(), is_dir: true, size: None, ..entry(path) } }
/// A name of the desktop, or a path of Windows itself.
pub fn at(n: &str) -> String { if n.contains(':') { n.into() } else { format!("{MINE}\\{n}") } }

#[derive(Clone, Debug)]
enum Later { Folder, Done { id: u64, what: &'static str, paths: Vec<String>, to: Option<String>, name: Option<String> } }
#[derive(Clone, Debug)]
enum Undo { Bin(Vec<(String, Entry)>), Name(String, String) }
pub struct Pc {
    pub m: Model, pub disk: Vec<Entry>, pub kept: Given, pub shows: Option<String>, pub now: f64, jobs: Vec<(f64, u64, Later)>, turn: u64, undo: Vec<Undo>,
    /// So long a command takes.
    pub wait: f64,
    pub leave: Option<u64>, pub going: Option<(u64, Vec<String>)>, pub drags: usize,
    /// What was done: the command, the names, where to, the word.
    pub log: Vec<Value>, pub menu: Vec<Row>, pub asked: Vec<Do>, pub at: (f64, f64),
    /// The own folder cannot be read so many times; or this one.
    pub locked: u32, pub locked_one: Option<String>,
    /// Commands of this name take until `ended` is called; or fail with this sentence.
    pub holds: &'static str, pub held: Option<u64>, pub fails: Option<(&'static str, &'static str)>,
}
pub const PUB: &str = "C:\\Users\\Public\\Desktop";
pub const CTRL: Mods = Mods { ctrl: true, shift: false, alt: false };
pub const NONE: Mods = Mods { ctrl: false, shift: false, alt: false };
impl Pc {
    pub fn new(files: Vec<Entry>, kept: Given, w: f64, h: f64, rects: Vec<Area>) -> Pc {
        let mut m = Model::new(kept.clone(), w, h, None, 0.);
        m.rects = rects;
        let mut p = Pc { m, disk: files, kept, shows: None, now: 0., jobs: vec![], turn: 0, undo: vec![], wait: 0., leave: None, going: None, drags: 0, log: vec![], menu: vec![], asked: vec![], at: (0., 0.), locked: 0, locked_one: None, holds: "", held: None, fails: None };
        p.begin();
        p
    }
    pub fn given(spots: &[(&str, i32, i32)]) -> Given {
        Given { folders: vec![MINE.into()], spots: spots.iter().map(|(n, col, row)| Saved { path: at(n), col: *col, row: *row }).collect(), sort: "none".into(), icon: 64, top: 34., bottom: 82., icons: true, ..Given::default() }
    }
    /// Mac_into_pc is started anew.
    pub fn open(&mut self) {
        let mut m = Model::new(Given { top: 34., bottom: 82., icons: true, ..self.kept.clone() }, self.m.w, self.m.h, self.shows.as_deref(), self.now);
        m.rects = std::mem::take(&mut self.m.rects);
        self.m = m;
        self.begin();
    }
    fn begin(&mut self) {
        self.jobs.clear();
        (self.leave, self.going) = (None, None);
        self.m.start();
        self.pass(20.);
        self.m.draw(false, self.now); // the signs of the folders are known now
        self.pass(430.);
    }
    fn later(&mut self, ms: f64, l: Later) { self.turn += 1; self.jobs.push((self.now + ms, self.turn, l)); }
    pub fn pass(&mut self, ms: f64) {
        let end = self.now + ms;
        loop {
            self.settle();
            let job = self.jobs.iter().enumerate().filter(|(_, j)| j.0 <= end).min_by(|a, b| a.1 .0.total_cmp(&b.1 .0).then(a.1 .1.cmp(&b.1 .1))).map(|(i, j)| (i, j.0));
            let due = self.m.due().filter(|d| *d <= end);
            match (job, due) {
                (None, None) => break,
                (Some((i, t)), d) if d.is_none_or(|d| t <= d) => { self.now = self.now.max(t); let (_, _, l) = self.jobs.remove(i); self.run(l); }
                (_, Some(d)) => { self.now = self.now.max(d); self.m.tick(self.now); }
                _ => break,
            }
        }
        self.now = end;
    }
    fn run(&mut self, l: Later) {
        match l {
            Later::Folder => self.m.folder_changed(),
            Later::Done { id, what, paths, to, name } => {
                let got = self.does(what, &paths, to.as_deref(), name.as_deref());
                self.m.did(id, got, self.now);
                self.later(30., Later::Folder);
            }
        }
    }
    fn find(&self, p: &str) -> Option<usize> { self.disk.iter().position(|e| e.path.to_lowercase() == p.to_lowercase()) }
    fn take(&mut self, p: &str) -> Entry { match self.find(p) { Some(i) => self.disk.remove(i), None => entry(p) } }
    fn put(&mut self, to: &str, e: Entry, name: &str) -> String {
        let mut n = name.to_string();
        if self.m.st.folders.iter().any(|f| same(f, to)) {
            let mut k = 2;
            while self.disk.iter().any(|x| same(&x.path, &format!("{to}\\{n}"))) { n = format!("{name} ({k})"); k += 1; }
            self.disk.push(Entry { path: format!("{to}\\{n}"), name: n.clone(), ..e });
        }
        format!("{to}\\{n}")
    }
    fn does(&mut self, what: &str, paths: &[String], to: Option<&str>, name: Option<&str>) -> Result<Vec<String>, String> {
        Ok(match what {
            "drop" => paths.iter().map(|p| { let e = self.take(p); let n = last(&e.path).to_string(); self.put(to.unwrap(), e, &n) }).collect(),
            "trash" => { let l = paths.iter().map(|p| (p.clone(), self.take(p))).collect(); self.undo.push(Undo::Bin(l)); vec![] }
            "rename-whole" => { let e = self.take(&paths[0]); let now = self.put(parent_of(&paths[0]), e, name.unwrap()); self.undo.push(Undo::Name(paths[0].clone(), now.clone())); vec![now] }
            "undo" => match self.undo.pop().ok_or("There is nothing to undo.")? {
                Undo::Bin(l) => l.into_iter().map(|(p, e)| { self.disk.push(e); p }).collect(),
                Undo::Name(was, now) => { let e = self.take(&now); vec![self.put(parent_of(&was), e, last(&was))] }
            },
            "new-folder" => vec![self.put(MINE, folder(&at("New folder")), "New folder")],
            "duplicate" => paths.iter().map(|p| { let e = self.find(p).map_or_else(|| entry(p), |i| self.disk[i].clone()); self.put(MINE, e, &format!("{} copy", last(p))) }).collect(),
            _ => vec![],
        })
    }
    /// Does what the model has asked for.
    pub fn settle(&mut self) {
        self.m.lay_names(&|s| s.encode_utf16().count() as f32 * 6.4);
        while !self.m.out.is_empty() {
            for d in std::mem::take(&mut self.m.out) {
                match d {
                    Do::Read { folders, .. } => {
                        let mut l = self.disk.clone();
                        l.sort_by_key(|e| last(&e.path).to_uppercase().encode_utf16().collect::<Vec<_>>());
                        let locked = self.locked_one.clone().unwrap_or(MINE.into());
                        let bad = self.locked > 0;
                        self.locked = self.locked.saturating_sub(1);
                        self.m.listed(folders.into_iter().map(|f| { let l = if bad && f == locked { Err("The folder cannot be read.".into()) } else { Ok(l.iter().filter(|e| same(parent_of(&e.path), &f)).cloned().collect()) }; (f, l) }).collect(), self.now);
                    }
                    Do::Work { id, what, paths, to, name } => {
                        let names: Vec<&str> = paths.iter().map(|p| last(p)).collect();
                        self.log.push(json!([what, names, to.as_deref().map(last), name]));
                        let outside = |p: &String| p.starts_with("D:");
                        let gone = paths.iter().any(|p| self.find(p).is_none() && !outside(p));
                        if gone { self.m.did(id, Err("This item is not there any more.".into()), self.now); continue; }
                        if self.holds == what { self.held = Some(id); continue; }
                        if let Some((_, e)) = self.fails.filter(|f| f.0 == what) { self.m.did(id, Err(e.into()), self.now); continue; }
                        let quick = ["open", "clip-copy", "clip-cut"].contains(&what);
                        let l = Later::Done { id, what, paths, to, name };
                        if self.wait > 0. && !quick { self.later(self.wait, l); } else {
                            let Later::Done { id, what, paths, to, name } = l else { return };
                            let got = self.does(what, &paths, to.as_deref(), name.as_deref());
                            let ok = got.is_ok();
                            self.m.did(id, got, self.now);
                            if ok { self.later(30., Later::Folder); }
                        }
                    }
                    Do::Save { spots, sort, icon } => {
                        let mut seen = std::collections::HashSet::new();
                        let spots = spots.into_iter().filter(|s| s.col < 500 && s.row < 500 && seen.insert(key(&s.path))).collect();
                        self.kept = Given { spots, sort, icon, ..self.kept.clone() };
                    }
                    Do::Shows(s) => self.shows = Some(s),
                    Do::LookOut(id) => self.leave = Some(id),
                    Do::Drag { id, paths } => { self.going = Some((id, paths)); self.drags += 1; }
                    Do::Menu { rows, .. } => self.menu = rows,
                    d => self.asked.push(d),
                }
                self.m.lay_names(&|s| s.encode_utf16().count() as f32 * 6.4);
            }
        }
    }
    /// Where each icon stands: name -> "col,row".
    pub fn shown(&self) -> BTreeMap<String, String> { self.m.place.iter().map(|(p, s)| (last(p).to_string(), format!("{},{}", s.col, s.row))).collect() }
    pub fn middle(&self, n: &str) -> (f64, f64) { let s = self.m.place.get(&at(n)).unwrap_or_else(|| panic!("{n} does not show")); self.spot(s.col, s.row) }
    pub fn spot(&self, col: i32, row: i32) -> (f64, f64) { let g = self.m.g.as_ref().unwrap(); let r = g.rect(spot(col, row)); (r.x + r.w / 2., r.y + f64::from(g.icon) / 2.) }
    /// Which place the outline is on.
    pub fn land(&self) -> Option<String> {
        let (l, g) = (self.m.land?, self.m.g.as_ref()?);
        let round = |v: f64| (v + 0.5).floor() as i32;
        Some(format!("{},{}", round((g.right - l.x) / f64::from(g.cell)) - 1, round((l.y - g.top) / f64::from(g.high))))
    }
    /// The row with these words, also one level down.
    pub fn row(&self, label: &str) -> Option<u32> {
        fn look(rows: &[Row], label: &str) -> Option<u32> {
            rows.iter().find_map(|r| match r { Row::Item { label: l, off: false, id, .. } if l == label => Some(*id), Row::Sub { rows, .. } => look(rows, label), _ => None })
        }
        look(&self.menu, label)
    }
    pub fn to(&mut self, x: f64, y: f64, held: bool) { self.at = (x, y); self.m.moved(x, y, held, Mods::default(), self.now); self.settle(); }
    pub fn press(&mut self, b: u8, m: Mods) { self.m.down(self.at.0, self.at.1, b, m, self.now); self.settle(); }
    /// The command that was held ends now.
    pub fn ended(&mut self, got: Result<Vec<String>, String>) { if let Some(id) = self.held.take() { self.m.did(id, got, self.now); self.pass(700.); } }

    // ---------- as a person does it ----------
    pub fn files(names: &[&str], spots: &[(&str, i32, i32)]) -> Pc { Pc::with(names, spots, Given::default(), 1706.6667, 1066.6667) }
    /// `more`: only its `system`, `sort` and `icon` count. Names that begin with "Box" are folders.
    pub fn with(names: &[&str], spots: &[(&str, i32, i32)], more: Given, w: f64, h: f64) -> Pc {
        let mut k = Pc::given(spots);
        k.system = more.system;
        if more.icon > 0 { k.icon = more.icon; }
        if !more.sort.is_empty() { k.sort = more.sort; }
        Pc::new(names.iter().map(|n| if n.starts_with("Box") || *n == "New Folder" { folder(&at(n)) } else { entry(&at(n)) }).collect(), k, w, h, vec![])
    }
    pub fn go(&mut self, col: i32, row: i32) { let (x, y) = self.spot(col, row); let held = self.m.held & 1 == 1; self.to(x, y, held); }
    /// Takes an icon; the button stays down.
    pub fn hold(&mut self, n: &str) { let (x, y) = self.middle(n); self.to(x, y, false); self.press(0, NONE); self.to(x + 9., y, true); }
    pub fn drop(&mut self) { self.free(0, NONE); self.pass(700.); }
    pub fn drag(&mut self, n: &str, col: i32, row: i32) { self.hold(n); self.go(col, row); self.drop(); }
    pub fn click(&mut self, n: &str, m: Mods) { let (x, y) = self.middle(n); self.to(x, y, false); self.press(0, m); self.free(0, m); }
    pub fn choose(&mut self, l: &[&str]) { for (i, n) in l.iter().enumerate() { self.click(n, if i > 0 { CTRL } else { NONE }); } }
    pub fn key(&mut self, k: &str, m: Mods) { if !self.m.key(vk(k), m, false, self.now) { if let [c] = k.chars().collect::<Vec<_>>()[..] { self.m.text(c, self.now); } } self.settle(); }
    pub fn keyed(&mut self, k: &str, m: Mods) { self.key(k, m); self.pass(900.); }
    /// The name field opens and this stands in it.
    pub fn write(&mut self, n: &str, to: &str) { self.click(n, NONE); self.pass(600.); self.key("Enter", NONE); self.m.edit.as_mut().expect("the name field").text = to.into(); }
    pub fn enter(&mut self) { self.m.end_edit(true, self.now); self.settle(); }
    pub fn rename(&mut self, n: &str, to: &str) { self.write(n, to); self.enter(); self.pass(900.); }
    pub fn over(&mut self, l: &[&str], col: i32, row: i32) { let (x, y) = self.spot(col, row); self.m.drag_over(Some(l.iter().map(|p| (*p).into()).collect()), x, y, ""); self.settle(); }
    /// Files from another window.
    pub fn from(&mut self, l: &[&str], col: i32, row: i32, force: &str) { let (x, y) = self.spot(col, row); self.m.drag_fell(l.iter().map(|p| (*p).into()).collect(), x, y, force, self.now); self.pass(900.); }
    pub fn comes(&mut self, n: &str) { self.disk.push(entry(&at(n))); self.m.folder_changed(); self.pass(400.); }
    pub fn goes(&mut self, n: &str) -> Entry { let i = self.find(&at(n)).unwrap(); let e = self.disk.remove(i); self.m.folder_changed(); self.pass(400.); e }
    pub fn widgets(&mut self, l: &[(f64, f64, f64, f64)]) { self.m.cover(l.iter().map(|r| Area { x: r.0, y: r.1, w: r.2, h: r.3 }).collect(), self.now); self.pass(400.); }
    pub fn size(&mut self, v: i32) { self.m.size(v, self.now); self.pass(400.); }
    pub fn screen(&mut self, w: f64, h: f64) { self.m.resized(w, h, self.now); self.pass(400.); }
    pub fn stands(&self, n: &str) -> String { self.shown().get(n).cloned().unwrap_or_else(|| "nowhere".into()) }
    pub fn own(&self, n: &str) -> String { self.m.spots.iter().find(|(p, _)| last(p) == n).map_or("none".into(), |(_, s)| format!("{},{}", s.col, s.row)) }
    pub fn carried(&self, n: &str) -> bool { self.m.carry.as_ref().is_some_and(|c| c.cells.contains(&at(n))) }
    /// "a 0,0; b 0,1"
    pub fn all(&self) -> String { self.shown().iter().map(|(n, s)| format!("{n} {s}")).collect::<Vec<_>>().join("; ") }
    /// Who stands elsewhere than in `then`.
    pub fn other(&self, then: &BTreeMap<String, String>, but: &[&str]) -> Vec<String> { let now = self.shown(); then.iter().filter(|(n, s)| !but.contains(&n.as_str()) && now.get(*n).is_some_and(|t| t != *s)).map(|(n, s)| format!("{n} {s}->{}", now[n])).collect() }
    /// Nothing of a drag is left, and nobody shares a place.
    pub fn clean(&self) {
        let m = &self.m;
        assert!(m.carry.is_none() && m.lasso.is_none() && m.land.is_none() && m.over.is_none(), "something is still held");
        let l: Vec<String> = self.shown().into_values().collect();
        assert_eq!(l.iter().collect::<std::collections::HashSet<_>>().len(), l.len(), "two on one place");
    }
    /// After the next start all stand as now.
    pub fn again(&mut self) { self.pass(600.); let s = self.all(); self.open(); assert_eq!(self.all(), s, "after the next start"); }
    pub fn did(&self) -> String { Value::Array(self.log.clone()).to_string() }
    pub fn free(&mut self, b: u8, m: Mods) { self.m.up(self.at.0, self.at.1, b, m, self.now); self.settle(); }
}

fn mods(v: &Value) -> Mods { let b = |k: &str| v[k].as_bool().unwrap_or(false); Mods { ctrl: b("ctrlKey"), shift: b("shiftKey"), alt: b("altKey") } }
pub fn vk(k: &str) -> u16 {
    match k {
        "ArrowLeft" => 0x25, "ArrowUp" => 0x26, "ArrowRight" => 0x27, "ArrowDown" => 0x28, "Home" => 0x24, "End" => 0x23, "Escape" => 0x1b, "Enter" => 0x0d, "F2" => 0x71, "F5" => 0x74, "Delete" => 0x2e, "Backspace" => 8, " " => 0x20,
        k => k.chars().next().unwrap().to_ascii_uppercase() as u16,
    }
}
fn strings(v: &Value) -> Vec<String> { v.as_array().into_iter().flatten().filter_map(|s| s.as_str().map(String::from)).collect() }
fn areas(v: &Value) -> Vec<Area> { let f = |r: &Value, k: &str| r[k].as_f64().unwrap(); v.as_array().into_iter().flatten().map(|r| Area { x: f(r, "x"), y: f(r, "y"), w: f(r, "w"), h: f(r, "h") }).collect() }

/// One step of a session, as gen.mjs writes it.
fn step(p: &mut Pc, op: &Value) {
    let (f, s) = (|i: usize| op[i].as_f64().unwrap(), |i: usize| op[i].as_str().unwrap_or("").to_string());
    match op[0].as_str().unwrap() {
        "move" => { p.at = (f(1), f(2)); let held = p.m.held & 1 == 1; p.m.moved(f(1), f(2), held, mods(&op[3]), p.now); }
        "down" => p.m.down(p.at.0, p.at.1, f(1) as u8, mods(&op[2]), p.now),
        "up" => p.m.up(p.at.0, p.at.1, f(1) as u8, mods(&op[2]), p.now),
        "double" => p.m.double(p.at.0, p.at.1, p.now),
        "pass" => p.pass(f(1)),
        "key" => { let (k, m) = (s(1), mods(&op[2])); if !p.m.key(vk(&k), m, false, p.now) && k.chars().count() == 1 && !m.ctrl && !m.alt { p.m.text(k.chars().next().unwrap(), p.now); } }
        "menu" => { p.menu.clear(); p.press(2, Mods::default()); p.free(2, Mods::default()); if let Some(id) = p.row(&s(1)) { p.m.act(id, p.now); } }
        "lost" => if p.m.held != 0 { p.m.lost(); }, "gone" => p.m.held = 0,
        "here" | "out" => if let Some(id) = p.leave.take() { p.m.went(id, op[0] == "out"); },
        "back" => if let Some((id, _)) = p.going.take() { let e = s(2); p.m.came_back(id, if e.is_empty() { Ok(s(1)) } else { Err(e) }, p.now); },
        "over" => p.m.drag_over(Some(strings(&op[1])), f(2), f(3), &s(4)),
        "leave" => p.m.drag_left(),
        "drop" => p.m.drag_fell(strings(&op[1]), f(2), f(3), &s(4), p.now),
        "slow" => p.wait = f(1),
        "add" => { let n = s(1); let k: u64 = n.trim_end_matches(|c: char| !c.is_ascii_digit()).chars().rev().take_while(char::is_ascii_digit).collect::<String>().chars().rev().collect::<String>().parse().unwrap(); p.disk.push(Entry { modified: 90 + k, ..entry(&at(&n)) }); p.m.folder_changed(); }
        "del" => { let i = p.find(&at(&s(1))).unwrap(); p.disk.remove(i); p.m.folder_changed(); }
        "size" => p.m.size(f(1) as i32, p.now),
        "screen" => { (p.m.w, p.m.h) = (f(1), f(2)); p.pass(16.); p.m.resized(f(1), f(2), p.now); }
        "widget" => p.m.cover(areas(&op[1]), p.now),
        "bars" => { let g: Given = serde_json::from_value(op[1].clone()).unwrap(); p.kept.system.clone_from(&g.system); p.m.changed(g, p.now); }
        "type" => { p.m.edit.as_mut().unwrap().text = s(1); p.m.end_edit(true, p.now); }
        "give up" => p.m.end_edit(false, p.now),
        "start" => p.open(),
        o => panic!("{o}"),
    }
    p.pass(0.);
}
fn shot(p: &Pc, seen: &mut usize) -> Value {
    let names = |l: &mut dyn Iterator<Item = &String>| { let mut l: Vec<&str> = l.map(|p| last(p)).collect(); l.sort_unstable_by_key(|s| s.encode_utf16().collect::<Vec<_>>()); json!(l) };
    let m = &p.m;
    let text: BTreeMap<&str, String> = m.place.iter().map(|(q, _)| (last(q), m.names[q].lines.join("|"))).collect();
    let v = json!({
        "shown": p.shown(), "sel": names(&mut m.sel.iter().filter(|s| m.place.has(s))), "lead": m.lead.as_deref().filter(|l| m.place.has(l)).map(last), "carry": names(&mut m.carry.iter().flat_map(|c| &c.cells)), "over": m.over.as_deref().map(last),
        "cut": names(&mut m.cut.iter().filter(|c| m.place.has(c))), "land": p.land(), "say": m.words, "more": (m.more > 0).then(|| format!("{} more", m.more)), "edit": m.edit.as_ref().map(|e| &e.text), "lasso": m.lasso.is_some(),
        "text": text, "work": p.log[*seen..], "drags": p.drags, "kept": { "spots": p.kept.spots, "sort": p.kept.sort, "icon": p.kept.icon },
    });
    *seen = p.log.len();
    v
}

#[test]
#[ignore = "needs what the page did: node gen.mjs 1 400 <file>, then DESK_SESSIONS=<file>"]
fn the_same_sessions_as_the_page() {
    let text = std::fs::read_to_string(std::env::var("DESK_SESSIONS").unwrap()).unwrap();
    let (mut steps, mut bad, mut waited) = (0, 0, 0);
    'sessions: for line in text.lines() {
        let v: Value = serde_json::from_str(line).unwrap();
        let i = &v["init"];
        let files: Vec<Entry> = serde_json::from_value(i["files"].clone()).unwrap();
        let mut kept = Pc::given(&[]);
        kept.spots = serde_json::from_value(i["spots"].clone()).unwrap();
        kept.system = serde_json::from_value(i["system"].clone()).unwrap();
        (kept.sort, kept.icon) = (i["sort"].as_str().unwrap().into(), i["icon"].as_i64().unwrap() as i32);
        let mut p = Pc::new(files, kept, i["w"].as_f64().unwrap(), i["h"].as_f64().unwrap(), areas(&i["rects"]));
        let mut seen = 0;
        let (mut done, mut page): (Vec<String>, Value) = (vec![], Value::Null);
        for o in v["ops"].as_array().unwrap() {
            let (op, want) = (&o[0], &o[1]);
            step(&mut p, op);
            done.push(op.to_string().chars().take(90).collect());
            steps += 1;
            let mut got = shot(&p, &mut seen);
            if let Some(rows) = want.get("rows") { got["rows"] = p.menu.iter().filter_map(|r| match r { Row::Item { label, .. } | Row::Sub { label, .. } => Some(json!(label)), _ => None }).collect(); let _ = rows; }
            for (k, w) in want.as_object().unwrap() {
                if k == "before" { page = w.clone(); }
                let is = if k == "before" { let j = |v: &Value| v.as_str().map(|s| { let mut v = even(&serde_json::from_str(s).unwrap()); if v["g"]["blocked"].is_null() { v["g"]["blocked"] = json!([]); } v }); j(&json!(p.shows)) == j(&page) } else { got[k] == *w };
                if is { continue; }
                // Better than the page, on purpose: Undo waits for the step it would mean.
                if k == "say" && op[0] == "key" && op[1] == "z" && got[k].as_str().is_some_and(|s| s.contains("still being changed")) { waited += 1; continue 'sessions; }
                bad += 1;
                if bad < 8 {
                    let cut = |v: &Value| v.to_string().chars().take(500).collect::<String>();
                    println!("session {} step {} {k}\n  page {}\n  ours {}\n  last: {}", v["seed"], done.len(), cut(w), if k == "before" { cut(&json!(p.shows)) } else { cut(&got[k]) }, done[done.len().saturating_sub(12)..].join(" "));
                    if k == "before" {
                        let of = |v: &Value| serde_json::from_str::<Value>(v.as_str().unwrap_or("{}")).unwrap()["at"].as_array().cloned().unwrap_or_default();
                        let (a, b) = (of(&page), of(&json!(p.shows)));
                        println!("  {} and {} there; {:?}", a.len(), b.len(), a.iter().zip(&b).enumerate().filter(|(_, (a, b))| a != b).take(5).collect::<Vec<_>>());
                    }
                    if let (Some(a), Some(b)) = (w.as_object(), got[k].as_object()) { println!("  other: {:?}", a.iter().filter(|(n, v)| b.get(*n) != Some(v)).take(6).map(|(n, v)| (n, v.to_string(), b.get(n).map(|b| b.to_string()))).collect::<Vec<_>>()); }
                }
                continue 'sessions;
            }
        }
    }
    println!("{steps} steps, {bad} sessions differ; in {waited} Undo waited, which it did not in the page");
    assert_eq!(bad, 0);
}
/// Numbers of JSON may be written as 5 or as 5.0.
fn even(v: &Value) -> Value {
    match v { Value::Number(n) => json!(n.as_f64()), Value::Array(a) => a.iter().map(even).collect(), Value::Object(o) => Value::Object(o.iter().map(|(k, v)| (k.clone(), even(v))).collect()), v => v.clone() }
}
