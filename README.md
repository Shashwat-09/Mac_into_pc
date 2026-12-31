# Mac_into_pc

Makes a Windows 11 PC look and work like a Mac: menu bar, Dock, Finder, Spotlight, Control Center, widgets, Mac window buttons and a live lock screen, in one app. Written in Rust.

It changes nothing until you press Start on its first screen, every part has its own switch, and quitting puts Windows back as it was.

## What you get

- **Menu bar** with the app in front, the tray icons, processor and memory, and the clock
- **Dock** with your apps and folders, live glass, and dropping files on apps or the Trash
- **Finder** with icons, list, columns, gallery, tabs, tags and Get Info
- **Open and Save** panels in the Mac style, also in other programs
- **Spotlight** for apps, files, settings, sums, units and currencies
- **Control Center** and **Notification Center**, with Do Not Disturb
- **Desktop** with Mac style icons you can move, and 24 kinds of **widgets**, from a calendar to a record player that turns with your music
- **Windows** with round corners and red, yellow and green buttons on the left; the apps you choose open in full size
- **Mission Control**, an app switcher, a Show Desktop corner and Quick Look with Space
- **Moving wallpapers**, or a film or picture of your own
- **Live lock screen** and a clock as screen saver

[The guide](docs/GUIDE.md) explains each part, what it changes on your PC, and what to do when something looks wrong.

![Nine of the widgets: a record player, the moon, a flip clock, daylight, an instant photo, the date, water, the year and words](docs/widgets.png)

## Download

[Mac_into_pc.exe](https://github.com/Shashwat-09/Mac_into_pc/releases/latest/download/Mac_into_pc.exe) for Windows 11, 64-bit. There is no installer: put the file where it can stay, and open it.

The file is not signed, so Windows may warn that it does not know the publisher. The [release page](https://github.com/Shashwat-09/Mac_into_pc/releases/latest) has its SHA-256 checksum, and you can also build it yourself.

## Build and start

You need Windows 11, [Rust](https://rustup.rs) with the Visual C++ build tools, and the WebView2 runtime, which Windows 11 already has.

```powershell
git clone https://github.com/Shashwat-09/Mac_into_pc.git
cd Mac_into_pc
cargo build --release -p mac_into_pc
.\target\release\mac_into_pc.exe
```

| Command | What it does |
|---|---|
| `mac_into_pc.exe --safe` | Lets you look at it without changing the taskbar, the desktop or your windows |
| `mac_into_pc.exe --quit` | Quits it and puts everything back |
| `mac_into_pc.exe --restore-taskbar` | Brings the Windows taskbar back if it is ever missing |

Run the tests with `cargo test --workspace`. They open real windows, most of them on a desktop you do not see.

## Light on memory

The parts that are always visible are drawn directly in Rust and need about 35 to 45 MB together, measured in tests with a moving wallpaper. Panels such as Control Center, Spotlight and the Finder are web pages. They start the browser engine of Windows when you open one, about 110 MB more, and it ends two minutes after the last one closed.

## Your data

Settings, notes and the list of your files stay on your PC, in `%LOCALAPPDATA%\Mac_into_pc`. Only exchange rates, the weather and a calendar you add yourself are loaded from the internet. [Details](docs/GUIDE.md#what-goes-to-the-internet)

## Good to know

- Programs that run as administrator, games and full-screen windows keep their own look.
- The menu bar and the Dock are on the main screen only. A second screen has not been tested.
- No Mac icons are included. The app draws its own and can use an icon pack that you have.
- Windows itself owns the real lock screen and the sign-in, so those stay.

## How it is built

`app` is the program, `crates` holds the parts that talk to Windows, files, search and drawing, and `ui` has the pages, without a build step. [DESIGN.md](docs/DESIGN.md) describes the look, [CONTRACT.md](docs/CONTRACT.md) what the pages may ask the program.

## Licence

[MIT](LICENSE). The Inter font in `ui/fonts` has its own licence, the [SIL Open Font License](ui/fonts/Inter-OFL.txt).

This is an independent project. It is not made, approved or supported by Apple or Microsoft. Mac, macOS, Finder, Spotlight and Mission Control are trademarks of Apple Inc. Windows is a trademark of Microsoft.
