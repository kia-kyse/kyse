# Configuration

`%APPDATA%\Kyse\config.toml` (tray menu → *Edit configuration…*, then *Reload configuration*):

```toml
language = "en"          # en | es | pt | fr | de | it | ru | zh | ja
welcomed = true          # false shows the welcome again
start_with_windows = false
removed = []             # removed features, e.g. ["cleaning", "screen_ruler"]

[keep_awake]
enabled = false
keep_display_on = true
duration_minutes = 0     # 0 = until you turn it off; 30, 60, 120, 240
while_running = []       # e.g. ["vlc.exe", "obs64.exe"]

[paste_plain]
enabled = true
hotkey = "Super+Alt+V"   # e.g. "Ctrl+Shift+Alt+V"

[quit_app]
enabled = true
hotkey = "Alt+Q"
hold = true              # you have to hold it for a moment
hold_ms = 700            # how long

[text_tools]
enabled = true
upper = "Super+Alt+U"
lower = "Super+Alt+L"
single_line = "Super+Alt+J"

[pin_window]
enabled = true
hotkey = "Super+Alt+P"

[island]
enabled = true
position = "top_center"  # top_left | top_center | top_right | taskbar_left
notifications = false    # Windows notifications, on the island too
notification_codes = true # one click copies the verification code they carry
agent_alerts = true      # alert at 80 % and 95 % of Claude Code or Codex
show_media = true
show_volume = true
scroll_volume = true     # wheel = volume, Ctrl+wheel = brightness, middle click = mute
show_lock_keys = true
show_privacy = true      # microphone and camera in use
show_devices = true      # Bluetooth headphones
shelf = true             # file shelf
hide_when_idle = false
reveal_on_hover = true   # hidden, it opens when the mouse goes over its place
notice_pill = true       # island off: a pill with only the alerts
notice_pill_position = "bottom"  # left | center | right | bottom
hide_in_fullscreen = true
music_bars = true        # bars that follow the real sound
battery_alerts = true    # alert for accessories below the limit
battery_threshold = 20   # %
notice_seconds = 3       # how long each alert stays
volume_step = 2          # % per wheel step
downloads = true         # alert when a download finishes
laptop_battery = true    # alert when you plug in/unplug the laptop, and low battery
lyrics = true            # synced lyrics with the island open
lyrics_online = false    # look for lyrics on lrclib.net (if not, only the ones saved in %LOCALAPPDATA%\Kyse\letras)
roundness = 100          # corner roundness in % (100 = pill); slider with preview in Settings
open_on = "hover"        # hover: preview when the mouse goes over it; click: only with a click
display = "main"         # main | pointer (the display with the mouse; not in the taskbar)
in_captures = true       # false: the island is left out of screenshots and screen sharing
pages = ["music", "calendar", "system", "timer", "files", "clipboard", "agents", "watch"]
page_order = []          # place of every one, hidden ones too (written by Settings)

[island.parts]           # items of the open island (Settings › Open island)
order = []               # e.g. ["transport", "track"]; empty: the default
hidden = []              # e.g. ["output", "gpu", "timer45"]

[island.rest]            # what it shows at rest; everything off: an empty pill
clock = false
date = false
cpu = false
gpu = false
memory = false
download = false
upload = false
battery = false          # the laptop's
accessories = false      # the lowest of headphones, mouse or controller
ai_limit = false         # the most used limit of Claude Code or Codex
ai_tokens = false        # today's tokens, added up

[island.media_sources]   # which music wakes the island
spotify = true
youtube_music = true
youtube = true
web = true               # other browser tabs
apps = true              # other apps

[timer]
minutes = 25             # 5, 10, 15, 25, 45, 60; 0 = pomodoro
work_minutes = 25
break_minutes = 5
focus_dnd = true         # the pomodoro turns on "Do not disturb" while you work

[dock]
enabled = false
position = "bottom"      # bottom | left | right
hide = "overlap"         # never | overlap (when a window covers it) | always
icon_size = 48           # 32–96 px at rest; if they don't fit, they shrink
magnification = 60       # % the icon under the mouse grows; 0 = no magnification
opacity = 70             # background opacity in %
show_running = true      # open apps that aren't pinned, after a line
indicators = true        # dot under open apps
bounce = true            # bounce when an app opens
attention = true         # bounce when an app wants attention
labels = true            # name when the mouse goes over it
minimize = "windows"     # windows | genie | scale: how windows go into their icon
previews = false         # the app's windows when the mouse rests on its icon
all_apps = false         # icon that opens a grid with every app
all_apps_hotkey = "Super+Alt+Shift+A"
downloads = false        # the latest downloads, in a fan
bin = false              # the Recycle Bin
seeded = false           # the taskbar's apps were already copied
# [[dock.items]]         # pinned apps, in order: .lnk, .exe, folder, file
# path = 'C:\Users\me\Desktop\Notes.lnk'   # or shell:AppsFolder\<AUMID>
# name = ""              # empty = the app's name

[calendar]
enabled = true
ics_url = ""             # private iCal address (https:// or webcal://)
remind_minutes = 5       # alert before each meeting; 0 = only when it starts
countdown = false        # closed island: "Daily 12 min" during the hour before
time_left = false        # closed island: how much is left of the current meeting

[input]
snippets_enabled = false
no_acceleration = false
focus_follows_mouse = false
focus_delay_ms = 250     # wait before activating the window under the pointer
click_filter = false
click_filter_ms = 60     # clicks closer together than this are ignored
key_filter = false
key_filter_ms = 35
quick_accent = false     # hold a letter + Space
find_mouse = true        # Ctrl twice
mouse_highlighter = true
mouse_highlighter_hotkey = "Super+Alt+H"
back_button = "normal"   # side buttons: normal | copy | paste | paste_plain | clipboard_history
forward_button = "normal" # play_pause | next_track | previous_track | mute_mic | task_view | desktop | capture | command_bar | close_tab

[[input.snippets]]       # {date} and {time}: today's date and the time
trigger = ";date"
text = "{date}"

[audio]
mute_mic = true
mute_mic_hotkey = "Super+Alt+Shift+M"
switch_output = true
switch_output_hotkey = "Super+Alt+O"
follow_new_output = true # sound moves to whatever you connect
bluetooth = true         # connect headphones that are already paired
bluetooth_hotkey = "Super+Alt+Shift+O"

[monitors]               # external monitors (DDC/CI)
enabled = true
brighter_hotkey = "Super+Alt+PageUp"
darker_hotkey = "Super+Alt+PageDown"
menu_hotkey = "Super+Alt+F3"

[desktops]               # virtual desktops
enabled = false
keys = "win_ctrl_alt"    # win_ctrl_alt | alt | none (plus a number)
move_left_hotkey = "Super+Ctrl+Shift+Left"
move_right_hotkey = "Super+Ctrl+Shift+Right"

[clipboard]
clean_urls = true
history = true
history_hotkey = "Super+Alt+Z"
history_size = 50
history_images = true   # the last 10 images copied, only in memory
peek = true             # preview in File Explorer
peek_key = "space"      # space | ctrl_space

[zones]
enabled = true          # dragging with Shift puts the window in a zone
layout = "columns2"     # columns2 | columns3 | priority | main_and_stack | grid | rows2 | own
gap = 8
send_hotkey = "Super+Alt+W"  # the active window, to a zone
# own = [[0.0, 0.0, 0.3, 1.0], [0.3, 0.0, 1.0, 1.0]]  # the ones you drew: left, top, right and bottom, from 0 to 1

[tools]
monitor_in_panel = true
quick_actions = true
copy_text = true
copy_text_hotkey = "Super+Alt+Shift+T"
color_picker = true
color_picker_hotkey = "Super+Alt+C"
screen_ruler = true
screen_ruler_hotkey = "Super+Alt+E"
crop_lock = true
crop_lock_hotkey = "Super+Alt+X"
cleaning_seconds = 60    # 30, 60 or 120
color_format = "hex"     # hex | rgb | hsl
command_bar = true
command_bar_hotkey = "Super+Alt+Space"
search_apps = true       # what the launcher finds, besides Kyse's own things
search_files = true
search_math = true       # units and the time in other cities too
search_money = false     # downloads the day's rates from exchangerate-api.com
reminders = true
reminders_hotkey = "Super+Alt+Shift+R"
convert_images = true
convert_images_hotkey = "Super+Alt+Shift+I"
tidy_downloads = true
tidy_downloads_hotkey = "Super+Alt+Shift+D"
into_new_folder = false  # these four only live in the right-click menu
empty_folder = false
unpack_folder = false
empty_subfolders = false
eject_usb = true
eject_usb_hotkey = "Super+Alt+Shift+E"
app_time = false
app_time_hotkey = "Super+Alt+Shift+U"
pin_capture = true
pin_capture_hotkey = "Super+Alt+Shift+S"
processes = true
processes_hotkey = "Super+Alt+Delete"
notes = true
notes_hotkey = "Super+Alt+N"
file_locks = true
file_locks_hotkey = "Super+Alt+I"
capture = true
capture_hotkey = "Super+Alt+S"
edit_capture = true      # false: it is saved at once, without the editor

[context_menu]           # Settings › Context menu
hidden = []              # options taken off the menu whose feature is still on: "who_uses", "to_phone", "to_shelf",
                         # "rename", "convert_image", "copy_text", "sort_files", "duplicates"

[hot_corners]
enabled = false
delay_ms = 300
top_left = "task_view"   # none | task_view | desktop | start_menu | notifications | lock | display_off
top_right = "desktop"
bottom_left = "none"
bottom_right = "none"

[bar]                  # taskbar background
enabled = false
style = "clear"        # clear | tint | acrylic
color = "white"        # the same ones as launcher_color
opacity = 50
hide_line = true
normal_when_maximized = true

# [[bar.screens]]      # a display with another look (created from Settings)
# screen = "…"         # the identifier Windows gives it
# style = "tint"
# color = "black"
# opacity = 80

[menu_bar]             # Mac-style bar at the top of the main display, with the look of [bar]
enabled = false
hide_taskbar = true    # hides the Windows taskbar while the Dock is on
title = true           # the window's title next to the name of the app

[control_center]       # connections, sound, screen and music in a panel
enabled = false
hotkey = "Super+Alt+Shift+C"

[widgets]              # on the desktop, under the windows
enabled = false
side = "left"          # left | right
clock = true
month = true
weather = true         # from open-meteo.com; nothing is asked for without a city
system = true
batteries = true
agenda = false         # the events of [calendar]
city = ""              # chosen in Settings, with its place
latitude = 0.0
longitude = 0.0
fahrenheit = false

[functions]            # custom functions
enabled = true
on = []                # the ones turned on, by file name

[profiles]
active = ""            # the one in use

[[profiles.list]]
name = "Work"
icon = "work"
actions = ["focus", "keep_awake"]   # the same things automations do

[automations]
enabled = true

[[automations.rules]]
enabled = false
when = "headphones"    # output:… | battery<20 | plugged | unplugged | fullscreen | app:… | time:09:00-18:00
                       # screens:2 | network:… | usb | usb:… | idle:10 | back:10
actions = ["open:spotify:"]
                       # focus | no_dock | no_island | normal_taskbar | light_effects | mute | keep_awake
                       # light | dark | profile:… | open:… | notice:… | volume:30 | function:… | windows:…

[auto_theme]
enabled = false
follow_sun = true        # if not, at light_at / dark_at
# latitude = 40.42       # optional; without them, the center of the country set in Windows
# longitude = -3.70
light_at = "07:00"
dark_at = "20:00"

[panel.tabs]           # quick panel (Settings › Quick panel); empty: the default
order = []             # e.g. ["tools", "general"]
hidden = []            # general | island | alerts | shortcuts | input | desktop | tools | utilities

[panel.rows]           # the rows, each one inside its tab
hidden = []            # e.g. ["profile", "autostart"]

[panel.actions]        # the Quick actions buttons
hidden = []            # theme | empty_bin | desktop_icons | copy_text | cleaning

[appearance]           # quick panel and Settings (the island is always dark)
theme = "system"       # system | light | dark
accent = "windows"     # windows | blue | teal | green | orange | red | pink | purple
animations = true

[taskbar]
left_margin = 10.0   # raise it (e.g. 170) if it covers the Widgets or the Start button
launcher = true              # settings button in the taskbar
launcher_icon = "kyse"       # kyse | gear | grid | bolt | star | heart | home | dots | robot
launcher_color = "white"     # white | accent | blue | green | orange | pink | purple | red | yellow | black
launcher_background = true   # dark circle behind the icon
```

Log: `%LOCALAPPDATA%\Kyse\kyse.log`.
