<p align="center">
  <img src="assets/main.svg" width="128" alt="Kyse logo">
</p>

<h1 align="center">Kyse</h1>

<p align="center">
  The Swiss army knife in your taskbar.<br>
  Install only what you use.
</p>

<p align="center">
  <a href="README.es.md">Español</a> ·
  <a href="#install">Install</a> ·
  <a href="#everything-it-does">Features</a> ·
  <a href="#private-by-default">Privacy</a> ·
  <a href="#documentation">Documentation</a> ·
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

<p align="center">
  <a href="#what-you-need"><img src="https://img.shields.io/badge/Windows-10%20%7C%2011-15140F" alt="Windows 10 and 11, 64-bit"></a>
  <a href="#what-you-need"><img src="https://img.shields.io/badge/Rust-1.88%2B-E44849" alt="Rust 1.88 or later"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-FDAD10" alt="License GPL 3.0 or later"></a>
</p>

<p align="center">
  <img src="docs/img/panel-island-en.png" width="196" alt="The quick panel on its island tab">
  <img src="docs/img/panel-input-en.png" width="196" alt="The quick panel on its mouse and keyboard tab">
  <img src="docs/img/panel-desktop-en.png" width="196" alt="The quick panel on its desktop tab">
  <img src="docs/img/panel-tools-en.png" width="196" alt="The quick panel on its tools tab, with the system monitor">
</p>

A Dynamic Island, a Dock, a launcher, window zones, clipboard history, screenshots, disk cleanup and more than sixty features
in one app. No account, no telemetry and no subscription.

**Light on your PC: less than 0.01 % CPU and about 22 MB of memory in the background.** [How it was measured](#light-on-your-pc).

Kyse is **inspired by [Vorssaint](https://github.com/vorssaint/vorssaint-utils) for Mac, but designed for Windows**. It is an independent
project, written in Rust.

## Install only what you use

Choose features one by one or start from a preset: *Essentials*, *Productivity* or *Everything*. What you remove stops running and
disappears from Settings, the panel and the tray menu.

<p align="center">
  <img src="docs/img/features-en.png" width="720" alt="The Features page in Settings: each one with its button to remove or install it">
</p>

You can reorder or hide the panel's tabs and buttons, pick from fourteen color themes besides light and dark, change every shortcut and
export your settings. The app speaks English, Spanish, Brazilian Portuguese, French, German, Italian, Russian, Simplified Chinese
and Japanese.

## Light on your PC

Kyse is a native Windows program: no Electron and no browser inside. The installer is about 3 MB.

| In the background | Kyse 0.1.1 |
| --- | --- |
| CPU | 0.005 to 0.006 % of the processor (less than 0.1 % of one core) |
| Memory of its own | 22 MB after starting, about 34 MB once you have opened and closed Settings and the panels |
| Memory counting what it shares with Windows | 59 MB after starting, about 82 MB after that use |

Measured on Windows 11 with a Ryzen 5 5500X3D, over two separate minutes, on a test copy with settings from real daily use:
the island, the Dock and the taskbar button on. It goes up while you use it, about 118 MB at most in that test counting what it
shares, and it depends on your PC and on the features you turn on.

## Everything it does

### Dynamic Island

- **Music.** What is playing, with cover art, controls, audio output and synced lyrics if you turn them on.
- **Alerts.** Volume, Caps Lock, microphone and camera in use, headphones connecting, low battery and finished downloads.
- **Calendar.** Your next meeting and how long until it starts, from your calendar's iCal address.
- **Timer.** A countdown or a pomodoro, with Windows focus on while you work.
- **Shelf.** Drop files on the island and drag them out later into another folder or app.
- **AI agents.** Today's tokens for Claude Code and Codex, how much of your limits is gone and when they reset.
- **Windows notifications.** On the island too, with one click to copy verification codes.

<p align="center">
  <img src="docs/img/island-en.png" width="720" alt="The open island on four of its pages: music, system, calendar and timer">
</p>

### Launcher

- **Everything from one field.** `Win+Alt+Space` opens apps, files, tools and settings.
- **Sums and units.** `200 * 15%`, `10 mi in km`, `time in Tokyo` and, if you turn it on, `100 usd in euros`.
- **Reminders.** Type `in 20 min take the pizza out` and the island tells you.

<p align="center">
  <img src="docs/img/launcher-en.png" width="560" alt="The launcher with a conversion result and several tools">
</p>

### Windows, Dock and taskbar

- **Zones.** Drag a window while holding Shift and drop it into place, or send it there with the keyboard. Draw your own zones, different on each monitor.
- **Windows stay put.** Each one goes back to where it was when your displays change or the PC wakes up.
- **Named layouts.** Save how your windows are arranged and bring them back whenever you want.
- **Always on top.** Keep a window in view, or just a live crop of it.
- **Alt + drag.** Move or resize a window from any point.
- **Virtual desktops.** Jump to a desktop by number and take the window with you.
- **Dock.** Your apps in a magnifying bar, with previews of their windows, a grid with every app, Downloads and the Recycle Bin. Windows can go into it with the genie effect.
- **Control center.** Wi-Fi, Bluetooth, night light, brightness, volume and music in one panel.
- **Desktop widgets.** Clock, calendar, weather, batteries and more on the wallpaper.
- **Transparent taskbar.** Clear, a solid color or frosted glass.

### Keyboard and mouse

- **Text expansion.** Type `;date` and get the date. You choose the triggers.
- **Quick accents.** Hold a letter and pick its variant.
- **Copilot key and side buttons.** Give them the action you want.
- **Shortcut sheet.** Hold Ctrl to see the shortcuts of the app in front.
- **Quit the active app.** `Alt+Q`, held for a moment so nothing closes by accident.
- **Mouse.** No acceleration, focus follows the pointer, a filter for repeated clicks and hot corners.

### Clipboard and files

- **History.** Search the text and images you copied, and pin what you use most.
- **Paste transformed.** Plain, in capitals, in lower case or on a single line.
- **Text actions.** Translate, search, calculate or change the selected text in any app.
- **Clean links.** Remove tracking from the links you copy.
- **Preview with Space.** Look at images, PDFs, videos and text without opening them.
- **Send to your phone and receive.** With a QR code, over your home network, with nothing to install on the phone.
- **Files in bulk.** Rename, convert images and tidy Downloads.
- **Context menu.** A *Kyse* submenu when you right-click files and folders: who is using them, send to phone, convert, group in a new folder, empty a folder without deleting it, and more. You choose which.
- **Who is using this file.** Find the program that stops you deleting it or ejecting the USB drive.

### Screen

- **Quick capture.** Select an area, crop it, add arrows or text, cover what is private and drag it out of the island, or keep it floating on top of everything.
- **Copy text from the screen.** Recognize the text in any area with Windows OCR.
- **Color picker and ruler.** Copy a color or measure a gap in pixels.
- **External monitors.** Brightness, contrast and input, without reaching for the monitor's buttons.
- **Automatic dark mode.** Light by day and dark by night.
- **Keep awake.** For a set time or while a program is open.

### Maintenance

- **Cleanup.** Measures temporary files, caches and the Recycle Bin, and deletes nothing until you ask.
- **Disk space and duplicates.** See what takes the most room and what is repeated.
- **Uninstall.** Remove an app and review what it left behind.
- **Updates.** Apps with a newer version, according to winget.
- **Performance.** Startup apps and Windows tweaks you can undo.
- **PC health.** The state of your drives and battery.

### Automate

- **Automations.** "When this happens, do that": headphones, battery, Wi-Fi, USB, time, displays or apps.
- **Profiles.** Several changes at once for work, games or class. Remove the profile and everything goes back.
- **Your own functions.** Your scripts in PowerShell, Python or Node, in files you can share.

The [full list](docs/features.md) explains how to use each one and which are off by default.

## Install

<p align="center">
  <img src="docs/img/installer-en.png" width="560" alt="The Kyse installer, with the folder and the desktop icon">
</p>

1. Download `Kyse-Setup-x64.exe` from the [releases page](../../releases) and open it. It is about 3 MB and doesn't ask for administrator rights.
2. Press *Install*, then *Open Kyse*.
3. Choose the language, the colors and which features to start with.

**Windows may say it protected your PC.** Kyse has no digital signature, which costs money, and SmartScreen warns about any new unsigned
program. If you downloaded it from this page, press *More info* and *Run anyway*.

Would you rather not install anything? Download `Kyse-x64.zip`, unzip it anywhere and open `kyse.exe`. Next to each `.zip` there is a
`.sha256` to check that it arrived complete.

Kyse looks for new versions once a day and tells you. In Settings › About you can have them installed automatically or turn the check off.

After that, `Win+Alt+Space` opens the launcher, and the taskbar button or the tray icon opens the quick panel. *Pause*, at the bottom
of the panel, turns everything off without closing the app or touching your settings.

## Uninstall

If you changed anything in Settings › Performance, undo it there first. Then remove Kyse like any other app, from Windows Settings › Apps.
Your settings are kept unless you choose to delete them.

With the portable version: turn off starting with Windows in Settings › General, quit Kyse and delete its folder, `%APPDATA%\Kyse` (settings,
notes, pinned clips) and `%LOCALAPPDATA%\Kyse` (log and local data).

## Private by default

Kyse has no accounts, no telemetry and no server of its own. It only uses the network in these cases:

| When | Who it talks to |
|---|---|
| You add your calendar's address | That calendar's server |
| You turn on looking up lyrics online (off by default) | lrclib.net gets the title, artist, album and length |
| You choose a city for the weather widget (off by default) | open-meteo.com gets what you type to find the city, and its latitude and longitude |
| You turn on currencies in the launcher (off by default) | open.er-api.com, for the day's rates |
| You send files to your phone or receive them | Your phone, over your home network, with a random key |
| You look for or install updates for other apps | winget, the Windows package manager |
| Once a day, to see if there is a new version of Kyse (you can turn it off) | api.github.com, without sending anything of yours. The download, if you accept it, comes from github.com |

Clipboard history lives in memory. Only what you pin is written to disk.

Shortcuts, text expansion and zones need global keyboard and mouse hooks. They are installed only while a feature
that needs them is on, and what you type is neither stored nor sent. The transparent taskbar loads `kyse_taskbar.dll` into
Explorer while it is on.

## What you need

64-bit Windows 11. Kyse is also adapted to 64-bit Windows 10, but it hasn't been tested on a real Windows 10 PC yet: if you use it,
[tell us how it goes](../../issues). The taskbar background and focus sessions aren't available there, because they depend on Windows 11.

PCs with an ARM processor (Snapdragon X and similar) have their own downloads, the ones ending in `arm64`. They are built and pass the
automated tests, but nobody has used them on an ARM PC yet.

### Build it yourself

With [Rust](https://rustup.rs) 1.88 or later (MSVC toolchain) and the Visual Studio Build Tools with the C++ workload:

```powershell
cargo build --release --workspace --locked
```

Copy `target\release\kyse.exe` and `target\release\kyse_taskbar.dll` together into any folder. The DLL is only needed to change
the taskbar background.

## When something misbehaves

- The log is in `%LOCALAPPDATA%\Kyse\kyse.log`, and the previous one in `kyse.old.log`. Read it before you attach it: it can
  contain program names and paths from your PC.
- If `config.toml` can't be read, Kyse sets it aside as `config.broken.toml` and starts with the default settings.
- Brightness only works with external monitors that support DDC/CI. Laptop screens don't respond.
- Shortcuts don't act on windows running as administrator, because Windows doesn't allow it.

## Documentation

- [Features](docs/features.md), how to use each one
- [Configuration](docs/configuration.md), the `config.toml` file
- [Custom functions](docs/custom-functions.md), how to create and share them
- [How it is built](docs/architecture.md), the parts of the code
- [Contributing](CONTRIBUTING.md), tests, style and translations
- [Third-party licenses](docs/third-party-licenses.txt), the libraries it uses

## Acknowledgements

To [Vorssaint](https://github.com/vorssaint/vorssaint-utils), the Mac app that inspired Kyse.

## License

[GPL 3.0 or later](LICENSE), copyright 2026 Kia. You can use, study, change and share it. If you distribute a modified version,
it has to carry the same license and its source code. It comes with no warranty.

<p align="center">
  <sub>Made by Kia</sub>
</p>
