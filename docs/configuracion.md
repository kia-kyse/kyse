# Configuración

`%APPDATA%\Kyse\config.toml` (menú → *Editar configuración…*, luego *Recargar configuración*):

```toml
language = "en"          # en | es | pt | fr | de | it | ru | zh | ja
welcomed = true          # false vuelve a enseñar la bienvenida
start_with_windows = false
removed = []             # funciones quitadas, p. ej. ["cleaning", "screen_ruler"]

[keep_awake]
enabled = false
keep_display_on = true
duration_minutes = 0     # 0 = hasta desactivarlo; 30, 60, 120, 240
while_running = []       # p. ej. ["vlc.exe", "obs64.exe"]

[paste_plain]
enabled = true
hotkey = "Super+Alt+V"   # p. ej. "Ctrl+Shift+Alt+V"

[quit_app]
enabled = true
hotkey = "Alt+Q"
hold = true              # hay que mantenerlo un momento
hold_ms = 700            # cuánto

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
notifications = false    # las notificaciones de Windows, también en la isla
notification_codes = true # un clic copia el código de verificación que traigan
agent_alerts = true      # avisar al 80 % y al 95 % de Claude Code o Codex
show_media = true
show_volume = true
scroll_volume = true     # rueda = volumen, Ctrl+rueda = brillo, clic central = silencio
show_lock_keys = true
show_privacy = true      # micrófono y cámara en uso
show_devices = true      # auriculares Bluetooth
shelf = true             # estante de archivos
hide_when_idle = false
reveal_on_hover = true   # oculta, se abre al pasar el ratón por su sitio
notice_pill = true       # isla apagada: píldora solo con los avisos
notice_pill_position = "bottom"  # left | center | right | bottom
hide_in_fullscreen = true
music_bars = true        # barritas al ritmo del sonido real
battery_alerts = true    # aviso de accesorios por debajo del límite
battery_threshold = 20   # %
notice_seconds = 3       # cuánto se ve cada aviso
volume_step = 2          # % por paso de rueda
downloads = true         # aviso al terminar una descarga
laptop_battery = true    # aviso al enchufar/desenchufar el portátil y batería baja
lyrics = true            # letra sincronizada con la isla abierta
lyrics_online = false    # buscar la letra en lrclib.net (si no, solo la guardada en %LOCALAPPDATA%\Kyse\letras)
roundness = 100          # redondeo de las esquinas en % (100 = píldora); slider con vista previa en Ajustes
open_on = "hover"        # hover: vista previa al pasar el ratón; click: solo con un clic
display = "main"         # main | pointer (la pantalla del ratón; no en la barra de tareas)
in_captures = true       # false: la isla no sale en capturas ni al compartir pantalla
pages = ["music", "calendar", "system", "timer", "files", "clipboard", "agents", "watch"]
page_order = []          # sitio de todas, también de las escondidas (lo escribe Ajustes)

[island.parts]           # elementos de la isla abierta (Ajustes › Isla abierta)
order = []               # p. ej. ["transport", "track"]; vacío: como de fábrica
hidden = []              # p. ej. ["output", "gpu", "timer45"]

[island.rest]            # qué se ve en reposo; todo apagado: una píldora vacía
clock = false
date = false
cpu = false
gpu = false
memory = false
download = false
upload = false
battery = false          # la del portátil
accessories = false      # la más baja de auriculares, ratón o mando
ai_limit = false         # el límite de Claude Code o Codex más gastado
ai_tokens = false        # tokens de hoy, sumados

[island.media_sources]   # qué música activa la isla
spotify = true
youtube_music = true
youtube = true
web = true               # otras pestañas del navegador
apps = true              # otras apps

[timer]
minutes = 25             # 5, 10, 15, 25, 45, 60; 0 = pomodoro
work_minutes = 25
break_minutes = 5
focus_dnd = true         # el pomodoro enciende «No molestar» al trabajar

[dock]
enabled = false
position = "bottom"      # bottom | left | right
hide = "overlap"         # never | overlap (cuando una ventana lo tapa) | always
icon_size = 48           # 32–96 px en reposo; si no caben, se encogen
magnification = 60       # % que crece el icono bajo el ratón; 0 = sin ampliación
opacity = 70             # % de opacidad del fondo
show_running = true      # apps abiertas sin fijar, detrás de una raya
indicators = true        # punto bajo las apps abiertas
bounce = true            # rebotar al abrir una app
attention = true         # rebotar cuando una app pide atención
labels = true            # nombre al pasar el ratón
seeded = false           # ya se copiaron las apps de la barra de tareas
# [[dock.items]]         # apps fijadas, en orden: .lnk, .exe, carpeta, archivo
# path = 'C:\Users\yo\Desktop\Notas.lnk'   # o shell:AppsFolder\<AUMID>
# name = ""              # vacío = el nombre de la app

[calendar]
enabled = true
ics_url = ""             # dirección iCal privada (https:// o webcal://)
remind_minutes = 5       # aviso antes de cada reunión; 0 = solo al empezar
countdown = false        # isla cerrada: «Daily 12 min» en la última hora antes
time_left = false        # isla cerrada: lo que le queda a la reunión en curso

[input]
snippets_enabled = false
no_acceleration = false
focus_follows_mouse = false
focus_delay_ms = 250     # espera antes de activar la ventana bajo el puntero
click_filter = false
click_filter_ms = 60     # clics más seguidos que esto se ignoran
key_filter = false
key_filter_ms = 35
quick_accent = false     # mantener una letra + Espacio
find_mouse = true        # Ctrl dos veces
mouse_highlighter = true
mouse_highlighter_hotkey = "Super+Alt+H"
back_button = "normal"   # botones laterales: normal | copy | paste | paste_plain | clipboard_history
forward_button = "normal" # play_pause | next_track | previous_track | mute_mic | task_view | desktop | capture | command_bar | close_tab

[[input.snippets]]       # {date} y {time} (o {fecha} y {hora}): la fecha y la hora
trigger = ";fecha"
text = "{fecha}"

[audio]
mute_mic = true
mute_mic_hotkey = "Super+Alt+Shift+M"
switch_output = true
switch_output_hotkey = "Super+Alt+O"
follow_new_output = true # el sonido pasa a lo que se conecta
bluetooth = true         # conectar auriculares ya emparejados
bluetooth_hotkey = "Super+Alt+Shift+O"

[monitors]               # monitores externos (DDC/CI)
enabled = true
brighter_hotkey = "Super+Alt+PageUp"
darker_hotkey = "Super+Alt+PageDown"
menu_hotkey = "Super+Alt+F3"

[desktops]               # escritorios virtuales
enabled = false
keys = "win_ctrl_alt"    # win_ctrl_alt | alt | none (más un número)
move_left_hotkey = "Super+Ctrl+Shift+Left"
move_right_hotkey = "Super+Ctrl+Shift+Right"

[clipboard]
clean_urls = true
history = true
history_hotkey = "Super+Alt+Z"
history_size = 50
history_images = true   # las 10 últimas imágenes copiadas, solo en memoria
peek = true             # vista previa en el Explorador
peek_key = "space"      # space | ctrl_space

[zones]
enabled = true          # arrastrar con Mayús coloca la ventana en una zona
layout = "columns2"     # columns2 | columns3 | priority | main_and_stack | grid | rows2
gap = 8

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
cleaning_seconds = 60    # 30, 60 o 120
color_format = "hex"     # hex | rgb | hsl
command_bar = true
command_bar_hotkey = "Super+Alt+Space"
search_apps = true       # qué encuentra el buscador, además de lo de Kyse
search_files = true
search_math = true       # también medidas y horas de otras ciudades
search_money = false     # descarga el cambio del día de exchangerate-api.com
reminders = true
reminders_hotkey = "Super+Alt+Shift+R"
convert_images = true
convert_images_hotkey = "Super+Alt+Shift+I"
tidy_downloads = true
tidy_downloads_hotkey = "Super+Alt+Shift+D"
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

[hot_corners]
enabled = false
delay_ms = 300
top_left = "task_view"   # none | task_view | desktop | start_menu | notifications | lock | display_off
top_right = "desktop"
bottom_left = "none"
bottom_right = "none"

[bar]                  # fondo de la barra de tareas
enabled = false
style = "clear"        # clear | tint | acrylic
color = "white"        # los mismos que launcher_color
opacity = 50
hide_line = true
normal_when_maximized = true

# [[bar.screens]]      # una pantalla con otro aspecto (se crea desde Ajustes)
# screen = "…"         # el identificador que le da Windows
# style = "tint"
# color = "black"
# opacity = 80

[functions]            # funciones propias
enabled = true
on = []                # las encendidas, por su nombre de archivo

[profiles]
active = ""            # el que está puesto

[[profiles.list]]
name = "Trabajo"
icon = "work"
actions = ["focus", "keep_awake"]   # lo mismo que hacen las automatizaciones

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
follow_sun = true        # si no, a light_at / dark_at
# latitude = 40.42       # opcional; sin ellas, el centro del país de Windows
# longitude = -3.70
light_at = "07:00"
dark_at = "20:00"

[panel.tabs]           # panel rápido (Ajustes › Panel rápido); vacío: como de fábrica
order = []             # p. ej. ["tools", "general"]
hidden = []            # general | island | alerts | shortcuts | input | desktop | tools | utilities

[panel.rows]           # las filas, cada una dentro de su pestaña
hidden = []            # p. ej. ["profile", "autostart"]

[panel.actions]        # los botones de Acciones rápidas
hidden = []            # theme | empty_bin | desktop_icons | copy_text | cleaning

[appearance]           # panel rápido y Ajustes (la isla siempre es oscura)
theme = "system"       # system | light | dark
accent = "windows"     # windows | blue | teal | green | orange | red | pink | purple
animations = true

[taskbar]
left_margin = 10.0   # súbelo (p. ej. 170) si tapa el botón de Widgets o el de Inicio
launcher = true              # botón de ajustes en la barra
launcher_icon = "kyse"       # kyse | gear | grid | bolt | star | heart | home | dots | robot
launcher_color = "white"     # white | accent | blue | green | orange | pink | purple | red | yellow | black
launcher_background = true   # círculo oscuro detrás del icono
```

Log: `%LOCALAPPDATA%\Kyse\kyse.log`.
