# Features

Almost every shortcut can be changed in Settings › Keyboard shortcuts, and each feature is installed or removed in
Settings › Features. The tray icon has a menu (right-click) with the things you use most.

## Dynamic Island

### Dynamic Island

A black pill you can put at the top left, the top center, the top right or inside the taskbar (left). It shows what is playing (Spotify, browser, Windows media player…) with the album cover, and the volume when you change it (media keys or any app). **Wheel** over the island: volume; **Ctrl + wheel**: monitor brightness (DDC/CI); **middle click**: mute. When the mouse goes over it, it grows and shows the ⏮ ⏯ ⏭ controls; with no music it shows the time and date. It also shows the app's own alerts. It hides by itself in games, full-screen videos and presentations.

### Island at rest

Settings › Dynamic Island › *At rest it shows*: time, date, CPU, GPU, memory, network download and upload, battery, accessory battery, the most used AI limit and today's tokens. You can combine them; the pill is as wide as its text and, if they don't all fit, the last ones are left out whole.

### Open island

A **click** on the island opens it fully, with tabs at the top: **Music** (cover, a progress bar you can click to jump, controls, volume, audio output —one click moves to the next— and three lines of lyrics), **Calendar** (upcoming meetings), **System** (CPU, memory, battery, network), **Timer** (5/15/25/45 min or pomodoro, and stop), **Shelf** (drag a file out or empty it), **Clipboard** (one click pastes), **AI agents** (today's Claude Code and Codex tokens, the approximate cost at API prices and the session that is working, read from their local logs in `~/.claude/projects` and `~/.codex/sessions`) and **Watch** (mark an area of the screen; Kyse reads it with Windows OCR every 4 s and tells you when what it says changes). It opens on the tab of whatever is going on and closes by itself when the mouse leaves. You choose which tabs and which items of each one appear, and in what order, in Settings › Open island, on a drawing of the island itself.

### Alerts in the island

Caps Lock / Num Lock; which app is using the **microphone** (orange icon) or the **camera** (green) while it uses them; **Bluetooth headphones** when they connect, with their battery; a single alert when a **Bluetooth accessory drops below 20 %** (checked every 2 min). How long each alert stays, the wheel's volume step and the battery limit are set in Settings › Dynamic Island. The bars next to what is playing move with the **real sound** (Core Audio meter).

### Timer

A countdown (5 min to 1 h) or a **pomodoro** (25 + 5 in a loop) from the panel or Settings › Tools. The island shows the time left and plays a sound at the end of each phase.

### File shelf

Drag files toward the island (it appears even if it is hidden) and drop them; later, drag them out to any folder or app. It only keeps the paths: it doesn't copy or move anything. When the mouse goes over it you see the list and can take out just one; the × empties it.

### Calendar in the island

In Settings › Dynamic Island › Calendar, copy your calendar's private iCal address (Google: *Settings › Secret address in iCal format*; Outlook: *Publish a calendar › ICS*) and press *Paste calendar link*. When the mouse goes over the island, your next meeting appears under the time with how long until it starts ("Daily, in 25 min"), and it alerts you a few minutes before and when it starts. It is read every 15 min; it understands repeating meetings, exceptions and the ones you moved by hand. All-day events don't appear.

### Laptop battery

When you plug in or unplug the laptop, the island tells you the percentage and, on battery, how much time is left. It also alerts you below 20 % and 10 %. On a desktop PC it does nothing.

### Lyrics of what's playing

With the island open on the music, under the controls there is the line of the lyrics being sung, in sync with the song. The lyrics come from [lrclib.net](https://lrclib.net) (free, no account: it is sent the title, the artist, the album and the length). If there are no synced lyrics, the island stays as usual.

### Download alerts

The island tells you when a file finishes arriving in Downloads (the browser's temporary files are ignored).

### Reaching the hidden island

With *Hide when there's nothing*, the island is invisible but paying attention: move the mouse to its place and it opens (you can turn this off in Settings › Dynamic Island). That spot takes the mouse even though you can't see it.

### Which music shows in the island

Settings › Dynamic Island: Spotify, YouTube Music, YouTube, other websites and other apps, each with its own switch. If the session Windows considers current isn't allowed, the island shows the first allowed one that is playing. A browser tab doesn't say which website it is on, so Kyse guesses: with an album it counts as YouTube Music and with a video cover (16:9) as YouTube (the installed YouTube and YouTube Music apps are always recognized).

### Windows notifications

Settings › Dynamic Island (off by default). What reaches the notification center also shows on the island. If it carries a verification code, one click on the island copies it. With *Do not disturb* only the codes appear. Nothing they say is saved or leaves the PC.

### Claude Code and Codex limits

In the *AI agents* tab of the open island: how much you have used of the 5 hours and of the week, and when it resets. It alerts you at 80 % and 95 %. Codex limits come from its logs. For Claude Code you have to press *Show Claude Code limits* (Settings › Dynamic Island): Kyse adds itself as a status line in `~/.claude/settings.json`, respecting the one you have, and *Disconnect Claude Code* leaves it as it was. It doesn't read your credentials or connect to anything. Claude Code only provides them with a subscription.

### Accessory battery

In the island's *System* tab, and with an alert when there isn't much left: what Windows knows over Bluetooth, Logitech devices with a USB receiver (HID++), Xbox controllers (four levels) and PlayStation controllers while a game is using them. Other brands with their own receiver don't report it.

### Alert pill

With the island off, the alerts you have turned on (volume, Caps Lock, microphone, downloads, Kyse's own…) appear in a pill at the top (left, center or right) or at the bottom center, right above the taskbar, and go away by themselves. You can turn it off in Settings › Alert pill.

## Dock, taskbar and quick panel

### Dock

Settings › Dock › *Show the Dock*. A bar with your apps, at the bottom or on one side of the screen, that magnifies under the mouse like on a Mac. The first time, it copies the apps pinned to the taskbar; after a line come the open ones that aren't pinned, with a dot below. Click: opens the app, brings it to the front, minimizes it if it was already in front or moves to its next window; middle click: another window. It bounces when an app opens and when an app wants attention. Drag an icon to move it; drag it out of the Dock to remove it (with a "poof"). Drop an app, folder or file to pin it; a document dropped on an app opens with it. Right-click: open, pin or unpin, show in File Explorer, close windows and its settings. It can hide always or when a window covers it, and comes back when the mouse reaches the edge. Size, magnification and opacity have sliders with a preview. At rest it doesn't draw or poll anything: Windows tells it about windows that open and close (shell hook), icons are loaded once on another thread, and it only animates while something moves. When it is off there is no hook and no thread.

### Windows that go into the Dock

Settings › Dock › *Effect when minimizing*: the one from Windows (the default), *Genie*, where the window bends into its icon like on a Mac, or *Scale*, where it shrinks. It works with the minimize button and with a click on the icon, and backwards when the window comes back. Click again on the way and it turns around; hold Shift to see it slowly. What moves is a picture of the window, so if Windows doesn't let Kyse take it, the window goes with no effect. While it is on, the Windows animation for minimizing is off, and it comes back when you turn it off or close Kyse. Minimizing in another way (`Win+Down`, `Win+M`) has no effect.

### Previews in the Dock

*Preview windows*, off by default. Rest the mouse on an open app to see its windows, live. Click one to go to it, or close it from its corner.

### All the apps

*All the apps* puts an icon at the start of the Dock that opens a grid with everything in the Start menu, over the blurred screen. Type to search, use the wheel or the arrows to change page, Enter to open. `Win+Alt+Shift+A` opens it too. Off by default.

### Downloads and Recycle Bin in the Dock

Two more icons at the end, off by default. *Downloads* opens the latest files in a fan: click one to open it, or drag it out to use it somewhere else. *Recycle Bin* shows whether it is empty; drop files on it to delete them (they go to the bin, so you can get them back) and right-click to empty it.

### Control center

Settings › Taskbar › *Control center*, off by default. Wi-Fi, Bluetooth, do not disturb, night light, dark mode, keep awake, the music, the brightness and the volume in one panel, with buttons to take a capture, lock the PC and open Settings. Only what your PC has takes room. `Win+Alt+Shift+C` opens it, and so do the network, volume and battery icons of the Mac-style menu bar. Windows has no official way to turn the night light on, so that one depends on the version: if yours doesn't allow it, it doesn't show.

### Desktop widgets

Settings › Desktop widgets, off by default. On the wallpaper of the main display, under your windows: a clock with hands, the month, the weather, the processor, memory and network, the batteries of the PC and of what is connected, and the next events of the calendar you connected in Dynamic Island. Choose which ones and on which side. With `Win+D` they stay in view. The weather comes from [open-meteo.com](https://open-meteo.com) (free, no account): nothing goes out until you choose a city, and then only what you type to look for it and its latitude and longitude, every half hour.

### Mac-style menu bar

Settings › Taskbar › *Mac-style menu bar*, off by default. A bar at the top of the main display with the app in use and the title of its window on the left, and the network, the volume, the battery, Kyse's quick panel and the clock on the right. The logo opens a menu with the usual things (about this PC, Settings, Task Manager, sleep, restart, lock); the name of the app, one to minimize, maximize or close it. The network, the volume and the battery open the Windows quick settings, the clock opens the notifications, and the wheel over the volume changes it. If the island is at the top of that display, it goes in the middle of the bar.

It turns on the Dock too, and with both the Windows taskbar hides (you can choose not to). The arrow in the menu bar shows it for a moment, with the icons next to the clock; click anywhere else and it hides again. When you turn the bar off, pause Kyse or quit it, the taskbar comes back, and it also does if Kyse closes unexpectedly.

It looks like the transparent taskbar: with it on, the bar is clear, of that color or made of glass too, and so is the Dock (with glass, it takes the color without the blur). If you chose the normal one while a window is maximized, they change with it. On a clear background the text turns light or dark depending on the wallpaper behind it.

### Transparent taskbar

Settings › Taskbar. A clear, solid color or frosted glass background, with or without the line at the top and, if you like, the normal one while a window is maximized. When you turn it off, pause Kyse or quit it, the Windows one comes back. Windows 11 only, and with several displays each one can have a different look. Don't use it at the same time as TranslucentTB.

### Settings button

A circle with the logo inside the taskbar. A click opens the quick panel, with a row of icon tabs (General, Dynamic Island, Alerts, Shortcuts, Mouse and keyboard, Desktop, Tools, Utilities) and the switches of each one; Tools has the system monitor and the quick actions. The panel is always as tall as its tallest tab, so the icons don't move. If there are pinned windows, it also unpins them. Everything else is in *Settings*. If the island is in the taskbar too, the island goes first and then the button, which follows it when its width changes. In Settings › Appearance you choose its icon (gear, grid, bolt, star…), its color (including the Windows accent color), whether it has the background circle, or whether to remove it: then the panel opens with a click on the tray icon.

### Where the button goes

Settings › Appearance › *Button position*: automatic, at the start, in the center or next to the clock; or drag it with the mouse to any point of the taskbar. Automatic puts it at the start and, if the Start button is there (Windows 10, or Windows 11 with the icons on the left), next to the clock; in that case the island in the taskbar goes to that side too. It works with the taskbar on any edge. In `[taskbar]`: `launcher_place` (`auto`, `start`, `center`, `tray`, `custom`) and `launcher_at` (from 0 to 1).

### Button on one side or the other

With the island in the taskbar, the settings button can go to its left or to its right (Settings › Appearance; `launcher_side = "left" (the default) | "right"` in `[taskbar]`).

### Customize the panel and the island

Settings › Quick panel and Settings › Open island each show it exactly as it looks. Drag tabs, rows, buttons or items to change the order; the × hides them and they move to the tray below, where a click brings them back to their place. With the keyboard: Tab reaches each thing, the arrows change tab, Space hides or shows, and Ctrl with the arrows moves. It is saved and shown right away, and a button puts everything back to the default. Hiding isn't turning off: whatever you take out of view keeps working and is still in Settings and in the launcher.

### Quick actions

A row of buttons in the panel: switch between light and dark, empty the Recycle Bin (Windows asks first), show or hide the desktop icons, copy text and cleaning mode.

### System monitor

CPU (the same counter as Task Manager), memory, download, upload and battery at the top of the quick panel; also on the island, with the GPU (the busiest part, as in Task Manager; it is only measured while you can see it).

## Launcher

### Quick search

`Win+Alt+Space`: type what you want to do (no need for accents or capitals) and press Enter. It opens tools, runs quick actions, turns any feature on or off and opens Settings. Arrows or Tab to move; Esc or a click outside closes it.

### Apps, files and sums

The same launcher (`Win+Alt+Space`) finds the apps in the Start menu, your files and the result of a sum (`15% of 80`; Enter copies it). Files come from [Everything](https://www.voidtools.com) if it is open and, if not, from the Windows index, so it only finds what Windows has indexed. Each kind can be turned off separately in Settings › Tools.

### Units, times and currencies

In the same launcher: `10 mi in km`, `70 °F in °C`, `1 TB in GiB`; `time in Tokyo` or `15 h in Madrid` (what time it is here when it is 15:00 there); and, if you turn it on, `100 usd in euros` (`pesos` is the currency of the country set in Windows). Units and times are worked out on the PC. For currencies, the table from [exchangerate-api.com](https://www.exchangerate-api.com) is downloaded once a day: neither the amount nor the currencies you type are sent.

### Reminders

In the launcher, type `in 20 min take the pizza out` or `at 18 call Ana` and press Enter. When the time comes it plays a sound and shows on the island, where it stays for up to two minutes: click *+10 min* to put it off, or anywhere else to close it. `Win+Alt+Shift+R` shows the pending ones (Del deletes). They are saved on the PC: if Kyse was closed at that time, it tells you when it opens.

## Windows and desktop

### Pin window on top

`Win+Alt+P` keeps the active window always on top; press it again to release it. The island shows how many are pinned, and Settings › Keyboard shortcuts lists them with an *Unpin* button (also *Unpin windows* in the tray). Quitting Kyse releases them all.

### Window zones

Drag a window while holding Shift: the screen shows its zones (two or three columns, a wide one in the center, one large and two stacked, quarters or rows) and when you drop it, it fills the zone. Without Shift, Windows drags as usual. Layout and spacing are in Settings › Windows.

*Draw my zones* opens them over the screen itself, to make your own (up to nine). Dragging on an empty spot draws one, and dragging a border moves the zones on both sides of it, or only one with Shift. A double click splits a zone in two and a right click deletes it. The borders stick to each other and to the halves, thirds and quarters of the screen; `Ctrl+Z` undoes, `Enter` saves and `Esc` leaves it as it was. With several monitors, *Screen* chooses which one the zones are for.

`Win+Alt+W` sends the active window to a zone without the mouse: press its number, or choose it with the arrows and `Enter`. `Tab` goes to the next monitor.

### Windows back in place

Every few seconds Kyse notes where each window is for each combination of displays. When you disconnect a monitor and connect it again, or the PC wakes up, it waits for Windows to finish moving things and puts each window back where it was (size, maximized or minimized) without taking the focus from anyone. *Rearrange now* is in Settings › Windows, in case it is off.

### Named layouts

`Win+Alt+Shift+W`: saves how your windows are arranged now under a name ("Work", "Class") and puts them back that way whenever you want. They are recognized by program and title, so it works after a restart too; Del deletes one. They are saved in `distribuciones.txt`.

### Alt + drag

While you hold Alt, the left button moves the window under the mouse from any point and the right button resizes it from the nearest corner. A maximized window is restored under the mouse. Off by default.

### Windows of the same app

``Alt+` `` (the key below Esc, on any keyboard layout) moves to the next window of the app in front; with Shift, to the previous one.

### Close the active app

`Alt+Q`, like ⌘Q on a Mac: asks every window of the app in front to close (it may ask whether to save). In File Explorer and Store apps it only closes the active window. By default you have to **hold it** for a moment (0.7 s): letting go earlier closes nothing.

### Hot corners

Leaving the mouse in a corner opens Task View, shows the desktop, opens Start or the notifications, locks the PC or turns off the screen (you choose each corner in the panel). They don't act during full-screen games or videos. Off by default.

### Virtual desktops

Settings › Windows (off by default). `Win+Ctrl+Alt+number` (or `Alt+number`) goes to that desktop; with Shift as well, it takes the active window along. `Win+Ctrl+Shift+←/→` moves it to the one next to it. It uses internal Windows interfaces that can change with an update: if that happens, going to a desktop keeps working through the Windows keys, and moving windows tells you that it can't.

### Crop and pin window

`Win+Alt+X` on the active window: mark a part and it stays in a floating window, always on top, that updates live (DWM thumbnail, no screenshots). A double click brings the original; it closes with its ✕ or when the original closes.

### Automatic dark mode

Light by day and dark by night: with sunrise and sunset (the coordinates in the configuration or, if there are none, the center of the country set in Windows) or at fixed times. If you change it by hand, that is respected until the next change. Off by default.

### External monitors

`Win+Alt+PgUp` and `PgDn` raise and lower the brightness of all of them; `Win+Alt+F3` opens a list with the brightness, contrast and input (HDMI, DisplayPort…) of each one. Automations can do it too. The monitor has to support DDC/CI (sometimes you have to turn it on in its menu).

### Keep awake

Stops the PC from going to sleep (and, if you like, the screen from turning off). With a **duration** (30 min, 1 h, 2 h, 4 h) it shows the countdown on the island. It also turns on by itself while any program in `while_running` is open.

### Cleaning mode

A black screen with the keyboard and mouse locked for 30 s, 1 min or 2 min so you can clean them. To leave earlier, hold **both Ctrl keys** for 1.5 s. (Ctrl+Alt+Del always works.)

### Focus mode

While the pomodoro is running, the work phase turns on the Windows focus session (*Do not disturb*, no badges or flashing in the taskbar) and the break turns it off. If you already had a session of your own, Kyse leaves it alone. You can turn this off in Settings › Tools › Timer.

### Time per app

Off by default. `Win+Alt+Shift+U` shows how long each program was in front today and over the last 7 days, not counting stretches of more than 10 minutes without touching anything. Only the program's name and each day's seconds are noted, on the PC, and they are deleted after 30 days or whenever you want.

## Screen

### Quick capture

`Win+Alt+S`: the screen freezes, you drag over an area and it is saved as a PNG in *Pictures › Kyse Captures*; it also stays on the island's shelf so you can drag it to a chat, an email or a folder.

Before it is saved it opens in an editor to crop it, draw arrows and frames, write text and cover what is private. What is covered is erased from the image, not blurred: the squares only keep its average color. `Enter` saves it, `Ctrl+C` copies it without saving, `Ctrl+Z` undoes and the keys `1` to `5` change tool. *Edit before saving*, in Settings › Tools, turns the editor off.

### Pin a capture

`Win+Alt+Shift+S`: mark an area and it stays floating on top of everything, where it was. You can drag it, the wheel makes it bigger, Ctrl + wheel makes it transparent and a double click closes it; right-click to edit, copy or save it.

### Copy text from the screen

`Win+Alt+Shift+T` (or the panel, or the tray): the screen freezes, you mark an area and its text goes to the clipboard using Windows OCR (`Windows.Media.Ocr`, in your language). Esc cancels.

### Color picker

`Win+Alt+C`: the screen freezes with a magnifier that follows the pointer; a click copies the color as `#RRGGBB`, `rgb(…)` or `hsl(…)` (you choose in Settings › Tools).

### Screen ruler

`Win+Alt+E`: point at a gap and it measures from edge to edge, across and down (where the color changes); or drag to measure an area. A click copies `width × height`.

## Text and clipboard

### Clipboard history

`Win+Alt+Z`: the last things you copied (text, 50 entries by default, and the last 10 images with their thumbnail) with a search field; Enter pastes it into the window you were in, `Ctrl+P` pins it at the top and `Del` deletes it. It is kept in memory; only what you pin is written to disk (`portapapeles-fijado.txt`). Anything a password manager marks as private is left out.

### Paste as plain text

`Win+Alt+V`: leaves only the text in the clipboard (no formatting) and pastes it.

### Paste transformed

`Win+Alt+U` in CAPITALS, `Win+Alt+L` in lower case, `Win+Alt+J` on a single line. Your clipboard doesn't change.

### Text actions

Select text in any app and press `Win+Alt+A`: open the link, show the path in File Explorer, write the email, the result of a sum (`12*3+4`, `(1.5+2)/2`, `200*15%`), search the web, translate to the Windows language, ask Claude, CAPITALS, lower case, Title Case, on a single line, copy without formatting and count words. Kyse copies the selection and then leaves the clipboard as it was (every format, images included); in consoles it copies with Ctrl+Insert so it doesn't interrupt anything.

### Clean links

When you copy a link with tracking (`utm_…`, `fbclid`, `si` from YouTube/Spotify…), it is replaced in the clipboard by the clean one.

### Quick accents

Hold a letter (a, e, n, c, ?, $…) and press Space or ← →: a bar appears at the top with its variants (á, ñ, ç, ¿, €…); when you let go of the letter, the one you chose is typed. Off by default; it doesn't act in full-screen games.

### Quick note

`Win+Alt+N`: a small window, always on top, with a text box that saves itself in `notas.txt`. Esc or the same shortcut hide it; Ctrl+A selects everything. It follows light or dark mode.

## Files

### Preview with Space

In File Explorer or on the desktop, Space on a file shows it large without opening it: images, PDFs, videos (whatever Windows can show as a thumbnail) and text files. Esc or Space close it, Enter opens the file, ← → go through what is selected. You can change it to Ctrl+Space; with Space alone, typing to jump to a file keeps working.

### Who's using this file

Select a file or a folder in File Explorer and press `Win+Alt+I`: you get the programs that have it open (what stops you from deleting or moving it); Enter force-closes the one you choose.

### Rename many files

Select files in File Explorer and press `Win+Alt+F2`. Type a pattern and you see the result before you apply it: `Trip #` numbers them (`##` with zeros), `*` is the current name, `old>new` changes a part. The extension doesn't change, and it warns you if two files would have the same name or one already exists.

### Send to phone

Select files in File Explorer and press `Win+Alt+Q`, or use *To phone* on the island's shelf: you get a QR code that the phone opens in its browser to download them, over your home network and without apps or accounts. The address carries a random key and closes by itself after 20 minutes without use or with *Stop sharing*. The first time, the Windows firewall may ask whether to allow connections from the network.

### Receive from phone

`Win+Alt+Shift+Q` or Settings › Clipboard and files: you get a QR code, the phone opens it in its browser, you choose photos or files and they arrive in Downloads over your home network, without apps or accounts. The same random key and the same automatic closing as *Send to phone*.

### Convert images

Select images in File Explorer and press `Win+Alt+Shift+I`: to JPG, to PNG or reduced to 2560, 1920 or 1080 pixels on the longest side. A copy appears next to it; the original isn't touched. It uses the Windows codecs, so HEIC and AVIF need their extension from the Microsoft Store. GIFs are skipped (they would lose their animation).

### Tidy Downloads

`Win+Alt+Shift+D` shows what would be moved: each loose file to the folder for its type (Pictures, Documents, Videos, Music, Compressed, Installers), everything or just one type. Files from the last hour, unfinished downloads and anything it doesn't recognize stay where they are. It doesn't delete or overwrite anything, and the last time can be undone, even on another day.

### Context menu

Settings › Context menu chooses what Kyse adds when you right-click in File Explorer. Everything is grouped in a *Kyse* submenu, and it works on everything you selected at once. Each option comes with its feature: it is in the menu while the feature is added and on, and putting an option in the menu adds its feature. You can also take an option off the menu and keep the feature and its shortcut.

| On | Option | What it does |
|---|---|---|
| Files and folders | Who's using this? | Which program won't let you delete or move it |
| Files | Send to phone | The QR code to download them |
| Files and folders | Leave on the island shelf | To take it out later |
| Files and folders | Rename with a pattern | All the names at once, with a preview |
| Files and folders | Move into a new folder * | Creates it with the selection inside and lets you type its name |
| Images | Convert or shrink image | To JPG, PNG or smaller, as a copy |
| Images | Copy the text in the image | Without opening it |
| Folders | Empty this folder * | What is inside goes to the Recycle Bin and the folder stays |
| Folders | Take everything out of this folder * | Moves what is inside one level up and removes the empty folder |
| Folders | Sort its files by type | Like *Tidy Downloads*, in any folder |
| Folders | Delete empty subfolders * | Shows which ones first; they go to the Recycle Bin |
| Folders | Find duplicates here | Opens the search on that folder |

The ones with * only exist in the menu, are off by default and also work with Kyse closed. The others open Kyse if it is closed.

In Windows 11 the submenu is under *Show more options*: only signed packages can add entries to the first menu. If you don't see *Show more options*, turn it on in the Windows settings for the context menu.

The options that change folders leave whole drives, Windows, program folders and your account's folder alone, and don't follow links to other folders. Those that empty a folder, take out what is inside or delete folders ask first, and nothing is overwritten: a repeated name gets a number. USB sticks and network folders have no Recycle Bin: emptying a folder there warns that the files are deleted for good. Empty subfolders inside `.git`, hidden or system folders are left alone. Turning everything off or removing Kyse takes the submenu away.

### Eject USB

`Win+Alt+Shift+E` ejects the USB drive (if there are several, you choose). If Windows won't allow it, it says which program is using it and lets you close it.

## Sound, mouse and keyboard

### Sound

`Win+Alt+Shift+M` mutes or unmutes the microphone (the one for calls too, if it is a different one). `Win+Alt+O` moves to the next audio output (speakers → headphones → …) with the internal `IPolicyConfig` interface, the same one the Sound panel uses.

### Follow the new device

When you connect headphones or speakers, the sound moves to them and the island tells you.

### Bluetooth headphones

`Win+Alt+Shift+O` connects or disconnects the ones you have already paired, without opening Windows Settings. With several, you get a list.

### Mouse and keyboard

**Text expansion**: you type an abbreviation (`;date`, `;time` or, in Spanish, `;fecha`, `;hora`) and it is replaced by its text. *New abbreviation*, in Settings › Mouse and keyboard, adds your own, with a text of one line or several; click one to change it. **No mouse acceleration** and **focus follows the mouse** (only for this session: when you turn them off or quit, things go back to how they were). **Filters** for phantom clicks and for keys that repeat by mistake.

### Mouse side buttons

Settings › Mouse and keyboard. Back and forward can copy, paste, pause the music, mute the microphone, take a capture, open the launcher, close the tab… In full-screen games they do what they always do.

### Copilot key

Settings › Mouse and keyboard. The one on new keyboards can open the launcher, an app (chosen from a list) or a link, go back to being right Ctrl or the menu key, pause the music, take a capture, mute the microphone… or do nothing. Inside, that key presses Shift + Win + F23, and some keyboards release it right away: on those, right Ctrl can't be held.

### Find the mouse

Press Ctrl twice in a row: the screen goes dark except for a circle that closes in on the pointer.

### Highlight clicks

`Win+Alt+H` turns it on or off: a yellow (left button) or blue (right) circle marks each click, useful for recording or presenting.

### Shortcut cheat sheet

Hold Ctrl for a second without pressing anything else: you get a card with the shortcuts of the app in front (browsers, File Explorer, VS Code, Word, Excel, terminal, Notepad, chats, Spotify) or, if it doesn't know the app, the ones in its menu, as well as the Windows ones. It goes away when you let go of Ctrl.

## Maintenance

### Cleanup

Settings › Cleanup. First it measures how much each thing takes (temporary files more than a day old, Recycle Bin, Chrome, Edge, Brave and Firefox caches, DirectX and graphics card shaders, thumbnails, error reports) and it deletes nothing until you press *Clean*. The browser caches are only cache (paths from BleachBit): never history, cookies or passwords, and an open browser is skipped. Items marked with a shield belong to Windows (system temporary files, Windows Update downloads, Delivery Optimization, dumps, old components with DISM) and Windows asks for permission once for all of them.

### Disk space

Settings › Disk space. Like TreeSize or WizTree: choose a drive or a folder and Kyse goes through it on several threads; you get a block map (each one as big as the room it takes) and the list of what takes the most. Click a block or a folder to go in, *Up* to go back. Each row can be shown in File Explorer or sent to the Recycle Bin (with the Windows confirmation; nothing from Windows or Program Files). It doesn't follow links or junctions, so nothing counts twice. It keeps every folder but only the largest files in each one, to save memory.

### Duplicates

Settings › Duplicates. *My folders* looks in Documents, Downloads, Pictures, Videos, Music and Desktop; *Another folder…* in the one you choose. It compares the content, not the name: first the size, then the first 64 KB and finally the whole file, so it only reads in full what could be the same. Files of 256 KB or more; it skips hidden and system files, `node_modules`, `AppData` and OneDrive files that are only in the cloud (reading them would download them). The groups that waste the most come first; each copy can be shown in File Explorer or sent to the Recycle Bin.

### Performance

Settings › Performance. The apps that open when you sign in, with the same mark Task Manager uses (nothing is deleted). And Windows tweaks taken from WinUtil and similar tools: "End task" in the taskbar, no background apps, minimal visual effects (Kyse's animations stay), high performance plan, no ads or suggestions, less telemetry, no sharing of updates and no hibernation. Before changing anything, Kyse notes the previous value in `originales.txt`; turning the tweak off leaves it exactly as it was. Before the first tweak with a shield it makes a restore point. Kyse never runs as administrator: it opens a copy of itself with permission just for that (`kyse.exe --admin <tasks>`), which then closes. It doesn't include tricks that do nothing or are risky: cleaning the RAM, turning off SysMain, touching the page file or HPET.

### Updates

Settings › Updates. The installed apps that have a newer version according to winget (`winget` source; not the Store, which asks you to accept its own terms). *Update* one or *Update all*: they go one after another, with no windows or wizards, telling you how far along it is; the ones that install for the whole PC make Windows ask for permission. The winget table is read by columns from its header, in any language.

### PC health

Settings › PC health. The state of each drive according to Windows (good, with warnings or bad) and, on laptops, how much capacity the battery has left compared with new and its charge cycles. *More details* asks for permission once to read the wear, temperature, hours of use and read errors of the drives, and the temperature of the motherboard if the PC provides it.

### Uninstall

Settings › Uninstall. The installed apps (the machine's, 64 and 32-bit, and the user's) with their size. *Uninstall* opens the app's own uninstaller; when its entry disappears, Kyse looks for what it left behind: folders with its name in AppData, ProgramData and Program Files (and its install folder) and its keys in `HKCU\Software`. It never suggests anything that also belongs to another installed app (the "Python" folder with other versions inside), or Windows or user folders. *To the recycle bin* sends the folders to the Recycle Bin with the Windows confirmation and deletes the keys after saving them in `copias del registro\*.reg`. If an app is no longer on the disk and only its entry is left, it is marked and the button is *Remove from list*: it saves the entry in the same folder and deletes it (the ones for the whole PC ask for administrator permission).

### Processes

`Win+Alt+Del`: the running programs from most to least memory, with a search field; Enter force-closes the one you choose (unsaved work is lost). Essential Windows processes don't appear.

## Automate

### Automations

Settings › Automations. "When this happens, do that" rules that you turn on and off one by one. When: headphones, an audio output, battery below a %, plugged in or unplugged, a full-screen app, an open app, a time range, a number of displays, the Wi-Fi you connect to, a USB drive you plug in, a while without touching the PC or the return after that while. What: for as long as it lasts, focus, hide the Dock, minimal effects or mute (everything is undone when it ends, when you pause Kyse and when you quit); when it starts, open something, an alert, turn on a profile or set the volume. It can also run one of your functions. *New rule* asks when and what to do; the + on each rule adds another action. They are kept in the `[automations]` section of the configuration, in case you prefer to write them; three examples come turned off.

### Profiles

Settings › Profiles, the quick panel, the launcher or an automation. Several changes at once for a moment: *Work*, *Gaming* and *Class* by default, and the ones you create. Only one can be on; when you remove it, everything goes back to how it was. They have nothing to do with the feature presets, which only say what is installed.

### Custom functions

Settings › Custom functions. Create your own or import other people's: each one is a `.kyse` file you can send as it is. It opens a link or a program, writes a template or runs a script (PowerShell, Python or Node) with the selected text, the clipboard, what you type or the selected files, and pastes, copies or shows the result. They appear in the launcher, in the text actions and in the automations, and can have a shortcut. See [Custom functions](custom-functions.md).

## The app

### Installable features

Settings › Features lists everything by category with *Install* or *Remove*, each maintenance tool separately too. What you remove is turned off and disappears from Settings, the quick panel (empty tabs are hidden) and the tray, and doesn't come back on, even if you edit the configuration, until you install it again. It is saved in `removed`. At the top there are three **presets** so you don't have to go one by one: *Essentials*, *Productivity* and *Everything*. A new installation, or resetting everything, starts with *Essentials* (no maintenance).

### Welcome

The first time it opens: language and colors, which preset to start with (or one by one, by unfolding the list), the look, and the shortcuts that work with what you chose, five at a time from most to least used, which you can change right there. The island is optional: without it, alerts appear in the pill, if you like. With Windows animations turned off, the pages change without moving. You can see it again from Settings › About.

### Settings window

Every option in groups (Essentials, Island, Desktop, Utilities, Automation and Maintenance), with search (no need for accents or capitals) and history. *Essentials* is Kyse's own and can't be removed; the other pages disappear when you remove their features. Open it from *Settings* in the panel, *Settings…* in the tray or with a double click on the icon.

### Appearance

Settings › Appearance: light or dark mode (or the Windows one) or a **color theme** (Kyse dark and light, with the logo's colors; Black for OLED screens; Catppuccin Mocha and Latte, Dracula, Tokyo Night, Nord, One Dark, Gruvbox Dark and Light, Rosé Pine, Solarized Dark and Light) and an accent color for the panel and Settings, turning animations off, and the icon, color and background of the taskbar button. The Settings window draws its own title bar (drag it from the top, double click maximizes and Win+arrows snap it), without back and forward arrows: Alt+← and the mouse side buttons still work.

### Shortcuts your way

In Settings › Keyboard shortcuts, each one has its combination: click it and press the new one (Esc cancels, Backspace goes back to the default). While you choose, Kyse lets go of its shortcuts so the combination reaches the window. It turns down the ones that won't work well: without Ctrl, Alt or Win, Win + a single key, the ones apps use (Ctrl+C, Ctrl+S…), the ones Windows keeps (Alt+Tab, Win+Alt+R…), the ones another Kyse shortcut already uses and the ones another app has. If another app already has one when Kyse starts, the island tells you once and its row is red until you change it.

### Languages

English (the default in a new installation), Spanish, Brazilian Portuguese, French, German, Italian, Russian, Simplified Chinese and Japanese. Change it in Settings › General, without restarting.

### Pause Kyse

The *Pause* button at the bottom of the quick panel (also in Settings › General, in the tray and in the launcher): turns off shortcuts, island, hooks and features without closing the app or touching your settings. The taskbar button shows the pause icon; *Resume* puts everything back.

### Backup

Settings › Advanced: export the configuration to a `.toml`, import it or go back to the default.

### Start with Windows

The user's `Run` key, without administrator permission.

### About

Settings › About: the version, seeing the welcome again and the link to [Vorssaint](https://github.com/vorssaint/vorssaint-utils), the Mac app (Mac only, by another author) that inspired Kyse.

### New versions of Kyse

Settings › About. Once a day Kyse asks GitHub (`api.github.com`) whether there is a new version; it doesn't send anything of yours. You choose between being told (the default), installing it automatically or not checking (`updates = "notify" | "auto" | "off"`). When it installs, it downloads the .zip, checks that it arrived complete and changes its files; if something fails, the previous version stays.
