# How it is built

```
crates/
├─ core/     # configuration, order and hidden items (arrange.rs), paths, texts, shortcuts (shortcuts.rs),
│            # installable features (modules.rs), the custom function format
│            # (functions.rs), the look of the menu bar (menu_bar.rs), logos (icon.rs)
│            # and sun times (no Win32)
├─ taskbar/  # kyse_taskbar.dll: gets into Explorer through XAML diagnostics
│            # and changes the taskbar background (xaml.rs); message in look.rs
├─ setup/    # Kyse-Setup.exe: carries the compressed app, leaves it in Temp and opens it
│            # with --instalar; build.rs packs the files in KYSE_FILES
├─ ui/       # floating interface: layered Win32 windows + Direct2D/DirectWrite
│  ├─ lib.rs       coordinator: a single animation loop, messages, events to the app
│  ├─ island.rs    Dynamic Island and its 4 anchors
│  ├─ launcher.rs  settings button inside the taskbar
│  ├─ panel.rs     quick panel (everyday switches)
│  ├─ settings.rs  Settings window (sidebar, search, history) and welcome
│  ├─ editor.rs    visual editors for the quick panel and the open island
│  ├─ picker.rs    floating launcher (commands, clipboard, processes)
│  ├─ maint.rs     rows for Cleanup, Disk space (squarified map) and Performance
│  ├─ dock/        Dock: mod.rs (window, animation, mouse, menu), layout.rs
│  │               (magnification and bounces, no Win32), apps.rs (open windows,
│  │               AUMID, open and activate), icons.rs (icons on another thread),
│  │               genie.rs and warp.rs (windows that go into their icon: the
│  │               thread that moves the picture, and the shapes with no Win32),
│  │               previews.rs (DWM thumbnails), fan.rs (Downloads)
│  ├─ popup.rs     windows with their own thread and drawing loop, which only
│  │               exist while they are open: the next three and the fan
│  ├─ control/     control center: mod.rs (layout, drawing), switches.rs (Wi-Fi,
│  │               Bluetooth, focus, night light, laptop brightness)
│  ├─ launchpad.rs the grid with every app
│  ├─ desktop_widgets.rs  clock, month, weather… under the windows
│  ├─ menubar.rs   Mac-style menu bar: layout, drawing and its menus
│  ├─ bar_watch.rs network and wallpaper for the menu bar, on their own thread
│  ├─ appbar.rs    reserves the space of the menu bar at the top (SHAppBarMessage)
│  ├─ glass.rs     window with blur behind the menu bar
│  ├─ taskbar.rs   hides the Windows taskbar and always gives it back (`--guard`)
│  ├─ widgets.rs   controls shared by the panel and Settings
│  ├─ screen.rs    monitor, taskbar (SHAppBarMessage), full screen
│  ├─ theme.rs     design tokens: colors, sizes, light/dark theme, motion
│  ├─ gfx.rs       drawing with premultiplied alpha → UpdateLayeredWindow
│  ├─ media.rs     GlobalSystemMediaTransportControls on an MTA thread
│  ├─ audio.rs     system volume with Core Audio callbacks (no polling)
│  ├─ brightness.rs brightness of external monitors over DDC/CI, on its own thread
│  ├─ privacy.rs   microphone/camera in use (ConsentStore registry key, no polling)
│  ├─ bluetooth.rs connected headphones (DeviceWatcher) and their battery (PnP)
│  ├─ meter.rs     output sound level for the island's bars
│  ├─ tooltip.rs   native tooltips for buttons that only have an icon
│  ├─ uia.rs       UI Automation for Settings (Narrator and screen readers)
│  ├─ shelf.rs     shelf: IDropTarget to drop and SHDoDragDrop to drag out
│  ├─ notices.rs   queue of alerts from the watcher threads to the island
│  ├─ setup.rs     window to install, update and remove Kyse
│  └─ anim.rs      springs
└─ app/      # binary: tray, global shortcuts and features
   ├─ setup.rs   install and remove: files, shortcuts and registry
   └─ features/  keep_awake · paste_plain · quit_app · pin_window · autostart
                 auto_theme · hooks (keyboard and mouse hooks on their own thread:
                 Caps Lock, hot corners, drags to the shelf,
                 text expansion, filters, cleaning mode lock)
                 mouse · audio_devices · clipboard_watch · sysmon
                 accessory_battery · quick_actions · cleaning · overlay
                 screen_pick (text, color, ruler and area over the frozen screen)
                 crop_lock · mouse_fx (find the mouse, highlight clicks) · accent_bar
                 config_io (export/import) · processes · notes · downloads
                 text_actions (copy the selection and give the clipboard back)
                 window_layout (windows back in place when the displays change and
                 named layouts) · app_switch (Alt+`) · shortcut_sheet
                 share_phone (small HTTP server and QR) · bulk_rename · automations
                 functions (custom functions) · taskbar_look (loads the DLL and sends it the look)
                 search (the launcher's apps, files and sums) · pin_capture · monitors
                 rates and world_clock (the launcher's currencies and times) · reminders · images
                 tidy (Downloads) · context_menu (`--menu`: Kyse's submenu in File Explorer) ·
                 empty_folder · folders (what that menu does with them) · eject (USB) · app_time
                 desktops (virtual desktops) · bluetooth_audio · notifications
                 wireless_battery (HID++, XInput) · agents · claude_limits (`--statusline`)
                 self_update (new versions of Kyse) · weather (open-meteo.com)
                 maint/ (cleanup: clean.rs · space: disk.rs · reversible tweaks:
                 tweaks.rs · startup: startup.rs · winget: updates.rs · registry: reg.rs ·
                 duplicates: dupes.rs · health: health.rs · uninstall: uninstall.rs · copy with
                 administrator permission: admin.rs)
```

## Icons

The logo is an open pocket knife that forms the K (*kyse* means "knife" in Guarani).

The five SVGs in `assets/` are drawn from `crates/core/src/icon.rs`.

| File | Where |
|---|---|
| `main.svg` | The .exe icon; Settings and About in light mode |
| `dark.svg` | Settings and About in dark mode |
| `white.svg` | Tray with a dark taskbar; the button's *Kyse logo* option |
| `black.svg` | Tray with a light taskbar |
| `paused.svg` | Tray while Kyse is paused: the closed knife |

The three for the tray are drawn on a 16×16 grid so they come out sharp at that size.

## How the UI works

- `WS_EX_LAYERED | TOPMOST | TOOLWINDOW | NOACTIVATE` window: it doesn't show in the taskbar
  or in Alt+Tab, and clicking it doesn't steal the focus.
- It is drawn on a DIB with premultiplied alpha and handed over with `UpdateLayeredWindow`:
  transparent pixels let clicks through to the window below.
- Width and height are animated with a damped spring; the animation timer stops
  when everything is still.
- The windows inside the taskbar are put back on top of it every time the active window
  changes (`SetWinEventHook`) and every 500 ms, because the taskbar moves itself
  on top when you click it. First it looks whether something is covering them:
  moving a window costs far more than looking.
- While the menu bar hides the taskbar, what it was like is saved in `taskbar-before.txt` and a second
  `kyse.exe --guard <process>` does nothing but wait for Kyse to end. If the file is still there by
  then, it gives the taskbar back. Kyse looks for the file when it opens too.
- If the panel doesn't fit between the taskbar and the edge of the screen (scales of 125 % or more), its
  sections fold like an accordion: opening one closes the other.
- The panel does take the focus: it closes when you click outside, with Alt+Tab or with Escape.
  It works from the keyboard: Tab / Shift+Tab or the arrows go through the controls, Space or
  Enter activate them, and ← → choose the island's position.
- The panel follows Windows light/dark mode and uses your accent color as its only accent.
  The island and the settings button are always black.
- If you turn off "Animation effects" in Windows, nothing slides or moves in a loop.
- No drawing module declares colors: they all come from `theme.rs`.
- Media information is read on a separate thread when Windows says it changed (and every 4 s,
  in case a notice was missed); the window is told with `PostMessage`. With the island or its media
  off, it isn't read at all.
- Nothing is drawn again if it looks the same. With music, the three bars are painted straight
  into the bitmap, without Direct2D: starting and finishing a frame costs ten times more
  than painting them.
- The Downloads and functions folders are only read when Windows says they changed
  (`folder_watch.rs`), and the system is only measured while its figures are in view
  (`sysmon.rs`, on its own thread).
- Fifteen seconds after closing Settings, the panel, the launcher and the island, the texts and icons
  they had ready are let go and the memory goes back to Windows. The same happens every ten
  minutes with everything closed, because the island also leaves texts behind.
- The watcher threads of something that is off sleep until it is turned on (`switch.rs`): none of
  them wakes up just to look whether it has work.
- While something is animating, frames follow the monitor: a thread waits for each refresh
  of the compositor (`DwmFlush`) and tells the window (`vsync.rs`). Slow things (bars, clocks)
  stay on `SetTimer`, which uses less.

## The name

It comes from a single constant, `APP_NAME`, in [`crates/core/src/lib.rs`](../crates/core/src/lib.rs). If you change it, the configuration
is looked for in `%APPDATA%\<NewName>` and the previous one doesn't move by itself.

## What it doesn't do, on purpose

- **Per-app mixer and volume above 100 %.** Windows already has its own.
