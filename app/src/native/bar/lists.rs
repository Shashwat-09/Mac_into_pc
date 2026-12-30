//! What stands in the menus of the bar: ui/panel/menu.js, menus.js, app.js and tray.js without their page. Only lists; what a line does is in
//! orders.rs. The words of an `Act::Order` are those of app/src/menus.rs.
use vt_win::WindowInfo;

/// What opens under the bar: the menus, and the pages at the right.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(clippy::enum_variant_names)] // one of the menus is called View
pub enum View { Logo, App, File, Edit, View, Go, Window, Help, Tray, Wifi, Control, Weather, Notes }
impl View {
    /// As in `open_panel` and `panel-view`.
    pub fn name(self) -> &'static str {
        match self {
            View::Logo => "logo", View::App => "app", View::File => "file", View::Edit => "edit", View::View => "view", View::Go => "go", View::Window => "window", View::Help => "help", View::Tray => "tray", View::Wifi => "wifi",
            View::Control => "control", View::Weather => "weather", View::Notes => "notes",
        }
    }
    pub fn title(self) -> &'static str { match self { View::File => "File", View::Edit => "Edit", View::View => "View", View::Go => "Go", View::Window => "Window", View::Help => "Help", _ => "" } }
    /// Drawn here; the others are pages.
    pub fn is_menu(self) -> bool { !matches!(self, View::Control | View::Weather | View::Notes) }
    /// Its width on the Mac, if that is enough (`WIDE`), and whether its signs are all narrow ones.
    pub fn wide(self) -> (f32, bool) { match self { View::Logo => (283., false), View::App => (251., true), View::Go => (237., false), _ => (0., false) } }
}

/// A sheet of ours in the place of a menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Card { Folder, Server, Keys, About, Volume }

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Act {
    #[default]
    Nothing,
    /// For `menus::order`.
    Order(String),
    Launch(String, Option<&'static str>),
    Small(&'static str),
    Settings(Option<&'static str>),
    /// For `menus::ask_for`: a question first.
    Ask(&'static str),
    Sleep, Lock, Saver, Mission,
    /// One action for many windows, and what to say when none and when only some of them did it. The last one ends in front.
    Windows(Vec<i64>, &'static str, &'static str, &'static str),
    Reveal(String),
    Top(i64, bool),
    Card(Card),
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub label: String,
    /// A name of `vt_draw::glyph`, laptop, cog, house, people, or "screen:…": a small screen with windows, x, y, width and height of each in percent.
    pub sign: &'static str,
    /// A small picture of this file.
    pub file: Option<String>,
    pub keys: String,
    /// It is there but can do nothing now.
    pub off: bool,
    /// A line that is a switch.
    pub on: Option<bool>,
    /// The lines of the menu that opens beside it.
    pub sub: Option<Vec<Line>>,
    pub act: Act,
    /// Said when the act fails without a sentence of its own.
    pub sorry: &'static str,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Line { Rule, Head(&'static str), Item(Entry) }
use Line::{Head, Item, Rule};

fn item(label: impl Into<String>, act: Act, sorry: &'static str) -> Entry { Entry { label: label.into(), act, sorry, ..Entry::default() } }
fn sub(label: &str, lines: Vec<Line>) -> Entry { Entry { label: label.into(), sub: Some(lines), ..Entry::default() } }
impl Entry {
    fn sign(self, sign: &'static str) -> Entry { Entry { sign, ..self } }
    fn keys(self, keys: &str) -> Entry { Entry { keys: keys.into(), ..self } }
    fn off(self, off: bool) -> Entry { Entry { off, ..self } }
    fn on(self, on: bool) -> Entry { Entry { on: Some(on), ..self } }
}

// ---------- who is in front ----------
/// A window of our own Finder: it is told what to do in words, no keys are pressed.
fn is_ours(w: &WindowInfo) -> bool { w.aumid == vt_win::FINDER_ID }
/// Our settings: a window with little to do in it.
pub fn is_settings(w: Option<&WindowInfo>) -> bool { w.is_some_and(|w| w.aumid == "MacIntoPc.Settings") }
fn file_of(exe: &str) -> &str { exe.rsplit(['\\', '/']).next().unwrap_or(exe) }
/// Our Finder, Explorer and the bare desktop are the Finder.
pub fn is_finder(w: Option<&WindowInfo>) -> bool { w.is_none_or(|w| is_ours(w) || file_of(&w.exe).eq_ignore_ascii_case("explorer.exe")) }
pub fn name_of(w: Option<&WindowInfo>) -> String {
    match w {
        Some(w) if !is_finder(Some(w)) => [&w.app_name, &w.title].into_iter().find(|s| !s.is_empty()).cloned().unwrap_or_else(|| "App".into()),
        _ => "Finder".into(),
    }
}
/// Windows of the same app as the one in front.
fn same(front: Option<&WindowInfo>, w: &WindowInfo) -> bool {
    match front {
        Some(f) if !is_finder(front) => if f.target.is_empty() { w.app_name == f.app_name } else { w.target == f.target },
        _ => is_finder(Some(w)),
    }
}

/// What the lists depend on. `finder`, `mission`, `welcomed` and the rest of the settings as they are now.
#[derive(Clone, Debug)]
pub struct Now {
    pub front: Option<WindowInfo>,
    pub windows: Vec<WindowInfo>,
    pub finder: bool,
    pub mission: bool,
    /// Before the button Start of the welcome some things do not run yet.
    pub waits: bool,
    /// Ctrl+Alt+Esc is ours.
    pub force_key: bool,
    /// The user of this PC.
    pub who: String,
    /// Name and path of the last files.
    pub recents: Vec<(String, String)>,
    /// The program in front makes sound.
    pub sound: bool,
    /// Its window stays above the others.
    pub top: bool,
    /// Something lies in the Trash.
    pub trash: bool,
}

// ---------- the words of menus.js ----------
/// Name, what it does, shortcut, sign.
type Said = (&'static str, &'static str, &'static str, &'static str);
/// Between two groups, and a small head.
const R: Said = ("", "", "", "");
const FILE: &[Said] = &[
    ("New Window", "do:new-window", "Ctrl+N", ""), ("New Tab", "do:new-tab", "Ctrl+T", ""), ("Open\u{2026}", "do:open", "Ctrl+O", ""), R,
    ("Close Window", "do:close-window", "Alt+F4", ""), ("Save", "do:save", "Ctrl+S", ""), ("Save As\u{2026}", "do:save-as", "Ctrl+Shift+S", ""), R,
    ("Print\u{2026}", "do:print", "Ctrl+P", ""),
];
const NEW_WINDOW: Said = ("New Finder Window", "go:window", "", "");
/// File Explorer in front: it hears keys.
const EXPLORER_NEW: Said = ("New Finder Window", "do:new-window", "Ctrl+N", "");
const EXPLORER_FILE: &[Said] = &[
    ("New Folder", "do:new-folder", "Ctrl+Shift+N", ""), ("New Tab", "do:new-tab", "Ctrl+T", ""), ("Close Window", "do:close-window", "Alt+F4", ""), R,
    ("Get Info", "do:get-info", "Alt+Enter", ""), R, ("Move to Trash", "do:to-bin", "Del", "bin"),
];
/// Our own Finder in front, or the desktop.
const FINDER_FILE: &[Said] = &[
    NEW_WINDOW, ("New Folder", "tell:new-folder", "Ctrl+Shift+N", ""), ("New Tab", "tell:new-tab", "Ctrl+T", ""), ("Open", "tell:open", "Ctrl+O", ""),
    ("Close Tab", "tell:close-tab", "Ctrl+W", ""), ("Close Window", "do:close-window", "Alt+F4", ""), R,
    ("Get Info", "tell:get-info", "Ctrl+I", ""), ("Rename", "tell:rename", "Enter", ""), ("Duplicate", "tell:duplicate", "Ctrl+D", ""), ("Quick Look", "tell:preview", "Space", ""), R,
    ("Move to Trash", "tell:to-bin", "Del", "bin"), R, ("Find\u{2026}", "tell:find", "Ctrl+F", ""),
];
const FINDER_EDIT: &[Said] = &[
    ("Undo", "tell:undo", "Ctrl+Z", ""), R,
    ("Cut", "tell:cut", "Ctrl+X", ""), ("Copy", "tell:copy", "Ctrl+C", ""), ("Paste", "tell:paste", "Ctrl+V", ""), ("Select All", "tell:select-all", "Ctrl+A", ""),
];
const EDIT: &[Said] = &[
    ("Undo", "do:undo", "Ctrl+Z", ""), ("Redo", "do:redo", "Ctrl+Y", ""), R,
    ("Cut", "do:cut", "Ctrl+X", ""), ("Copy", "do:copy", "Ctrl+C", ""), ("Paste", "do:paste", "Ctrl+V", ""), ("Select All", "do:select-all", "Ctrl+A", ""), R,
    ("Find\u{2026}", "do:find", "Ctrl+F", ""), R, ("Emoji & Symbols", "do:emoji", "Win+.", ""),
];
const SCREEN: &[Said] = &[("Reload", "do:reload", "F5", ""), ("Enter Full Screen", "do:full-screen", "F11", ""), R, ("Show Desktop", "do:show-desktop", "Win+D", "")];
const VIEW: &[Said] = &[("Zoom In", "do:zoom-in", "Ctrl++", ""), ("Zoom Out", "do:zoom-out", "Ctrl+-", ""), ("Actual Size", "do:actual-size", "Ctrl+0", ""), R];
const FINDER_VIEW: &[Said] = &[
    ("as Icons", "tell:as-icons", "Ctrl+1", ""), ("as List", "tell:as-list", "Ctrl+2", ""), ("as Columns", "tell:as-columns", "Ctrl+3", ""), ("as Gallery", "tell:as-gallery", "Ctrl+4", ""), R,
    ("Show Sidebar", "tell:sidebar", "", ""), ("Show Path Bar", "tell:path-bar", "", ""), ("Show Status Bar", "tell:status-bar", "", ""), ("Show Preview", "tell:preview-pane", "Ctrl+Shift+P", ""),
    ("Show Hidden Files", "tell:hidden", "Ctrl+Shift+.", ""), R, ("Enter Full Screen", "do:fill-screen", "", ""), R, ("Show Desktop", "do:show-desktop", "Win+D", ""),
];
const EXPLORER_VIEW: &[Said] = &[
    ("as Icons", "do:as-icons", "Ctrl+Shift+2", ""), ("as List", "do:as-list", "Ctrl+Shift+6", ""), ("as Columns", "do:as-columns", "Ctrl+Shift+5", ""), R, ("Show Preview", "do:preview", "Alt+P", ""), R,
];
const FINDER_STEPS: &[Said] = &[("Back", "tell:back", "Ctrl+[", ""), ("Forward", "tell:forward", "Ctrl+]", ""), ("Enclosing Folder", "tell:up", "Ctrl+Up", ""), R];
const EXPLORER_STEPS: &[Said] = &[("Back", "do:back", "Alt+Left", ""), ("Forward", "do:forward", "Alt+Right", ""), ("Enclosing Folder", "do:up", "Alt+Up", ""), R];
const PLACES: &[Said] = &[
    ("Recents", "go:recents", "", "clock"), ("Documents", "go:documents", "", "file"), ("Desktop", "go:desktop", "", "dock"), ("Downloads", "go:downloads", "", "download"),
    ("Home", "go:home", "", "house"), ("Computer", "go:computer", "", "laptop"), ("Network", "go:network", "", "globe"), ("Shared", "go:shared", "", "people"),
    ("Applications", "go:applications", "", "apps"), ("Trash", "go:trash", "", "bin"), R,
];
const LEFT: &str = "screen:0,0,46,100";
const MOVE: &[Said] = &[
    ("", "Halves", "", ""), ("Left", "do:left-side", "", LEFT), ("Right", "do:right-side", "", "screen:54,0,46,100"), ("Top", "do:top-side", "", "screen:0,0,100,44"), ("Bottom", "do:bottom-side", "", "screen:0,56,100,44"), R,
    ("", "Quarters", "", ""), ("Top Left", "do:top-left", "", "screen:0,0,46,44"), ("Top Right", "do:top-right", "", "screen:54,0,46,44"), ("Bottom Left", "do:bottom-left", "", "screen:0,56,46,44"),
    ("Bottom Right", "do:bottom-right", "", "screen:54,56,46,44"), R,
    ("", "Arrange", "", ""), ("Left & Right", "do:left-right", "", "screen:0,0,46,100;54,0,46,100"), ("Right & Left", "do:right-left", "", "screen:0,0,46,100;54,0,46,100"),
    ("Top & Bottom", "do:top-bottom", "", "screen:0,0,100,44;0,56,100,44"), ("Quarters", "do:quarters", "", "screen:0,0,46,44;54,0,46,44;0,56,46,44;54,56,46,44"), R,
    ("Return to Previous Size", "do:previous-size", "", ""),
];
const WINDOW: &[Said] = &[
    ("Minimize", "do:minimize", "Win+Down", ""), ("Zoom", "do:zoom", "Win+Up", ""), ("Fill", "do:fill", "", "screen:0,0,100,100"), ("Center", "do:center", "", "screen:22,20,56,60"), R,
];

/// Lines for the window in front. If another one is in front by the time a line is chosen, nothing happens.
fn said(list: &[Said], front: Option<&WindowInfo>) -> Vec<Line> {
    list.iter().map(|&(label, what, keys, sign)| {
        if (label, what) == ("", "") { return Rule; }
        if label.is_empty() { return Head(what); }
        let e = if what.starts_with("go:") { item(label, Act::Order(what.into()), "That could not be opened.") } else {
            let word = what.strip_prefix("do:").unwrap_or(what);
            item(label, Act::Order(front.map_or(word.into(), |w| format!("{word}:{}", w.hwnd))), "That did not work.").off(front.is_none() && word != "show-desktop")
        };
        Item(e.keys(keys).sign(sign))
    }).collect()
}

// ---------- the menus ----------
/// Which Finder the menus are for: ours (also on the desktop while folders open in it), Explorer, or none.
#[derive(PartialEq)]
enum Sort { Ours, Explorer, Other }
impl Now {
    fn front(&self) -> Option<&WindowInfo> { self.front.as_ref() }
    fn sort(&self) -> Sort {
        match self.front() { Some(w) if is_ours(w) => Sort::Ours, None if self.finder => Sort::Ours, w if is_finder(w) => Sort::Explorer, _ => Sort::Other }
    }
    /// The lines of a menu. The tray has none of these: its lines are its icons.
    pub fn lines(&self, v: View) -> Vec<Line> {
        match v { View::Logo => self.logo(), View::App => self.app(), View::File => self.file(), View::Edit => self.edit(), View::View => self.view(), View::Go => self.go(), View::Window => self.window(), View::Help => self.help(), _ => vec![] }
    }

    fn logo(&self) -> Vec<Line> {
        let open = |label: &str, target: &str, sorry| item(label, Act::Launch(target.into(), None), sorry);
        let name: Vec<&str> = self.who.split_whitespace().take(2).collect();
        let files = if self.recents.is_empty() { vec![Item(item("No Recent Items", Act::Nothing, "").off(true))] } else {
            std::iter::once(Head("Documents")).chain(self.recents.iter().take(10).map(|(name, path)| Item(Entry { file: Some(path.clone()), ..item(name, Act::Launch(path.clone(), None), "That file could not be opened.") }))).collect()
        };
        vec![
            Item(item("About This PC", Act::Small("about"), "About This PC could not open.").sign("laptop")), Rule,
            Item(item("System Settings\u{2026}", Act::Settings(None), "System Settings could not open.").sign("cog")),
            Item(open("App Store", "ms-windows-store:", "App Store could not open.").sign("store")), Rule,
            Item(sub("Recent Items", files)), Rule,
            Item(item("Force Quit\u{2026}", Act::Small("force"), "Force Quit could not open.").keys(if self.force_key { "Ctrl+Alt+Esc" } else { "" })), Rule,
            Item(item("Sleep", Act::Sleep, "Windows did not go to sleep.")),
            Item(item("Restart\u{2026}", Act::Ask("restart"), "Windows did not restart.")),
            Item(item("Shut Down\u{2026}", Act::Ask("shutdown"), "Windows did not shut down.")), Rule,
            Item(item("Lock Screen", Act::Lock, "Windows did not lock.").keys("Win+L")),
            Item(item(format!("Log Out{}{}\u{2026}", if name.is_empty() { "" } else { " " }, name.join(" ")), Act::Ask("signout"), "Windows did not sign out.")), Rule,
            Item(sub("Mac_into_pc", vec![
                Item(open("Windows Settings\u{2026}", "ms-settings:", "Windows Settings could not open.")),
                Item(item("Start Screen Saver", Act::Saver, "The screen saver did not start.").off(self.waits)), Rule,
                Item(item("Quit Mac_into_pc\u{2026}", Act::Ask("quit"), "Mac_into_pc could not quit.")),
            ])),
        ]
    }

    /// Its windows, whether minimised or not. The one in front is always among them.
    fn own(&self) -> Vec<&WindowInfo> {
        let mut own: Vec<&WindowInfo> = self.windows.iter().filter(|w| same(self.front(), w)).collect();
        own.extend(self.front().filter(|f| !own.iter().any(|w| w.hwnd == f.hwnd)));
        own
    }
    pub fn count(&self) -> usize { self.own().len() }
    fn app(&self) -> Vec<Line> {
        let (front, finder, name) = (self.front(), is_finder(self.front()), name_of(self.front()));
        let exe = front.map_or("", |w| w.exe.as_str());
        let own = self.own();
        let ids = |all: &[&WindowInfo]| all.iter().map(|w| w.hwnd).collect::<Vec<_>>();
        let others: Vec<_> = self.windows.iter().filter(|w| !same(front, w) && !w.minimized).collect();
        let open: Vec<_> = own.iter().copied().filter(|w| !w.minimized).collect();
        let hidden: Vec<_> = self.windows.iter().filter(|w| w.minimized).collect();
        // Programs that open their settings with Ctrl and comma.
        const COMMA: [&str; 7] = ["code.exe", "cursor.exe", "windowsterminal.exe", "slack.exe", "discord.exe", "obsidian.exe", "ms-teams.exe"];
        let comma = exe.contains(['\\', '/']) && COMMA.contains(&file_of(exe).to_lowercase().as_str());
        let settings = match front {
            _ if finder => Some(item("Settings\u{2026}", if self.finder { Act::Settings(Some("Finder")) } else { Act::Launch("control.exe".into(), Some("folders")) }, "The settings of the Finder could not open.")),
            Some(w) if comma => Some(item("Settings\u{2026}", Act::Order(format!("settings:{}", w.hwnd)), "The settings could not open.").keys("Ctrl+,")),
            _ => None,
        };
        // Windows keeps the folder of the apps from the Store closed.
        let packaged = exe.is_empty() || is_settings(front) || exe.replace('/', "\\").to_lowercase().contains("\\windowsapps\\");
        // What the Mac does not have in this menu.
        let mut services = vec![];
        if self.sound { services.extend([Item(item("Volume\u{2026}", Act::Card(Card::Volume), "The volume of this app did not change.")), Rule]); }
        if let Some(w) = front { services.push(Item(item("Keep on Top", Act::Top(w.hwnd, !self.top), "That window could not be kept on top.").on(self.top))); }
        if !packaged && !finder { services.push(Item(item("Show in Finder", Act::Reveal(exe.into()), "That file could not be shown."))); }
        // Everything that was hidden comes back; the app in front stays in front.
        let all: Vec<_> = hidden.iter().copied().chain(front.filter(|w| !w.minimized)).collect();

        let mut l = vec![Item(item(format!("About {name}"), Act::Card(Card::About), "")), Rule];
        if let Some(s) = settings { l.extend([Item(s.sign("cog")), Rule]); }
        if finder { l.extend([Item(item("Empty Trash\u{2026}", Act::Ask("empty-trash"), "The Trash could not be emptied.").off(!self.trash)), Rule]); }
        l.extend([
            Item(sub("Services", services.clone()).off(services.is_empty())), Rule,
            Item(item(format!("Hide {name}"), Act::Windows(ids(&open), "minimize", "This app could not be hidden.", "Some of its windows could not be hidden."), "").off(open.is_empty())),
            Item(item("Hide Others", Act::Windows(ids(&others), "minimize", "The other apps could not be hidden.", "Some windows could not be hidden."), "").off(others.is_empty())),
            Item(item("Show All", Act::Windows(ids(&all), "focus", "The windows could not be shown.", "Some windows could not be shown."), "").off(hidden.is_empty())),
        ]);
        // The keys close one window only.
        if !finder { l.extend([Rule, Item(item(format!("Quit {name}"), Act::Windows(ids(&own), "close", "This app did not quit.", "Some of its windows did not close."), "").keys(if own.len() == 1 { "Alt+F4" } else { "" }))]); }
        l
    }

    fn file(&self) -> Vec<Line> {
        let f = self.front();
        match self.sort() {
            Sort::Ours => said(FINDER_FILE, f),
            // Nobody in front: no window to press Ctrl+N in.
            Sort::Explorer => [said(&[if self.finder || f.is_none() { NEW_WINDOW } else { EXPLORER_NEW }], f), said(EXPLORER_FILE, f)].concat(),
            // Our settings: the window has one size, and nothing in it to open, save or print.
            Sort::Other if is_settings(f) => said(&[("Close Window", "do:close-window", "Alt+F4", "")], f),
            Sort::Other => said(FILE, f),
        }
    }
    fn edit(&self) -> Vec<Line> { said(if self.sort() == Sort::Ours { FINDER_EDIT } else { EDIT }, self.front()) }
    fn view(&self) -> Vec<Line> {
        let f = self.front();
        match self.sort() { Sort::Ours => said(FINDER_VIEW, f), Sort::Explorer => [said(EXPLORER_VIEW, f), said(SCREEN, f)].concat(), Sort::Other => [said(VIEW, f), said(SCREEN, f)].concat() }
    }
    fn go(&self) -> Vec<Line> {
        let f = self.front();
        let mut l = said(match self.sort() { Sort::Ours => FINDER_STEPS, Sort::Explorer => EXPLORER_STEPS, Sort::Other => &[] }, f);
        l.extend(said(PLACES, f));
        // The folders of the recent files.
        let mut paths: Vec<&str> = vec![];
        for (_, p) in &self.recents { let p = p.rfind('\\').map_or(p.as_str(), |i| &p[..i]); if !paths.contains(&p) { paths.push(p); } }
        let folders: Vec<Line> = paths.into_iter().filter(|p| p.chars().count() > 3).take(10)
            .map(|p| Item(item(p.rsplit('\\').next().unwrap_or(p), Act::Order(format!("to:{p}")), "That folder could not be opened.").sign("folder"))).collect();
        l.extend([
            Item(sub("Recent Folders", if folders.is_empty() { vec![Item(item("No Recent Folders", Act::Nothing, "").off(true))] } else { folders })), Rule,
            Item(item("Go to Folder\u{2026}", Act::Card(Card::Folder), "")), Item(item("Connect to Server\u{2026}", Act::Card(Card::Server), "")),
        ]);
        l
    }
    fn window(&self) -> Vec<Line> {
        let f = self.front();
        let mission = Item(item("Mission Control", Act::Mission, "Mission Control could not open.").keys(if self.mission { "Win+Tab" } else { "" }).off(self.waits));
        let mut l = vec![];
        if !is_settings(f) {
            l.extend(said(WINDOW, f));
            l.push(Item(sub("Move & Resize", said(MOVE, f)).sign(LEFT).off(f.is_none())));
            l.extend(said(&[if self.sort() == Sort::Ours { ("Full Screen", "do:fill-screen", "", "expand") } else { ("Full Screen", "do:full-screen", "F11", "expand") }, R, ("Bring All to Front", "do:bring-all", "", ""), R], f));
        }
        l.push(mission);
        // By age and not by who is in front, so that the lines do not change places.
        let mut own: Vec<&WindowInfo> = self.windows.iter().filter(|w| same(f, w)).collect();
        own.sort_by_key(|w| w.hwnd);
        if !own.is_empty() { l.push(Rule); }
        l.extend(own.into_iter().map(|w| {
            let label = if w.title.is_empty() { &w.app_name } else { &w.title };
            Item(item(label, Act::Windows(vec![w.hwnd], "focus", "That window could not come to the front.", ""), "").keys(if w.minimized { "Minimized" } else { "" }).on(f.is_some_and(|f| f.hwnd == w.hwnd)))
        }));
        l
    }
    fn help(&self) -> Vec<Line> {
        let keys = Item(item("Keyboard Shortcuts of Mac_into_pc", Act::Card(Card::Keys), ""));
        if is_settings(self.front()) { return vec![keys]; }
        let name = name_of(self.front());
        let q = if name == "Finder" { "Windows File Explorer help".into() } else { format!("{name} Windows help") };
        let target = format!("https://www.google.com/search?q={}", percent_encoding::utf8_percent_encode(&q, COMPONENT));
        vec![Item(item(format!("{name} Help"), Act::Launch(target, None), "The browser did not open.")), Rule, keys]
    }
}
/// As `encodeURIComponent` does it.
const COMPONENT: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'.').remove(b'!').remove(b'~').remove(b'*').remove(b'\'').remove(b'(').remove(b')');

/// The keys of Mac_into_pc, for the sheet in the place of the Help menu. `on`: these settings.
#[derive(Clone, Copy, Debug)]
pub struct Keys { pub win_key: bool, pub space: bool, pub shots: bool, pub force: bool, pub switcher: bool, pub mission: bool }
pub fn shortcuts(on: Keys) -> Vec<(&'static str, &'static str)> {
    let mut l = vec![("Search", if on.win_key { "Windows key" } else { "Alt+Space" })];
    if on.space { l.push(("Quick Look", "Space")); }
    if on.shots { l.extend([("Picture of the Screen", "Alt+Shift+3"), ("Picture of an Area", "Alt+Shift+4"), ("Screenshot Bar", "Alt+Shift+5")]); }
    l.extend([("Next Menu", "Right"), ("Close a Menu", "Esc")]);
    if on.force { l.push(("Force Quit", "Ctrl+Alt+Esc")); }
    if on.switcher { l.push(("Next App", "Alt+Tab")); }
    if on.mission { l.push(("Mission Control", "Win+Tab")); }
    l
}

#[cfg(test)]
#[path = "lists_tests.rs"]
mod tests;
