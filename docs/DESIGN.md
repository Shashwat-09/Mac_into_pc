# Mac_into_pc: the look

Mac_into_pc looks and moves like macOS 26 and 27. Where the Mac has an answer, that answer is ours. We rebuild sizes, places, colours and behaviour; every line of code, every drawing and every sentence is our own. No file of Apple's or of any other product is shipped: Mac icons and the logo come at run time from an icon pack the user has (`/pack`, `/icon`), else from our own drawings.
All sizes in css px (= Mac points).

# macOS 27
Measured in pictures of macOS 27. **Where this part and an older one below disagree, this part wins.** Units: css px = points. "Ref" names the picture to compare with (pictures of a real Mac, not part of this project). What the pictures show and this text does not say: do it as in the picture.

## Shared (tokens.css, kit.css, window.css, glass.js)
- Accent #3478f6 (`--tint`), chosen rows and default buttons `--lit`. Radii: free glass sheet 28, menu 12, window 16, group 12, menu row 7.
- Glass is calmer than in 26: close to clear, little colour of its own, a thin light edge, a soft shadow. How much tint: slider "Liquid Glass" (`glass_amount` 0 to 100, 50 is the Mac's middle). Menus pass `cover` .12 so that words behind them do not disturb. Text on glass 4.5:1 at any amount: glass.js sees to it.
- Glass is for what floats: bar, dock, menus, Control Center, banners, Spotlight, app switcher, volume. **Windows are opaque** (light #ffffff, dark #1e1e1e) with a side that lets a little of the wallpaper through. The setting `window_glass` (`:root[data-clear]`) makes the whole window glass; default off.
- Window buttons: 14 wide, pitch 23, small drops of glass; middle 26 from the left and 27 from the top in a window with a toolbar, 16/16 in a small one. Not in front, or with nothing to do: almost white drops (#eeeef0 to #f6f6f7), their rim darker at the sides than above and below; in the dark grey ones (#545456 to #4c4c4e) with the light on the rim above and below. The signs in them appear while the pointer is over the group.
- Weight of text in rows and menus 450, titles 600 or 700. Second lines `--ink-2`.

## Windows of our own (Ref finder-icons, finder-home-tabs, settings-*, dark-notes-settings-menu)
`<html class="win">` by window.js. `.frame` rounds the corners (16) and draws the edge; the window behind is transparent. `.wside` the side, `.wbar` the toolbar (54), `.pill` capsules in it (36, white, soft shadow, thin lines between buttons), `.wtitle` 15/700, `.wgroup` + `.wset` groups and rows, `.popb` pop-up button, `.tick` checkbox, `.seg`, `.switch` 36x16, `.slider` 4 with an oval knob.
- The side runs from edge to edge at full height (no pane that floats, no gap). Nothing but the three buttons stands above its rows.

## Finder (Ref finder-icons, finder-home-tabs, finder-list-preview, finder-gallery, finder-pathbar-lights, finder-context-menu)
- 934x598. Side 160 (150 to 320): first Recents and Shared without a head, then heads 11/600 `--ink-2` "Favorites", "Locations", "Tags". Rows 32, 13/450, sign 18: accent blue in Favorites, grey (`--glyph-2`) in Locations, a coloured dot 12 for tags. Chosen: `--sel`, radius 8, text 700. A name that is too long ends in "…"; of a drive its letter goes first.
- Toolbar from the left: pill back|forward, title 15/700 (12 behind the pill), room, pill with the four views (chosen: `--pill-on`), pill group (sign + small arrow), pill share|tag|more, round pill search (opens to a field 200 wide). Narrow window: views become one pop-up, then share and tag go into "more". The sign of the folder (16) shows only while the pointer is on the title: it comes in at the left of it in 150 ms, the title does not move.
- Tabs: capsule bar 28 high from edge to edge with 8 beside it, chosen tab white, × at its left under the pointer, round + at the right.
- Files on `--g-page`. Icon view: icon 64, cell 112x112, name 12/400 at 88% black in up to two lines centred; chosen: icon on `--sel` radius 8, name in a `--lit` capsule (not in front: grey). List: head 28, rows 20 (what a search found: 36, with its place), icon 16, every second one `--card`, chosen row `--lit` radius 8, arrow in front of folders. Columns 220 wide with hairlines, rows 22. Gallery: large picture, strip of 64 below, pane at the right 250 with name, kind, size, dates and the round buttons Rotate Left, Markup, More.
- Path bar 28 (signs 14, thin arrows) and status bar 28 with the text centred and the size slider 80 wide at the right. Both can be hidden in the View menu; status bar off by default, path bar on.
- Folders: Desktop, Documents, Downloads, Music, Pictures, Movies, Applications carry their sign pressed into the front, 15% darker than the folder. On a folder 116 wide: Desktop, Pictures and Movies 51x39, Documents 37x46, Downloads a ring of 43, lines 3 thick, all around the middle of the front; the hills of Pictures and the bar of Desktop are filled. The same drawing in app/src/icons/files.rs and ui/finder/folders.js. A sheet of paper looks out of every folder but the Desktop.
- Get Info (Ref finder-get-info), copying (Ref finder-copy) and replacing (Ref finder-replace) are small windows of their own: see "Small windows".

## System Settings (Ref settings-general, settings-appearance, settings-desktop-dock, settings-menubar, settings-sound, settings-wallpaper)
740x690, at least 560x420. Dark: ground #2a2a2a, groups #303030, in front and behind another window alike (lighter than the Finder's #1e1e1e). Side 232: search capsule 28, account row (round picture 38, name 13/600, second line 11), rows 32 with coloured sign 20 and text 13/450; chosen: `--lit`, radius 8, white text. Head: pill back|forward and title 15/700. Pages: groups 12 apart, 20 from the edges; group heads 13/600, 10 from the edge; rows 38; a sentence under a name 11 `--ink-2`. General opens with a card (sign 64, name 22/700, two lines of text) and a list of rows 49 with sign 24 and a thin arrow that lead to pages. Appearance: pictures for Auto, Light, Dark; "Liquid Glass" slider from Clear to Tinted with a small live picture; Color row of discs 16; icon style with four pictures; "All-glass windows" switch.

## Small windows
`small.html?what=<kind>`, one frame, buttons 16/16 (only close is lit), title 13/700 centred (Force Quit: at the left), no toolbar. Buttons in them: 24 high, radius 6, default one `--lit`.
- **info** 302 wide: icon 32, name 13/600, size at the right, "Modified: …"; sections with a small arrow: General, More Info, Name & Extension, Comments, Open with, Preview, Sharing & Permissions. For what lies in the bin: its old name, "Where: Trash", no tags, no Name & Extension, no Comments.
- **copy** 404x88: icon 32, "Copying 3 items to “Projects”", bar 6 high, "1.2 GB of 4 GB – About a minute", round × at the right.
- **replace** 404x120 (Ref finder-replace), higher only when a long name or a second row of buttons needs it: no title, of the three window buttons only the yellow one is lit. Icon 32 with a small warning sign at its lower right corner, beside it the whole question as one text 11/500 with lines of 14: "An item named “…” already exists in this location. Do you want to replace it with the one you’re copying?" Buttons at the right: Keep Both, Stop, Replace, each 86x20, radius 5, 8 apart, all grey, none is the default one; for two folders also Merge in front of them. At the left "Apply to All" with a tick 13, only when more names are taken.
- **force** 368x308 (Ref force-quit), opened at this size: the title stands at the left, 84 from the edge right behind the green button, 13/700 dark grey (#444, dark #d2d2d2); red and green lit. 20 from the edges a sentence of two lines 13/400, 8 under it the list 328x157 with a thin edge: rows 22, icon 14.5 (picture 18), chosen row `--lit`. Below a note 11/13 about Ctrl+Alt+Esc with the link "Task Manager…", at the right the button Relaunch or Force Quit, 28 high, round, `--lit`. The green button makes the list as long as it needs to be.
- **about** 280x487 (Ref about-window): picture of the PC, name 22/700, year or model 11, table right|left aligned (Chip, Memory, Startup disk, Serial number is not shown, Windows), button "More Info…".

## Menu bar and menus (Ref desktop-light, apple-menu, go-menu, window-tile-menu)
Bar as before (34 because of Atlas). From the right: clock "Thu Dec 24  9:41 AM", Control Center, search, wifi (with a cable connected `ethernet` in its place: two angles with three dots between them; on but without a network the waves at 40%), battery without percent by default (`bar_percent`), media; no weather unless the user has put it there (`bar_weather`). Menus: radius 12, padding 5, rows 24, text 13/450, 2 under the bar with the open title in a grey capsule 24 high. Signs only where the Mac has them (about, settings, store, places in Go, move and resize). Shortcuts `--ink-2` at the right. Hover `--lit`.
Wi-Fi sheet (under its sign, right edges in line, drawn in `app/src/native/bar/wifi.rs`): 300 wide, glass, radius, padding and hover of a menu. Row "Wi-Fi" 13/700, 30 high, with a switch 36x16; hairline; when the PC has a socket for a cable, a row "Ethernet" like those of the networks, with "Connected" or "Not Connected" at the right; small heads 11/600 "Known Network" or "Known Networks" and "Other Networks"; rows 32 high: disc 26 with the waves (those that are missing at 30%), `--lit` and white when connected, else `--track`; name 13, a lock 11 or "Connecting…" at the right; hairline; "Wi-Fi Settings…". Eight others are seen, the rest comes with the wheel.
Green button (windows of other programs, the Finder, the settings), after 450 ms: panel with a small arrow at the button; "Move & Resize" four signs, "Fill & Arrange" four signs, "Full Screen" with an arrow.
Alerts (Ref alert-empty-trash): glass 260 wide, radius 26, padding 16; icon 50 upper left, title 13/600, text 11 to 13 left aligned; two capsules 28 high side by side, the default one `--lit`.

## Control Center (Ref control-center-full, control-center, control-center-edit)
Pieces 64 high, 12 apart, 292 wide: Wi-Fi 140x64, Bluetooth 140x64, Now Playing 140x140 at the right; then round 64 pieces and capsules; Display 292x64; Sound 292x64 with a round output button. Thin slider without a knob. In both themes white text on nearly clear glass with a faint grey veil (`tone: "dark!"`); on: a white disc with the sign in the accent; off: a disc of white 14%. A round piece that is on is white all over with a dark sign. Under it a small capsule "Edit Controls": the pieces shake a little, a − at the corner takes one away, dragging moves it, and a gallery (735 wide, search, kinds at the left, "Done") adds them. The choice is kept in the setting `controls`. No heads, no section titles, no rows for other panels in this style. Today and Weather are reached from the clock and the widgets, not from here.

## Notification Center and banners (Ref notification-center-full)
344 wide, 14 from the edge. Head "Notification Center" 17/600 with a round × at the right, straight on the wallpaper. Card: radius 20, padding 12, icon 32 in the middle of the height, title 13/600, text 13/450 up to four lines, no name of the app, time only under the pointer. Stacks: edges of the next cards 6 below. Then the widgets, then a capsule "Edit Widgets". Banner: the same card.

## Spotlight and Applications (Ref spotlight-search, spotlight-action-dark, apps-window)
Glass of Spotlight (measured on the Mac over the same wallpaper): what lies behind, mixed about half and half with its own average at half the light, held under a light of .18 (`cap` in glass.js), dark with white words in both themes; a soft shade right behind the letters. Large sheets have half the light at their edge, the sides hardly any.
Two pieces: capsule 520x87 (measured in the pictures) (dark in every theme: black that gets clearer downwards, text 20/400 white; round buttons for Applications, Files, Actions, Clipboard at its right while empty) and 10 under it the results: glass, radius 28, up to 409 high; filter capsules 28 high (kinds or apps that have results), rows 62, 1 apart, title 16/500, second line 14 (kind, size, date, place), with icon 36, second line in `--ink-2`; chosen `--sel`-like grey, radius 16. Top at 16% of the screen.
Applications: the capsule "Applications" with a round "…" at its right, 10 under it the sheet 844x519: kinds as capsules, 7 columns, icon 61, name 12.5/450, first row the suggestions, a hairline (white .25) under it. Top at 15.7% of the screen; at most 58% of its width and 62% of its height, lower by whole rows of 102.
Glass of Applications (measured in two pictures of the same desktop, with and without the sheet; `GLASS` in apps.js, `fit` in glass.js): blur 15; light x .41 at the top to .74 at the foot, colour x .64 to 1.01, plus 17 of 255; no brighter than a light of .38. No tint and no veil at 55 of the slider: below it clears up, above it gets the tint of its ground. Nearly no line at the top, a thin light one at the foot, shadow 0 14 36 black .41. The capsule is the same glass under black that goes from 1 to .34. Names have a soft shade only where the glass is too light for white words. The field and the folders of the full screen wear the same glass.

## Dock (Ref desktop-light, desktop-dark, dock-stack-fan)
Measured on a Mac, setting `icon_size` = 54 = the whole picture of an icon: tile 43.5 (103/128 of it), pitch 58, plate 74 high (15.3 above and 15.3 below the tiles), 15.5 at its sides, 5 above the edge of the screen, dot 4 wide, 4 above the end of the plate; divider 1 wide and .72 of the plate high. Everything in proportion for other sizes, only the 5 stay. Free of windows for it: the plate, the 5 and 1 more, 80 (`shelf` in app/src/windows_ui.rs is the only place that counts it).
Plate nearly clear with a thin edge, a dot under open apps. While an app window lies behind it, Windows blurs that live inside the plate (crates/vt-win/src/lens.rs) and a grey of about half its strength (more when the slider Liquid Glass or the skin Smoke asks for more) keeps the dots readable; over the bare desktop it stays clear. Stack: fan of 9 files at the most in a gentle bend, names in capsules at the left, tilted with the bend; on top "43 More in Finder" with a round arrow. The Dock item shows an arrow down while its fan is open.

## Mission Control, app switcher, volume (Ref mission-control, app-switcher, volume-popup)
- Mission Control: opens with a slim strip, 34 high over the whole width, a lighter blurred wallpaper with only the names 12 of the desktops in the middle; the present one bright on a round plate, the others at 80%. With the pointer in it, a desktop chosen by the keys or a window carried upwards it grows in 230 ms to 170: pictures of the desktops 144x90 with square corners, the names under them, the present one in a frame of the accent, round + at the far right. It stays so until Mission Control closes. Windows as large as they fit (up to 85% of their size), all together in the middle of what is free, name under the pointer only. The Dock shows, also over a maximized window (not when it is always hidden); the menu bar goes.
- Switcher: icons 104, pitch 134, sheet padding 24 beside and 23 above, radius 57; the chosen one in a frame of dark grey glass, 120 wide, radius 35, its name 13/600 under it. Its glass is much clearer than that of the other sheets: what lies behind is only 2 soft (theirs: 27), its colours 1.65 times as strong, over them a grey of 149 at a quarter (dark: 44 at a half); a line of white at 14% around it, no shade.
- Volume and brightness: capsule under the bar at the right, 290x64: sign 22, bar of 16 pieces with slits of 1; no name of the device.

## Clock screen (Ref login-clock)
Measured in the picture (these numbers count): date 23/600 short and without a comma ("Thu Sep 10"), figures 86.6 high at a screen height of 881 in flat glass, name 15/600, picture 44, battery and Wi-Fi 13 from the top.
The picture keeps its colours and its light: as a whole it is multiplied by .9 at the least, a white one by .75. Where words stand there are three wide clouds without an edge (clock, lower group, signs), multiplied in a deep tone of the picture itself, never grey, and only as deep as the words need: text 4.5:1, figures and signs 3:1, measured on the picture (ui/saver/shade.js). Letters have a soft shadow (0 0 14 black 30%, 0 1 3 black 22%). Screen saver and lock screen have the same clock and sizes. Battery filled as in the menu bar, 26 x 13.
Date at 9% of the height, the time under it bold, of glass that takes the light of the wallpaper; round picture and name near the bottom.

## Quick Look (Ref quicklook, quicklook-full), screenshots (Ref screenshot-bar)
Frame of glass 4 around the content (radius 12 inside, 16 outside), head 38: round ×, round full screen, name 13/700, then at the right the signs and "Open with …" as capsules.

## Rules
- Type: Inter (stand-in for SF) through `--font`, `--font-display`. 13 is the normal size, 11 for second lines, never below 10. Weights 400, 500, 600, 700.
- Contrast 4.5:1 for text, 3:1 for text from 18 or bold from 14 and for signs. On glass `glass.js` chooses the ink; use only the ink variables. `--ink-2` for second lines, `--ink-off` only for things that are switched off.
- Accent `--tint` (blue) for fills with a white sign or no text; `--lit` with `--on-lit` for text on accent. Never colour alone: a sign, a word or a shape says it too.
- Glass is only for things that float: bar, dock, menus, panels, banners, search. Settings and Quick look are windows with a plain ground.
- Things to click are 28 high, at least 20. Every button with only a sign has aria-label. Everything works by keyboard: arrows, Enter, Esc.
- Motion: 110 to 250 ms, `--ease`, only transform and opacity. Reduced motion: none. Reduced transparency and `data-skin="solid"`: plain grounds. More contrast: visible edges.
- Titles and commands in Title Case as on the Mac ("Force Quit…", "New Window"), sentences otherwise. A command that needs more input ends with "…".
- Icons in a row share one size. Small coloured squares with a white sign: `.chip`.

## Menu bar (34 high)
Fully transparent over the desktop; text white with a soft shadow, or black when the wallpaper under it is light (each side for itself; when a side lies on two colours, its items toward the middle take the other ink); over a maximized window it takes that window's colour. From the left, 10 from the edge: logo 18, app name 13 bold, then the menus File, Edit, View, Go (Explorer and the desktop only), Window, Help at weight 500; 10 of padding on both sides of each. From the right: clock "Tue Dec 22  9:41 AM" (two spaces), control center (`toggles`), search, wifi, battery, then tray icons and media. Signs 16, pitch about 32. An open item has a capsule behind it, 24 high, radius 12, white 22% (black 12% on light). While one menu is open the pointer opens its neighbours without a click.
**Atlas is the Dynamic Island.** While it runs the middle is free (`island()` gives x and w). Left things that do not fit go away from the right: Help, Window, Go, View, Edit, File, never the app name (it is cut). Right things go away from the left: media, tray icons (into "more"), battery percent. When Atlas leaves the gap goes.

## Menus
Glass, radius 13, padding 5, width by the longest line, at least 200. Rows 24, radius 8, weight 500, sign 14 at the left in its own column when the menu has signs, shortcut at the right in `--ink-2`. The row under the pointer is filled with `--lit`, text white. Lines between groups. Menus open at once and close with a 110 ms fade.

## Control Center (style "mac")
No sheet. Free glass pieces (`.sheet.loose` with `.cell`) on a grid of 62 with gaps of 11: 281 wide.
- Row 1 and 2 left: Wi-Fi 134x62 and Bluetooth 134x62, radius 31, disc 36 at 13 from the left, title 12/600, second line 11. Right: Now Playing 134x134, radius 26: cover 44, title, artist, three signs at the bottom.
- Row 3: two round pieces of 62 (dark mode, keep awake), capsule 134 (Screenshot or Focus Assist).
- Display 281x62 radius 26: title 12/600, line slider with `sunlow` and `sun`. Sound the same with `volume0`, `volume2` and a round 28 button for outputs at the right.
- Row of four round 62: lock, mute, apps' volumes, settings. Names as tooltips and aria-label.
On: white disc, accent sign. A round piece that is on is white all over with an accent sign.
Today and Weather hang under it as rows of the same kind.

## Three more styles
One sheet, radius 26. All show the same things: network, Bluetooth, volume, brightness, quick switches, processor, memory, battery, now playing, bell.
- **Horizon** (360): cool blue tint over the glass. Head: Controls and Today with small signs, bell and settings at the right. Wi-Fi and Bluetooth as rows with switches. Volume as a ruler of 41 thin marks, those up to the value lit, number at the right; brightness the same. Quick switches as two columns of rows, each with sign, name and "On" or "Off". Three figures with a row of ten dots each.
- **Aurora** (316): light and airy. Head: tabs left, three round buttons right. Two capsules with round signs. One thick slider 40 high, dark fill, number and chevron inside; brightness the same. Six round switches 44 with names. Three ring gauges.
- **Deck** (316): two wide tiles stacked at the left, a tall volume slider (radius 22, fills from below) and a second one for brightness at the right. Six round switches. One line "Processor 12% · Memory 61% · Battery 64%" with bell and settings.

## Notification Center and banners
Right side, 344 wide, 12 from the right edge, no sheet, free pieces. Notifications first, stacked by app: the newest card on top, two edges of the next ones showing 6 below each other and a bit narrower; a click opens the stack, "Show Less" and a round × close and clear it. Card: radius 22, padding 12, icon 38, title 13/600, text 13 up to 4 lines, time 11 at the top right. × 20 at the top left corner while the pointer is over it. Under them the widgets: calendar 164x164, clock 164x164, weather 344x164, radius 24, gap 16. Empty: "No Notifications". No access: one card that says what it needs and a button.
Banner: the same card, 344 wide, 12 under the bar, comes in from the right in 250 ms, stays 5 s (while the pointer is over it: longer), goes out to the right.

## Dock
Sizes: "Dock" in the part macOS 27. Glass plate, radius .42 of `icon_size` (23 at 54). Running: one dot. One separator before folders, open windows and the bin. Magnification: a smooth hill, up to 1.6 times (setting), neighbours move aside, bottoms stay on their line. Name above the icon in a small glass capsule. A starting app hops until its window is there, 6 times at most. Drag to move, drag out to remove (a small puff). Finder first, bin last.

## Search (Spotlight)
Glass, 680 wide, radius 28. Field 56 high, 22/400, sign 22. Results: rows 44 with icon 30, title 14, second line 11 at the right; the chosen row grey `--fill-hover`, radius 12. Sections with small grey heads. Empty field: only the bar with four round buttons at its right (apps, files, actions, clipboard is not offered).

## Apps
The window described under Spotlight and Applications. The full-screen Launchpad stays as the other choice, only in the settings.

## Windows of our own (Settings, Quick look)
Red, yellow, green (`.lights`) at 13 from the left and top, 14 wide, gap 9. Settings 780x620: sidebar 218 with search field and rows 32 (chip 20, name 13), content with title 15/700 and inset groups (`--ground-2`, radius 12, rows 40, label left, control right, hairlines inset by 12).
Quick look: title in the middle of a 40 bar, content without edges, "Open with …" button right.

## App icons
Tile: 103 in a field of 128, corners continuous with a radius of 25.5% of the side (measured on a Mac), shadow black 25% moved down by 1.5% and soft over 3%, light on the edge, strongest above and below. An icon that already fills its square is cut to the tile. Others stand on it: round ones at 78%, full squares at 68%, all others at 74%, with a faint shadow of their own, on white that is a trace darker below (Default), white paper on grey, white signs on black; on nearly black (Dark), on glass (Clear, Tinted: grey tones, tinted with the accent). A tile never gets a second tile.

# The whole Mac

## Finder
A window with the round, light look of macOS 26. Size 920x560, corners and shadow from Windows, page corners none.
- **Side** 160 wide (150 to 320, drag its edge; hidden with the sidebar button): a floating pane, 8 from the window edges on three sides, radius 18, `--ground` at 62% over the blurred desktop, hairline edge. Red, yellow, green at 14/14 inside it (when the side is hidden they stand in the toolbar). Sections in 11/600 `--ink-2`: Favourites, iCloud's place is "Cloud", Locations. Rows 28 high, radius 8, inset 8, line sign 16 in `--tint`, name 13. The chosen row: grey `--fill-hover`, sign and name keep their colour. Drives show an eject button when they can be ejected.
- **Toolbar** 52 high over the content, no line until the content is scrolled. From the left: back and forward in one glass capsule (32 high), folder name 15/700. From the right: search (round 32, opens to a field of 200), then capsules: share is not offered; "…" actions; group/sort menu; the four views as one capsule with the present one filled. Capsules have `--ground-2`, a hairline and a faint shadow.
- **Tabs** (only with two or more): one row of 28 under the toolbar, equal widths, the present one lighter, × at its left under the pointer, + at the right.
- **Icons**: cell 104 wide, icon 64 (slider in "…" menu 32 to 128), name 12 centred on two lines, the middle of a long name cut. Chosen: icon on a rounded grey ground (radius 8), name in an accent capsule, white. Photos and films show their picture with a thin white edge and a soft shadow, never on a tile. Folders are Mac folders: blue, softly lit, from the pack ("Folder"), else our own drawing; Desktop, Documents, Downloads, Pictures, Music, Movies carry their sign.
- **List**: head 24 with Name, Date Modified, Size, Kind, click sorts, arrow shows the way; rows 20, every second one a shade darker with rounded ends, triangle opens a folder in place, icon 16. Dates "Today at 9:41 AM", "Yesterday at …", "22 Dec 2026 at …".
- **Columns**: columns of 220 (drag their edges), rows 22 with a chevron for folders, the last column shows a large picture and the facts of the chosen file. Scrolls to the newest column by itself.
- **Gallery**: a large picture above, a strip of 56 below, facts at the right (250).
- Foot: path bar 24 (crumbs with small icons, double click opens), and in its middle "12 items, 184 GB available". Both can be switched off in the "…" menu.
- Behaves as on the Mac: Enter renames, Ctrl+O or double click opens, Space is Quick Look, Ctrl+Up the parent, Ctrl+[ and ] back and forward, Ctrl+1 to 4 the views, Ctrl+Delete to the Trash, Ctrl+Shift+N new folder, Ctrl+D duplicate, Ctrl+I Get Info, Ctrl+Shift+. hidden files, Ctrl+T tab, Ctrl+W closes tab or window, Ctrl+Z undo, letters jump to a name, arrows, Shift and Ctrl for more. Windows habits work as well: F2, Delete, Alt+Left, Alt+Up, F5. A lasso on empty ground. Drag to folders, side and other programs; a folder springs open after 700 ms.
- Context menu: our `.menu`, words of the Mac: Open, Open With…, Move to Trash, Get Info, Rename, Compress "x", Duplicate, Make Shortcut, Quick Look, Copy, then for the ground: New Folder, Get Info, Paste, View and Sort By. The last row "More from Windows…" opens the Properties of Windows.
- Get Info: a sheet of 290 at the right inside the window with preview, general facts, name, opens with.
- Empty folder: only the ground, and "0 items" at the foot. No access, offline, gone: one line in the middle saying which, and what to do.

## All app windows
Corners round, the bright Windows edge replaced by a hairline (dark 0x4A4A52-like, light 0xBEBEC4-like), title bars in the plain ground of the Mac (light #ffffff, dark #1e1e1e; not for programs that draw their own), red, yellow and green at the left on every window that has a normal title bar, grey while the window is not in front, signs in them only under the pointer. The title 13/700 at the left, 15 behind the green button (Ref force-quit), light #4a4a4c, dark #dcdcde, not in front #757579 and #88888c, always at least 4.5:1. A long one is cut with … 8 before the covered buttons of Windows; only in a window so small that less than 80 are free there does it go on over their cover, which is plain ground. Never on full-screen windows, games, admin windows.

## Pointers
Arrow black with a white edge of 1.5 and a small soft shadow, hand with a pointing finger and white fill, text bar, resize arrows, crosshair, "not allowed", waiting: a ring of colour wedges is Apple's own and not used; ours is a grey ring with a turning light. Drawn by our code at 32, 48, 64 and 96.

## Moving wallpaper and scenes
Slow, calm, large shapes; nothing that catches the eye while working. At 30 pictures a second, a loop never seen. Our own scenes: `dunes` (layered sand ridges, light goes with the hour), `bay` (hills and mist over water at dusk), `silk` (folds of coloured light, the Tahoe mood without its shapes), `aurora` (night sky). Each has a day and a night face and ends still, not cut.

## The screen with the clock
The scene or wallpaper over the whole screen, slowly moving. Date 23/600 at 9% from the top, under it the time in large glass figures (sizes and shade: "Clock screen" above), no seconds. At the bottom centre: round picture 44 with the picture of the user or the first letter of the name, the name 15/600, below it "Move the mouse or press a key" or, with a lock, "Press a key to sign in". Battery at the top right. The pointer is hidden. Comes in 600 ms, goes in 250 ms: the clock flies up, the scene fades.

## Mission Control
The desktop picture as it is, all windows shrunk so that none covers another, in the places nearest to where they are, corners round, soft shadow; app icon 36 and title 12/600 under the one that has the pointer or the arrow keys, which has an accent edge of 3. Opens and closes in 280 ms from and to the true places; the strip comes from above and goes there. Minimised windows are not shown, they are in the Dock. Esc, click on the ground: back. Click, Enter: that window. Delete or Ctrl+W closes the chosen one, there is no button for it. Ctrl+Left and Ctrl+Right: the next desktop. When the strip grows the windows move down with it, each in its column, by one clock and one curve in the page and in the pictures. A window can be carried: near the strip it gets as small as on the desktops there. Windows lets us lay only our own windows (Finder, Settings) on another desktop; any other flies back.

## App switcher
A glass sheet in the middle, sizes as in the part macOS 27 (smaller when the icons do not fit the width); the chosen one on a rounded ground with its name 13/600 under it. One icon for each app, last used first, minimised apps too; the Finder is always there, last when it has no windows, and then opens one. Q quits, H hides, arrows, Home, End and the mouse choose, ` goes to the left. A quick Alt+Tab goes to the last app without showing anything (the sheet comes after 120 ms), a second one back again. The glass gets denser only when the name could not be read on most of its line; where just a part is too dark or too light, the name has a soft veil of its own (4.5:1). Alt+` goes to the next window of the app in front, with Shift to the one before, without a sheet: only with the left Alt, since the right one is AltGr.

# Everything looks like the Mac

## Title strips
For apps with their own title bar. A strip of 28 css px on top of the window, as wide as it, round at its two upper corners like all windows; red, yellow, green at 9 from the left, title 13/700 at the left, 15 behind the green one, cut with … 13 before the right edge, colours as in all title bars and stronger where the ground needs it. From a window 120 wide on (200 where the app does not tell its buttons). Its colour is that of the app right under it, so that both read as one piece; a hairline only where the colours differ. The app's own minimise, maximise and close at the right are covered in the colour around them, just as wide as they are (one button: 46), and take no clicks. In front and away like all title bars. Drag moves, double click zooms, right click opens the window menu.

## Finder and our other windows: glass
The whole Finder window is glass: the side clearly, toolbar and files a little less, in both themes. One can tell the wallpaper behind it, words stay at 4.5:1. Settings has the same side. Quick Look has a glass head.

## Desktop
Icons 64 in cells of 124 x 112, from the upper right corner downwards, then to the left; name 12/450 white with a soft shadow (1.5 lower, 8 wide, only as dense as 4.5:1 needs it on that wallpaper), two lines, chosen: grey ground behind the icon, accent capsule behind the name. No arrow on shortcuts. Names show their ending (also where Windows hides it), only shortcuts and apps go without; Rename chooses the name without the ending. The bin is in the Dock, not here. Context menu: New Folder, Get Info, Change Wallpaper…, Use Stacks is not offered, Sort By, Clean Up, Show View Options. A dragged icon follows the mouse at 80% strength over all others; an outline (radius 12, white at 80%, a dark hairline around it) shows the place where it will stand, or the folder that takes it is marked. Let go, it stands there at once, and the icon that stood there glides to the place that was left (220 ms).

## Files
A document is a very light grey sheet (#f4f4f5), 40x54 in a picture of 64, with a white folded corner at the upper right and a faint shadow, the icon of its app in the middle, the ending in small grey capitals below. Photos, films and PDFs show themselves.

## Volume and brightness
A glass capsule 290 x 64 at the upper right under the menu bar (24 from the edge): sign and a bar of 16 pieces, no name of the device (sizes in the part "macOS 27"). Comes in 160 ms, stays 1.4 s, goes in 260 ms.

## Dock
An app that is starting hops: 3 hops of 22 px, 640 ms each, ends when its window is there or after 8 s. With reduced motion its mark pulses instead.

## Widgets
As on macOS 26: cards on the desktop and in Notification Center. Small 164 x 164, medium 344 x 164, large 344 x 344, 16 apart, radius 24, padding 16. Plate #1c1c1e in dark, white in light; weather, photos, notes and playing music have a ground of their own. Text 13/600 for names, 11/500 for second lines, never under 10; large figures `--font-display`.
**Style** `auto`: in colour while the desktop is in front, else `.mono`: blurred wallpaper under a dark tint, no colour, white ink. Everything that colour says is also said by a word, a sign or a length.
- **Clock** s: white dial 132 with 12 figures, black hands with a white pin, thin orange second hand (one step each second), the city small in the upper half of the dial when one is chosen. Option Digital: city 11 at the top, time 44 light in the middle, weekday and date below.
- **World Clock** m: four dials 60 (white by day, dark by night), under each the city 11/600, "Today" or "Tomorrow", "+5:30 HRS".
- **Calendar** s: weekday red capitals 11/700, month grid below, today in a red disc. m: left the weekday in red and the day 56 light, right the month grid. l: name of the month 17/700, arrows left and right, a large grid with lines between the weeks, weekend days quiet.
- **Weather** s: city 13/600, temperature 44 light, sign, words, "H:28° L:14°". m: the same on one line, six hours below (hour, sign, degrees). l: also five days with sign, low, a bar for the range, high. Ground: blue gradient by day, grey when dull, deep blue at night. Without a place: "Choose a place" that opens the weather panel.
- **Batteries** s: 2 x 2 rings of 56, m: four rings of 60 in a row with the percent under each. A ring 5 wide, green, yellow at 20, red at 10, a bolt at the top while charging, the sign of the device in the middle; free places show an empty ring. Without any battery: one sentence.
- **Activity** s: two rings, processor and memory, with percent. m: processor as a line over the last two minutes, memory and storage as bars with words ("9.8 of 15.6 GB", "212 GB free").
- **Now Playing** s: the cover fills the card, title and artist below on a dark fade, a round play button. m: cover 132 left, title, artist, a line for the time, back, play, next. Nothing playing: a note sign and "Not Playing".
- **Photos** s, m, l: the picture fills the card (cover), changes softly each hour (option: 5 minutes, hour, day). A click opens Quick Look. No pictures: a sign, "Choose a Folder".
- **Reminders** s: count 28/700 at the upper right, blue round list sign at the upper left, "Reminders" in blue, two rows. m: left the head, right four rows. l: head, eight rows, "New Reminder" field. A row: empty circle 18 that fills when clicked, text on one line (two in l); done rows fade out after 2 seconds, a click within them takes it back.
- **Notes** s, m, l: paper in yellow (blue, green, pink, purple, grey), text written right on it, saved while typing, a small + for a new one is not needed.
**Editing**: right-click on a widget: Edit "Clock"… (only with options), Small, Medium, Large (those it has, a tick at the present one), Remove Widget, a line, Edit Widgets…. On the desktop: Edit Widgets…. While editing each widget has a round minus (22) over its upper left corner; dragging moves it with a soft shadow and a pale outline where it will land; it snaps to the board and never covers another one; icons step aside.
**Gallery**: a glass sheet rising from the lower edge, 26 radius, 92% of the width up to 1080, about 46% of the height. Left a search field and the list of kinds with signs (180 wide), right the previews in their real look, name and sentence below them, a green + at the upper left on hover. Drag one out onto the desktop, or click it: it takes the first free place. Head: "Desktop" and "Notification Center" as a switch. Foot: "Drag a widget to place it on the desktop." and a Done button in the accent. With "Notification Center" a column of 364 at the right edge shows its widgets, to be ordered by dragging and removed.

### More kinds
- **Up Next** s: weekday red 11/700 and day 34 light, below the next two events (coloured bar 3 wide, name 12/600, time 11). m: left the day, right three events of today and tomorrow. l: the next days as a list with day headings. No calendar: "Choose a Calendar" opens the options. None left today: "No More Events Today".
- **Files** m: head "Recents" with a clock sign, four files side by side: thumbnail or icon 52, name on two lines 11. l: list of seven: icon 28, name 13, place or time 11. A click opens, right button as everywhere the menu of the widget.
- **Currencies** s: base and one other, large figure, change since the day before with an arrow and a word. m: three rows, l: seven rows: flag-free sign (the currency's own sign in a round tile), code 13/600, name 11, value right 13 tabular, change below it 11 green or red with an arrow. Date of the rates at the foot.
- **Screen Time** s: "Screen Time" 11, the time today 28/600 ("4h 12m"), bars of the hours below. m: left the same, right the three most used apps with icon 20 and time. l: the week as bars with the average as a dashed line, below today's hours, five apps.
- **Shortcuts** s: one tile over the whole card (icon 44, name 13/600, ground in a colour taken from the icon). m: four, l: eight tiles, 2 columns, 14 radius. Empty places: a pale tile with +, opens the options.
