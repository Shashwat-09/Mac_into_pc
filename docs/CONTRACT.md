# Mac_into_pc: shared contract

Mac_into_pc is our own Windows 11 desktop shell: a menu bar, a dock ("the shelf"), search, a control panel, an app grid and file previews.
Own work only: never copy code, art, icons or text from Apple or from other desktop programs.

## Look
One idea: a lit display case. **On = lit, off = unlit**, and the light colour (`--lit`) comes from the user's wallpaper.
- The dock is a plate of glass. Under a running app there is one dot for each window (three at most); under the app in front a short bar. The marks need 3:1, so no small text stands straight on the plate.
- DESIGN.md has the present look. Where the two differ, DESIGN.md and the second round below are right.
- Type and signs: DESIGN.md. Signs come from our own font (tools/symbols, ui/fonts/Symbols.ttf) through icons.js; the Windows icon font is only the fallback.
- Three skins on <html data-skin>: `glass` (translucent), `smoke` (dark tinted, less see-through), `solid` (opaque). Light and dark on <html data-theme>.
- Text contrast at least 4.5:1 against the panel in every skin and theme. Motion 120-180 ms, none when prefers-reduced-motion.
- Sentence case labels, plain words. Every control reachable by keyboard with a visible focus ring; icon-only buttons have aria-label.

## UI files (vanilla HTML/CSS/ES modules, no build step, no inline <script>, no external URLs)
Shared, READ ONLY for everybody: `ui/tokens.css`, `ui/bridge.js`, `ui/icons.js`. Each screen = `<name>.html` + `<name>.css` + `<name>.js`.

| window label | file | size (css px) | notes |
|---|---|---|---|
| menubar | menubar.html | full width x 30 | transparent window at top edge |
| panel | panel.html | sheet as wide as `panel_width` in windows_ui.rs says (menus 244, `window` 446, `tray` and `app` 280, `notes` 344; `control`, `today`, `weather` by style: mac 292, horizon 360, aurora and deck 316), height set by `resize_me`; the window is a little larger, for the shadow | glass drawn by `glass.js` from a picture of what is behind it, no acrylic; views `control`, `today`, `weather`, `sound`, `logo`, `app`, `tray` |
| dock | dock.html | full width x 760, bottom edge, never over the menu bar | transparent, click-through except the rects sent with `hot_rects`; menus, tooltips and folder stacks are drawn inside this window |
| launchpad | launchpad.html | full screen | |
| search | search.html | height set by `resize_me`; the window is a little larger than its sheet, for the shadow | the same glass as the panel |
| quicklook | quicklook.html | sized by the app | normal rounded window, no title bar; `data-tauri-drag-region` on its header |
| settings | settings.html | 740 x 690, at least 560 x 420 | no title bar; header has `data-tauri-drag-region` |

## Commands (`call(name, args)` from bridge.js). JSON field names are exactly the Rust ones (snake_case).
- `get_settings()` -> Settings; `set_settings({patch})` -> Settings
- `status()` -> Status (vt-system); `ethernet`: true with a network cable connected, false without one, null when the PC has no socket. `set_control({name, value})`, name: `volume` 0-100, `muted`, `brightness` 0-100, `wifi`, `bluetooth`, `dark`, `awake` (booleans), `media` "playpause"|"next"|"prev", `power` "lock"|"sleep"|"signout"|"restart"|"shutdown"
- `wifi_networks({scan})` -> {state: none|stopped|off|refused|on, busy, ethernet (as in `status`), nets: [{name, bars (1-4), secure, known, connected}]}, each name once, in the order to show; `scan`: Windows looks anew, what it finds is in the answers some seconds later; `stopped`: the Wi-Fi service of Windows does not run; `refused`: Location is off. `wifi_join({name})` starts to connect with the saved profile of Windows, an error for a network without one; whether it worked is seen in the list. No command takes a password
- `windows()` -> WindowInfo[]; `front()` -> WindowInfo|null; `window_action({hwnd, action})`, action `focus`|`minimize`|`close`|`toggle`; `show_desktop()`
- `launch({target, args?})`; `reveal({path})` shows the file in Explorer
- `dock_items()` -> DockItem[]; `dock_pin({target, name, kind})` (a folder may be `shell:Downloads`); `dock_unpin({id})`; `dock_reorder({ids})`
- `folder_items({path, limit})` -> Item[]
- `search({q})` -> Hit[]; `apps()` -> AppEntry[]
- `quicklook({path})` opens the preview; `quicklook_current()` -> Preview|null (with `opens_with`: name of the default program, or null)
- `open_panel({view, x})` toggles the panel under css-x `x`; `panel_current()` -> view|null, for a panel page that starts after it was opened; `open_window({name, page?})` (`page`: a page of the settings by its name; `settings_page()` -> it once, event `settings-page`; `setting-refused {keys, message}` when Windows did not take one; `parts_idle()` and event `parts-idle` -> {key: why} of what is switched on but does not run; `menu_word()` -> what the menu bar has to say once), name `search`|`launchpad`|`settings`; `close_me()`; `resize_me({w, h})`
- `hot_rects({rects, plate?})` rects = [{x,y,w,h}] in css px of the calling window: where it takes the mouse. `plate` {x,y,w,h}, only from the dock: its plate at rest, sent also while the dock is away (an open fan sends its pictures and names one by one; the air between them belongs to the window below)
- `look()` -> Look; `quit()`

DockItem = `{id, name, target, kind: "app"|"folder", pinned: bool, windows: WindowInfo[]}` (order = screen order; running unpinned apps come after the pinned apps, folders last)
WindowInfo, Hit, AppEntry, Status, Item, Preview: see the Rust structs in crates/*/src/lib.rs.
Look = `{accent: [r,g,b], bar_color: [r,g,b]|null, dark: bool, scale: number, wallpaper: number}`; `wallpaper` is one higher for every new picture; `bar_color` is set while a maximized window is in front.
Settings = `{theme:"auto"|"light"|"dark", skin:"glass"|"smoke"|"solid", accent:"wallpaper"|"#rrggbb", hide_taskbar:bool, win_key:bool, space_preview:bool, autostart:bool, magnify:bool, icon_size:36-72, dock_hide:"never"|"maximized"|"always", clock24:bool, clock_seconds:bool, welcomed:bool, pins:[{id,name,target,kind}]}`
Defaults: auto, glass, wallpaper, false, false, true, false, true, 48, "maximized", false, false, false.

## Events (`on(name, fn)`; names use only a-z and -)
`settings-changed` Settings | `look-changed` Look | `windows-changed` null | `front-changed` WindowInfo|null | `status-changed` Status | `panel-view` {view: "logo"|"control"|"app"|null} (sent to ALL windows; null when the panel hides) | `search-open` null | `launchpad-open` null | `quicklook-changed` (payload null every time the quick look window hides, so sound and video stop) Preview | `dock-show` bool (slide in/out) | `pointer-out` null (to the menubar or dock window, once, when the mouse leaves all its hot rects: WebView2 may not fire mouseleave) | `dismiss` null (to the dock only, while it has more than one hot rect: a mouse button went down outside its hot rects, or Esc was pressed anywhere)

## Pictures (use the helpers in bridge.js, never build these by hand)
`http://vt.localhost/icon?target=..&size=..`, `/thumb?path=..&size=..`, `/file?v=..` (the file now in quick look, supports Range), `/wallpaper?blur=1` (pages may add `&v=<number>` to any picture URL to get a fresh copy: ignore it)

## Rust rules
- Edition 2021, `windows` 0.62.2 (its source is in ~/.cargo/registry/src/*/windows-0.62.2: grep there for exact signatures instead of guessing).
- Keep every public signature in the stubs. Extra private helpers and modules are fine. No `unwrap()` on anything Windows returns; free every handle, COM object and hook.
- Build one crate at a time while you work on it: `cargo build -p <crate>`.

**File type safety for `/file`:** send the Content-Type from a fixed list by extension (`.pdf` is always `application/pdf`), never sniff, never send HTML, SVG or script types as such (use `text/plain`), and always add `X-Content-Type-Options: nosniff`. A renamed HTML file must never run in our pages.

**Keyboard:** the menu bar and the dock never take the keyboard focus, like the Windows clock area. Everything in them can also be reached from search, the app grid, settings or Windows' own shortcuts. Search opens with the Windows key when that setting is on, and with Alt + Space when it is off.

**Icon pictures and the dock:** `/icon` answers with `Access-Control-Allow-Origin` set to our own page address only, so the dock can measure the empty rows under an icon. No other picture URL sends it.


# Second round: glass, tray, sound, weather, screenshots, grid

Types are in the named Rust files; JSON field names are the Rust field names.

## Popups
- `panel-view` (event) and `panel_current` (command): `{ view, glass: { v, x, y, w, h } | null, room }`, or `{ view: null }` when the panel closes. `search-open` (event): the same with view "search"; `{ view: null }` when it closes.
- `glass`: the picture is at `http://vt.localhost/backdrop?v=<v>`; x, y, w, h in css px from the top left corner of the window. `room`: greatest height of the sheet.
- The window is larger than the sheet: 6 px above, 30 px at the sides, 44 px below. `resize_me(w, h)` takes the size of the sheet.
- `open_panel(view, x)`: views as in the table of windows. x = left edge of the sheet in css px; `control`, `today`, `weather` and `notes` stand 14 from the right edge of the screen, the others under their title or sign. Inside the panel: `sound`, through ctx.go.
- After `view: null` the window stays 130 ms for the fade.

## Pictures (all `http://vt.localhost`, no-store, CORS for our own pages)
`/backdrop?v=`, `/peek?hwnd=&v=` (JPEG of a window, up to 520 px wide; 404 when there is none), `/tray?id=&v=` (PNG), `/shot?which=screen|card&v=` (PNG).

## Commands
- `grid_get()` → Grid, `grid_set(grid)` → Grid as saved (app/src/grid.rs)
- `window_top(hwnd)` → bool, `set_window_top(hwnd, on)`, `bin_state()` → { items, bytes } (app/src/peek.rs)
- `sound_apps()` → AppSound[], `sound_set_app(id, level | null, muted | null)`, `sound_outputs()` → Output[], `sound_set_output(id)` (crates/vt-system/src/mixer.rs)
- `tray_items()` → TrayIcon[], `tray_click(id, button: left | right | double)` (crates/vt-win/src/tray.rs)
- `weather_now()` → Weather | null, `weather_find(q)` → Place[] (crates/vt-search/src/weather.rs)
- `shot_begin(mode: screen | area | bar, copy)` (`bar`: Alt+Shift+5, everything, a window or an area is chosen there), `shot_current()` → Overlay | null = { v, copy, w, h, bar, windows: [{ title, x, y, w, h }] } (`bar`: with the bar; `windows`: those that can be chosen, front to back, css px, empty without the bar), `shot_take(area | null, copy, wait?)` (`wait`: seconds until the picture is taken, 10 at most, of the screen as it is then), `shot_card()` → Card | null, `shot_action(what: open | reveal | copy | close)` (app/src/shots.rs)

## Events
`tray-changed` (TrayIcon[]), `weather-changed` (Weather | null), `bin-changed` ({ items, bytes }), `shot-open` (Overlay), `shot-card` (Card | null).

## Settings, new
`tray` bool = true, `bar_numbers` bool = false, `screenshots` bool = true, `dock_date` bool = true, `dock_bin` bool = true, `weather_place` Place | null = null, `fahrenheit` bool = false.

## Search hits, new kinds

A hit of a file has optional `modified` (Unix seconds) and `size` (bytes).
`weather` (title "21° in Rajkot", subtitle, target ""): opens the weather panel. `time` (title "14:05 in London", target = the text to copy). `toggle` (title "Turn dark mode off", subtitle "Mac_into_pc", target "name=value" for set_control, for example "dark=false"; allowed names: dark, awake, muted, wifi, bluetooth, and lock, which is no switch: `lock=true` calls `lock_begin`).

# Third round: the Mac look
DESIGN.md is new and binding. `Settings` fields: see `app/src/settings.rs` (`control_style` mac|horizon|aurora|deck, `banners` mac|top_right|windows, `note_stacks`, `icon_style` default|dark|clear|tinted, `icon_pack` "auto"|""|folder, `icon_tiles`, `icon_custom` {target: path}, `apps_style` window|full (the older `apps_view` is not read), `app_menus`, `genie`, `lights`, `island`). Accent default "#0088ff".

## Popups
- `ui/glass.js`: one canvas draws one sheet or, with `.sheet.loose`, every `.cell` in it (32 at most, radius from css). `draw()` when cells came or went, `move()` when they only moved. `soft`: the blur in css px (27); `fit`: dark glass by measured numbers in place of the tint (`GLASS` in ui/apps.js).
- Panel views (`open_panel(view, x)`, event `panel-view {view, glass, room}`): logo, app, file, edit, view, go, window, help, control, today, weather, tray, notes. A view returns `{ node, width?, loose?, menu?, events?, stop?, keys? }` and gets `ctx { view, room, go, again, draw, move }`: see `ui/panel.js`.
- `apps.html`: window "apps", event `apps-open {view: "apps"|null, glass, room}`; opened by `open_window {name: "launchpad"}` when `apps_style` is "window", 844x616 with its capsule, on small screens at most 58 % of the width and 62 % of the height, lower by whole rows (`apps_place`; `room` is that height). `banner.html`: window "banner", never has the focus, event `note-banner {view: "banner"|null, note?, glass, room}`; the page answers with `resize_me` and closes with `close_me`. Both use `ui/popup.js`.

## Commands
- `icon_packs() -> [{name, path}]`, `icon_set {target, path|null}`.
- `notes() -> {access: allowed|denied|ask, items: [{id, app, app_id, title, body, time}]}` newest first; `notes_ask() -> access`; `note_open {id}`; `note_clear {id}`; `notes_clear {app_id|null}`; `banner_current() -> same as the event, or null`.
- `menu_do {what}`: see `app/src/menus.rs`. `island() -> {x, w}|null` css px in the menu bar. `dock_slots {slots: [{hwnds, x, y, w, h}]}` css px in the dock window. `dock_glass {plate: {x, y, w, h, r}|null, low, still} -> bool` the live blur of Windows under the dock's plate, css px in the dock window (`low`: so far below its place while the dock is away; `still`: reduced motion, no sliding or fading); false when this Windows makes none now. The event `dock-behind bool` is true when an app window lies behind its plate and Windows makes glass now.

## Events
`notes-changed` (same as `notes()`), `note-banner`, `apps-open`, `island-changed` ({x, w}|null).

## Pictures
`iconUrl(target, size)` gives the icon in the chosen style; build it anew after `settings-changed`. `packUrl(name, size)`: a picture by Mac name from the icon pack ("Finder", "Trash Empty", "Trash Full", "Launch Pad", "System Settings", "logo"), 404 without a pack: every page must have its own drawing for that case. `noteIconUrl(app_id)`.

- `search { q, kinds? }`: with `kinds` (for example `["file","folder"]`) up to nine hits of those kinds and no line for the web.
- `search_current`, `apps_current` -> what `search-open` and `apps-open` carry, `view` null while closed: for a page that starts later than its window.

# Fourth round: the whole Mac
A Finder, the Mac look for all windows, moving wallpaper, the screen with the clock, Mission Control, the app switcher. DESIGN.md has a chapter for each. Types and exact arguments are in the stub files named here; they are fixed, their insides are yours. A page keeps its sample answers in its own `sample.js`: `if (!live) (await import("./finder/sample.js"))` fills `samples` from bridge.js.

| part | Rust | page |
|---|---|---|
| Finder | crates/vt-files/src/{folder,places,ops}.rs, app/src/finder.rs | finder.html/.css/.js, ui/finder/* |
| files dropped on the Finder or the desktop | app/src/drops.rs: a drop target for every window that WebView2 makes, because the one of Tauri comes too early for them. Files that an archiver has unpacked into the temp folder get second names in `%TEMP%\mac_into_pc-drop` until the copy is done | |
| all windows | crates/vt-win/src/frames.rs, lights.rs, app/src/frames.rs, lights.rs | |
| pointers | crates/vt-win/src/cursor.rs, app/src/cursor.rs | |
| wallpaper | crates/vt-win/src/desk.rs, app/src/wallpaper.rs | wallpaper.html/.css/.js, ui/scenes/* |
| clock screen | app/src/saver.rs | saver.html/.css/.js |
| Mission Control | crates/vt-win/src/thumbs.rs, app/src/mission.rs | mission.html/.css/.js |
| app switcher | crates/vt-win/src/switchkeys.rs, app/src/switcher.rs | switcher.html/.css/.js |

- New settings (app/src/settings.rs): `finder`, `finder_view` icons|list|columns|gallery, `finder_hidden`, `frames`, `cursor`, `wallpaper`, `wallpaper_battery`, `saver_minutes`, `saver_lock`, `saver_scene`, `mission`, `switcher`. `hide_taskbar` is on by default now.
- Memory: every window is built with `.additional_browser_args(windows_ui::BROWSER)`, so all pages share one process (`--process-per-site`). A page must therefore never block: it would stop the others too. When that process ends, `revive.rs` makes the bars anew. Launchpad, Apps, Settings, Quick Look and the banner are destroyed 90 s after they were closed (`put_away`); their page must come up right from nothing each time. The moving scenes are drawn with at most 1.9 million pixels (`MOST` in ui/scenes/index.js).
- Finder windows are real windows "finder-1", "finder-2" (app/src/windows_ui.rs `open_finder`), page finder.html, transparent, own edge and shadow from Windows. App user model id `MacIntoPc.Finder`.
- Commands: `finder_open {path?}`, `finder_start` -> {path, select}, `finder_window {what: minimize|zoom|full|close}`, `folder_list {path, hidden}` -> Folder, `folder_find {path, q}` -> Entry[], `folder_places` -> Places, `folder_watch {path|null, also?: path[]}` (17 folders at most), `file_info {path}` -> Info, `file_do {what, paths, to?, name?}` -> new paths (what: open copy move trash rename new-folder duplicate clip-copy clip-cut clip-paste undo properties compress shortcut terminal put-back empty-trash eject open-with, and drop with `name` = `force` of the event: the volumes decide between copy and move when it is empty; the error "" means that the person cancelled), `file_drag {paths}` -> "copy"|"move"|"link"|"none".
- Events to one Finder window: `folder-changed` {path}; `finder-drop` {kind: over|drop|leave, x, y (css px), paths, copy: bool, force: copy|move|"", late} (no paths on leave; `late`: ms since the button went up, because an archiver unpacks first: the files go where they were let go, not into a folder that opened meanwhile); `finder-do` word from the menu bar: new-tab, close-tab, new-folder, get-info, to-bin, as-icons, as-list, as-columns, as-gallery, back, forward, up, find, undo, copy, cut, paste, select-all, duplicate, rename, preview, sidebar, hidden, go:<path>.
- `wallpaper_state` -> {what, v, moving, why}, event `wallpaper-changed`; `pick_file {kind: picture|film|both|folder}` -> path|null. Pictures: `filmUrl(v)`, `wallUrl(v)` in bridge.js.
- `saver_begin`, `saver_end`, `saver_state` -> {on, name, locks, battery, charging, scene, v, locale}, event `saver-changed`; `lock_picture`.
- `mission_open`, `mission_state` -> {open, turn, windows: [{hwnd, title, app_name, target, ours, x, y, w, h}], desks: [{id, name, now, windows}], area: {x, y, w, h}, screen: {w, h}}, event `mission-changed`; closed only {open, turn, windows: []}. `turn`: one higher with every answer, an older one counts no more. `now`: the desktop on the screen. `area`: what the menu bar and the dock leave free, css px. `windows` without the minimised ones; `ours`: it can be carried to another desktop. `mission_place {slots: [{hwnd, x, y, w, h}]}` (`hwnd` 0: the small live desktop; the first time the way takes 280 ms, later 230), `mission_drag {slot: {hwnd, x, y, w, h}}` a window follows the pointer until `mission_place` names it again, `mission_move {hwnd, id}` lays it on that desktop (an error for windows of other programs: Windows forbids it), `mission_close {hwnd|null}`, `mission_desk {id|null}` goes to that desktop of Windows (null: the present one, so it only closes), `mission_shot {hwnd}` -> JPEG of a window that `mission_state` names, else an error.
- `switcher_state` -> {open, at, apps: [{name, target, hwnds}], icon, gap, side, over, glass}, event `switcher-changed`; `switcher_pick {at, go}`. The Finder is always one of the apps; without a window its `hwnds` is empty, and `go` opens one. `icon`, `gap`, `side`, `over`: size of an icon, between two of them, padding of the sheet beside and above, css px that are whole pixels of the screen.
- Scenes: `ui/scenes/index.js` exports `SCENES = [{ id, name }]` and `async start(canvas, id, { fps, still, dark }) -> { stop(), pause(), resume() }`; `still` draws one frame only (for the small pictures in Settings). WebGL2, our own shaders, no pictures loaded.
- Everything new does nothing on the desktop in a `--safe` run, except pages of ours that are asked for by hand. Whatever changes something that outlives Mac_into_pc (pointers, edges of other windows) can be put back by a second process: `restore()`, `restore_all()`, called at start and by the helper after a crash.
- More words for `menu_do`: `tell:<word>[:hwnd]` (a word for the Finder window), `go:<place>`, `to:<path>`, `fill-screen`.

# Fifth round: everything looks like the Mac
Five switches, all on by default: `caps`, `folders`, `desktop`, `hud`, `glassy`.

| part | Rust | page |
|---|---|---|
| title strips | crates/vt-win/src/caps.rs, lights.rs, app/src/lights.rs | |
| folders open in the Finder | crates/vt-win/src/folders.rs, app/src/folders.rs, crates/vt-files/src/explorer.rs | |
| desktop icons | crates/vt-win/src/deskicons.rs, app/src/desktop.rs | desktop.html/.css/.js |
| volume sheet | app/src/hud.rs | hud.html/.css/.js |
| glass in File Explorer | crates/vt-win/src/glassy.rs, app/src/glassy.rs | |

- Icons of the desktop are moved by the page itself (`carry` in desktop.js), without a drag of Windows. Only when the mouse comes over another window does it become one (`drag`). `finder-drop` tells the desktop of files from elsewhere.
- desktop.json has the own place of each icon. An icon that stands aside (under a widget, on a smaller screen) keeps its own place there; where it shows meanwhile is in the localStorage of the page (`desktop-shows`), and the own place wins when the two disagree. It counts only while Mac_into_pc starts, until the bars and the widgets are there.
- hook.rs sends `Key::WinE` (setting `folders`) to `folders::win_e` and `Key::Volume(Up|Down|Mute)` (setting `hud`) to `hud::volume`. Both are swallowed: what Windows would have done is ours to do.
- Commands: `desktop_state` -> {folders, spots: [{path, col, row}], sort, icon, top, bottom}, `desktop_save {spots, sort, icon}`, `desktop_menu {what}` (`what` = "do {…}" may answer minutes later, when all is copied or the user has chosen in our windows, and its error is the empty text after Stop: then nothing is said; `what` = "out {id, paths: []}" answers through `desktop-did` with "out" as soon as the mouse is over another window, or "here" when the button is let go before), event `desktop-changed`; `hud_state` -> {v, kind: volume|brightness, level, muted, device, glass}|null (`glass` as for the panel), event `hud-changed`.
- Everything that outlives Mac_into_pc is put back by a second process: `folders::restore()`, `caps::restore()`, `glassy::restore_all()`, `deskicons::restore()`. So what was changed must be written on the window itself (SetPropW) or in a small file, never only in memory. A part that needs this starts only when `state::helper` says true, and stands in the list of `frames::look_after_helper`.
- A new Explorer window wears a veil (`folders::veil`, invisible for 2 s at most, 4.5 s when nothing can be read of it yet) until it is clear who opens its folder. One that cannot be read for 5 s stays in Explorer. Whoever draws something over windows or changes their look asks `folders::is_veiled` first. `folders::by_name()` right before starting Explorer lets its next window through.
- Windows moves the small places of maximised windows down when the menu bar comes and only some of them back when it goes. `small_places::note()` runs before the bar (never in a safe run), `small_places::mend(last)` in the helper after Mac_into_pc has ended, from 1.5 s to 10 s after it.
- Explorer may be busy or missing for a while, above all after a sign-in, and nothing says when it is ready (`TaskbarCreated` may come before our windows exist). So a part that needs it tries again by itself (`Again` in state.rs: after 1, 2, 4 s and so on up to every 30 s). `hide_taskbar` is never switched off by Mac_into_pc: `undone` leaves it alone, and `parts-idle` says at the switch why the taskbar is still there. When it comes or goes by itself, our strips of the screen are reserved anew (`the_taskbar_moved`).
- A part that only lacks the safety helper keeps its switch (`HELPED` in settings.rs): it waits, and `helper_is_back` announces the settings once more when the helper lives. Only the system thread says at the switches how `state::apply` went, also when that takes longer than the 8 s a caller waits. A wallpaper page may fail twice before its wallpaper is given up (`gives_up`).
- Two helpers may run (`--watchdog`: one for the taskbar, one for the rest). `put_all_back` in main.rs works through the list one helper after the other (named mutex `-back`) and stops before the next step as soon as a new Mac_into_pc is there (`-live`, which a safe run does not have). A new run waits for the step that is under way. Never let two processes maximise the same window: Explorer then has the size of its small place.
- When our bars or the taskbar come and go, programs move their windows by themselves before we put them back. So `caps` compares with what a bar may have changed (`FITTED`, `BAR`), not with the exact place. A window that somebody has moved since then loses its mark at the next look (`caps::keep`), so the wide comparison never takes it back.
- `GetNotificationsAsync` is dear: Windows reads every notification of the list anew each time. notes.rs looks at the change counter of the notification store twice a second (48 bytes, no texts) and asks for the list only when it has moved, and every 15 s anyway.
- A shortcut whose icon lies in an older version of an app from the store shows the icon of the installed version (`vt_files::picture::moved_icon`).
- Nobody may go behind a window of a program that runs as administrator: `SetWindowPos` then fails with error 5, also a posted one. Such a window can be hidden and lie anywhere, even right above the desktop. So whoever goes behind a window of another program looks at the answer and goes on upwards (`lights::first_that_goes`, `Order::send_back` in caps.rs), and the desktop asks for `HWND_BOTTOM`, which is right above the shell's desktop.
- The window of the panel at the green button is larger than its sheet and lies over the window buttons. It lets the mouse through except on the sheet and the second menu (`Tile::hot` in app/src/tile.rs).
- Whoever places a window calls `caps::home(hwnd)` before, when it is large under a strip of ours: a large window does not take another place.
- frames.rs writes the title colours only into windows with a title of Windows; a program that draws its own gets corners and edge. Its mark on the window says which (1 and 2: colours too, 3: edge only), and only that is taken back.
- glassy.rs only works for the window class CabinetWClass (`tint`, in dark `tint-dark`). Others showed no change or lost readability, so they are left alone.
- Volume keys go to the output they were meant for: `audio::set_level_on(device, ..)`, `set_muted_on(device, ..)` say no when another one is in use by now.
- An app is told how to start by `settings::runs / refused / idles` as in app/src/lights.rs, app/src/frames.rs.

# Sixth round: widgets

| part | files |
|---|---|
| list, reminders, devices, disks, photos, editing | app/src/widgets.rs, crates/vt-system/src/devices.rs, `lift`/`sink` in crates/vt-win/src/deskicons.rs, app/src/desktop.rs |
| shared base | ui/widgets/kit.js/.css, store.js, all.js/.css, sample.js |
| faces | ui/widgets/faces/*.js, time.css (clock, calendar, weather), live.css (batteries, system, music, photos), text.css (reminders, notes) |
| on the desktop | ui/desktop/board.js (places, no drawing), ui/desktop/widgets.js, widgets.css; desktop.js and places.js only call them |
| gallery and options | ui/widgets/gallery.js/.css, options.js/.css |
| Notification Center, settings | ui/panel/notes.js/.css, "Desktop & Dock" in ui/settings.js |

- Settings: `widgets` bool = true (needs `desktop`), `widget_style` auto|color|mono = auto.
- Item { id, kind, size: s|m|l, place: desk|side, x, y, opt }. The board of the desktop has units of 90 css px: a small widget covers 2 x 2, a medium 4 x 2, a large 4 x 4; the drawn card is 16 smaller. The first unit begins 16 from the left and `top` + 14 from the top. In Notification Center (344 wide) the order of the list counts.
- Commands: `widgets_get` -> State {items, reminders, others}; `widgets_do {what: put|remove|order|remind|forget, item?, id?, ids?, reminder?}` -> State with `id`; `widgets_edit {on, place?}`; `widget_devices` -> [{name, kind, percent}]; `widget_disks` -> [{name, path, free, total}]; `widget_photos {folder?}` -> {folder, name, paths}.
- Events: `widgets-changed` State, `reminders-changed` Reminder[], `widgets-seen` {seen} to the desktop page (false while everything is covered, the screen is off or the PC is locked), `widgets-edit` {on, place} to the desktop page.
- Kept in widgets.json in the data folder, written like desktop.json. Without the file: calendar s and weather s side by side at the upper left, batteries m under them; in Notification Center calendar s, clock s, weather m.
- Editing (`widgets_edit {on: true}`): our desktop window is lifted over all windows of other programs, under the menu bar and the dock, and gets the keys; its page paints the wallpaper itself, so that the windows seem to step aside. Nothing is minimised or moved. `{on: false}`, Esc, Done, a click on the dock or another window coming to the front lower it again.
- A face: `{ kind, name, says, sizes, needs?: ["devices"|"disks"], options?, start?, make(ctx) -> { node, stop?, keep?(item) } }`; ctx: see mount() in kit.js. Options: `{ key, label, type: "city"|"choice"|"folder"|"flag"|"text", choices?: [[value, label]] }`; ui/widgets/options.js draws them.
- gallery.js: `openGallery(host, { place, add(item, point|null), side, say, done })` -> { close }. options.js: `openOptions(anchor, item, { save(patch), closed })`.

## Kinds that the app draws for the pages too
- `record` `moon` `daylight` `flip` `year` `instant` `words` `date` `water` (app/src/native/cards/show.rs, `DRAWN`) have no drawing on the pages: ui/widgets/faces/drawn.js asks for a picture. Colours: app/src/native/cards/soft.rs, option `colour`.
- Commands: `widget_card {item, mono, scale, sample}` -> {image: png as data url, next: unix ms or null, parts: [{button, r: [x, y, w, h] in css px, text, look: the picture that a press opens, or null}]}; `sample`: for the gallery, with something in it whatever is on this PC. `widget_tap {id, x, y, look}` (`look`: that of the part) -> "options" when the page has to open those, else "".

## More kinds
- Kinds `events` (s m l), `files` (m l), `rates` (s m l), `screen` (s m l), `shortcuts` (s m l): ui/widgets/faces/<kind>.js and .css. App side: app/src/widgets_more.rs, crates/vt-system/src/usage.rs.
- `widget_screen_time` -> {since, today {seconds, hours[24], apps [{name, target, seconds}]}, week [{date, seconds}] seven days, today last}: data.screen (needs `screen`, asked each minute). Measured only while a `screen` widget exists, kept in usage.json for 30 days, names of apps only, never titles; not while the PC is locked, asleep, or without input for 2 minutes (a playing film or call in front counts on).
- `widget_rates` -> {date, rates {USD: …}, before, old} | null: how much one euro buys, European Central Bank, asked every 12 hours: data.rates (needs `rates`). `before` is the last day known before that, five days old at most, else null.
- `widget_calendar {source}` -> {text, at}: an iCalendar text from an https or webcal address, at most 5 MB, kept 15 minutes and as the last good copy; the address is never written into the log. The page reads it (ui/widgets/ics.js).
- Files: `folder_list {path: "mac_into_pc:recents" | folder, hidden: false}`; Shortcuts: `apps`, `launch`, `iconUrl(target)`.
- Option type `picks`: { key, label, type: "picks", count (number or (size) => number), find: async (words) => [{ name, note?, value }] , hint? }; saved as an array of `value` objects that have a `name`. Option type `text` may have `hide: true` (shown as dots) and `hint`.

## To know
- widgets.json: a file that is no list goes to widgets.json.bad and the first six widgets come back. A good file with something this version does not know (a size, a place, a field) is used, and a copy of it stays as widgets.json.newer before the next wish writes only what is known.
- `widget_disks` leaves out the drive of a cloud program: the same total as a disk before it, and either nearly the same free space or a FAT file system, which no disk inside a PC has.
- Text in a card (notes) is never only on the page: 0.6 s after the last key it is kept, a save that failed is tried again every 10 s, and when the page goes everything that waits is told at once (`pagehide` in faces/notes.js and desktop/widgets.js). Wishes for one reminder go one after the other.
- ctx.options(): opens the options of the card. Only there where a page passes `options` to mount(), never in a preview. Option type `folder` may have `none`: a second choice that stands for no folder. `picks` calls `find("", opt)` when its field is empty. `choice` may have `also(value, opt)` -> values of other options that change with it.
- Edit Widgets is refused while the engine of the desktop rests after a failure (then the icons of Windows show).
- Our windows never take the front with `set_focus` of Tauri: it presses Alt for the user when Windows refuses. `windows_ui::come_up` uses `vt_win::focus_window`, which sends an empty mouse input instead (it moves nothing and only gives us the right to the front).
- A window of ours stays unseen (cloaked) from its birth until its page calls `window_drawn` (bridge.js `drawn()`), at the latest after a short wait.
- Buttons over windows of File Explorer (`CabinetWClass`): Control Panel names a narrower place for its three buttons than it draws, so there the drawn width counts (`as_drawn` in lights.rs).

# Seventh round: macOS 27, screen by screen

DESIGN.md begins with the measured sizes of macOS 27; they win over the older parts. New settings: `glass_amount` 0..100 = 50, `window_glass` bool = false, `controls` [name] = [] (empty: our order). The first blue is #3478f6; a file with the old #0088ff gets it.

| part | files |
|---|---|
| look of our windows | ui/window.css, ui/window.js (class `win`, `away-win`, `data-full`, wallpaper in the side), event `window-place` {x, y} in css px to the window that moved |
| small windows | app/src/small.rs, ui/small.html/.css/.js, ui/small/<what>.js (+ .css with `export const css = true`) |
| panel at the green button | app/src/tile.rs, ui/tile.html/.css/.js, told by app/src/lights.rs |
| account, tags | app/src/account.rs, app/src/tags.rs |

- `small_open {what: info|copy|replace|force|about, arg}`, `small_start` -> {what, arg}, `small_size {w, h}`, `small_close`. In Rust `small::open(app, what, arg)`.
- `arg` for `info`: {paths: [path]}; for what lies in the bin also {names: [the name it had, one for each path], binned: true}. Such a window shows "Where: Trash" (`info` gives place ["Trash"] for all under $Recycle.Bin) and no tags, name and comments, until the item is back.
- `copy_hide {title}`, only from a small window: the copy window is minimised and stands with this title in the list of the Finder (app id `MacIntoPc.Finder`) until it is back on the screen. Event `copy-close` to it: Alt+F4 or "Close" in the dock was asked for, its page answers with `copy_hide`. Closed it is only by the app, when the work has ended.
- Event `files-went` [[from, to|null], ...] to every open Get Info window, after work with files by us: `to` null is gone for good, a folder takes along what is in it, copies are not told. It comes before `tags-changed`.
- `account` -> {name, picture: data url|null}. `tags_get` -> {colors, of: {path: [name]}}, `tags_set {paths, tags}` -> the same, event `tags-changed`. A folder path `mac_into_pc:tag:<name>` lists the files with that tag, `mac_into_pc:shared` the public folder.
- New settings `bar_weather` and `bar_percent`, both bool = false: the weather (it needs a `weather_place`) and the charge of the battery in figures in the menu bar. A file without `bar_weather` gets it on when it has a place, one without `bar_percent` when `bar_numbers` is on: both were shown then.
- `tile_at {button: [x, y, w, h] | null}`, from ui/window.js in the Finder and the settings: the pointer has rested 450 ms on the green button (its place in the page, css px), or has left it, pressed it or the window goes. The panel comes a moment later. Its Full Screen works in both, and the green button leaves it.
- `settings_zoom`, only from the settings window: as high as the work area of its screen, and back. The width stays.
- Place of the dock: `windows_ui::shelf(icon_size)` css px (80 at 54) is the only number for what stays free of windows for it: screen space, halves and fill, Mission Control, icons on the desktop.
- `popup({ tone })`: with "!" at its end the tone wins over the theme. `glass({ cover })`, `popup({ cover })`: more tint than the text needs, for menus.

### Live lock screen (24 Dec)
- Settings: `lock_live` (true), `lock_here` (false), `lock_music` (true), `lock_notes` (true), `wallpaper_rest` (false).
- `saver_begin`: the screen saver, as before. `lock_begin`: our lock screen. The control `power` = "lock" and the menu command call the same when `lock_live` is on, else Windows locks at once.
- `saver_state` and `saver-changed` have more: `mode` "saver" | "lock", `ask` "" | "asking" | "refused" | "locking", `here` (can sign in on this screen), `picture` (of the user, or null), `music`, `notes` [{app, app_id, count}] (`app_id`: for the icon, `/note`).
- Also in `saver_state`: `safe` (a safe run: Windows is never locked), `stuck` (Windows refused its lock more than 5 times: a key asks Windows Hello), `hello` (Windows Hello can ask on this PC, also when `lock_here` is off; true in a safe run), `at`, `hour` (second and hour of the scene or film on the desktop when the screen was made, or null).
- `stuck` without `hello`: the cover stays, and only Windows itself can help. The page says "Windows did not confirm its lock. Press Ctrl + Alt + Del to sign out." With `hello` it says that a key asks Windows Hello.
- Event `saver-ping` (lock mode only): the page answers `lock_do {what: "alive"}` within 4 s, else Windows locks.
- `lock_do {what, at?, hour?}`, only from the window "saver": "alive"; "key" (first key, click, clear movement); "windows" (the button for the Windows sign-in); "fine" (input that means nothing; with `lock_here` off some answer must come within 1 s of an input); "scene" with `at`, `hour` before the fade, once `on` is false. In lock mode the page never calls `saver_end` and never fades while `on` is true.
- Locking (`lock_begin`, power "lock") can fail with a sentence for the user when a rule of Windows on this PC forbids it. Nothing is covered then.
- While the lock screen is up no banner is shown, neither ours nor one of Windows. A film in the cover plays 10 minutes at most without input, then Windows locks.
- With `lock_here` on the page answers every ordinary key with "key" or "fine": the front is taken back after 3 s without an answer, Windows is asked after 10 s.
- Small windows are labelled `small-<what>-<n>`, for example `small-about-3`.
- `wallpaper_state` and `wallpaper-changed` have more: `rest`, `flow` (a new number: run on, from `at` and `hour` when they are not null, and with `rest` come to rest within 3 s). The page has `window.moment()` -> [second, hour].

# Fifth round: the parts without a page
- Drawn in Rust, each on a thread of its own: `app/src/native/` menubar + bar/ + menus, dock + dock/, desk + desk/ (icons), cards + cards/ (widgets), wall + wall/ (scenes and pictures, Direct3D 11), hud, switcher + small/. The kit is `crates/vt-draw` (Direct2D by the processor, layered windows, menus). `native::PARTS` says which ones; `MAC_INTO_PC_WEB=1` switches back to the pages, which stay in ui/ as fallback, as pattern for the look and as the editor of the widgets.
- Memory comes first: nothing that is always on the screen may be a page again. All together 45 MB at rest; the browser starts with the first page (`native/browser.rs`, `warm`) and ends 120 to 135 s after the last one closed.
- Ask `windows_ui::part(app, label)` for the window of a part, never `get_webview_window`. Listen with `native::hear`, never `listen_any` (a panic there makes everybody deaf). Threads out of listeners with `background::aside`. Never `f(lock(&X).v)` when `f` locks X: the guard lives until the end of the line.
- Colours: the kit converts to the profile of the screen where it paints; copies of the screen are marked with `of_screen`.
- Test on the real desktop: windows, glass, clicks and the order of the windows cannot be seen anywhere else.
- Names for screen readers: `Face::names` and `Face::act` of the kit (UI Automation, made only when somebody asks).

# Sixth round (27 Dec)
- Settings `open_save_mac`, `desktop_corner`, `open_large` (all true). `open_large` (crates/vt-win/src/opened.rs): the first window of some programs is maximised once, when it is in front for the first time; not in safe mode. Which ones: the list in app/src/large.rs, and `large_apps` { key: bool } is what the user says otherwise. `large_apps()` -> [{ name, target, keys, usual }]: the apps of the Dock, then the others on this PC that open large; a choice is kept under all keys of the app. The piece of the Control Center for Do Not Disturb keeps its old id `focus`.
- `dnd_get()` -> bool, `dnd_set {on}` -> bool or "Windows did not switch Do Not Disturb."; event `dnd-changed` (bool), at once for our own switch, within 2 s for others. `dnd::on()` for the Rust side.
- `vt_win::show_desktop()` puts the windows down and brings them back; it waits up to a second, so never on the thread of a window. `hook::Key::WinD` comes only while its own windows lie down, else Win + D is Windows' own. `vt_win::upright`: every thread that makes a window calls `stay_up()` first (vt-draw does it through `window::ON_THREAD`), so Explorer cannot minimize our bars; helper windows of others that it puts down are brought up again, and so is what floats over everything and lets the mouse through (layered, transparent, topmost), such as the Dynamic Island of Atlas. Explorer is only asked to bring windows back after it has put them down itself.
- Open and Save of other programs: vt_win::dialogs (start, hold / hide_early / hide, read, answer, rename, cancel, bring, follow) and app/src/dialogs.rs. A hidden window is seen again when its `Held` is dropped, after 0.7 s when nobody has confirmed it, and by folders::restore in the watchdog. Windows "chooser-1", "chooser-2" ... (ui/chooser.html); commands only for them: `chooser_start` -> { kind: open|save|folder, title, button, types: [text], at, name, folder: path|mac_into_pc:computer|null, several, more, program }, `chooser_shape {w, h, below}`, `chooser_drawn`, `chooser_type {at, name}` -> name, `chooser_answer {paths, at}`, `chooser_cancel`, `chooser_windows {folder, name, at}`; event `chooser` { several, more, waits, folder, name, say }. Questions of Windows (replace?) are never answered by us.
- Films, GIF, WebP and APNG as wallpaper: native/wall/film.rs and reel.rs. The page comes only for what Windows cannot play.
- light.rs: a minute after the start, and when the browser has gone, the picture stores are emptied and the heaps give their free pages back. app.manifest asks for the segment heap.
- Dragged files carry their own icon (native/held.rs).
