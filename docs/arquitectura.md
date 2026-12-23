# Cómo está hecho

```
crates/
├─ core/     # configuración, orden y elementos escondidos (arrange.rs), rutas, textos, atajos (shortcuts.rs), funciones
│            # instalables (modules.rs), formato de las funciones propias
│            # (functions.rs), logos (icon.rs) y cálculo del sol (sin Win32)
├─ taskbar/  # kyse_taskbar.dll: entra en el Explorador por el diagnóstico de
│            # XAML y cambia el fondo de la barra (xaml.rs); mensaje en look.rs
├─ setup/    # Kyse-Setup.exe: lleva la app comprimida, la deja en Temp y la abre
│            # con --instalar; build.rs mete los archivos de KYSE_ARCHIVOS
├─ ui/       # interfaz flotante: ventanas Win32 por capas + Direct2D/DirectWrite
│  ├─ lib.rs       coordinador: bucle de animación único, mensajes, eventos hacia la app
│  ├─ island.rs    Dynamic Island y sus 4 anclajes
│  ├─ launcher.rs  botón de ajustes dentro de la barra de tareas
│  ├─ panel.rs     panel rápido (lo de uso diario y "Todos los ajustes")
│  ├─ settings.rs  ventana de Ajustes (barra lateral, buscador, historial) y bienvenida
│  ├─ editor.rs    editores visuales del panel rápido y de la isla abierta
│  ├─ picker.rs    buscador flotante (comandos, portapapeles, procesos)
│  ├─ maint.rs     filas de Limpieza, Espacio en disco (mapa squarified) y Rendimiento
│  ├─ dock/        Dock: mod.rs (ventana, animación, ratón, menú), layout.rs
│  │               (ampliación y rebotes, sin Win32), apps.rs (ventanas abiertas,
│  │               AUMID, abrir y activar), icons.rs (iconos en otro hilo)
│  ├─ widgets.rs   controles compartidos por el panel y Ajustes
│  ├─ screen.rs    monitor, barra de tareas (SHAppBarMessage), pantalla completa
│  ├─ theme.rs     tokens de diseño: colores, medidas, tema claro/oscuro, movimiento
│  ├─ gfx.rs       dibujo con alfa premultiplicado → UpdateLayeredWindow
│  ├─ media.rs     GlobalSystemMediaTransportControls en un hilo MTA
│  ├─ audio.rs     volumen del sistema con callbacks de Core Audio (sin sondeo)
│  ├─ brightness.rs brillo de monitores externos por DDC/CI, en su propio hilo
│  ├─ privacy.rs   micrófono/cámara en uso (registro ConsentStore, sin sondeo)
│  ├─ bluetooth.rs auriculares conectados (DeviceWatcher) y su batería (PnP)
│  ├─ meter.rs     nivel del sonido de salida para las barritas de la isla
│  ├─ tooltip.rs   tooltips nativos de los botones que solo tienen icono
│  ├─ uia.rs       UI Automation de Ajustes (Narrador y lectores de pantalla)
│  ├─ shelf.rs     estante: IDropTarget para soltar y SHDoDragDrop para sacar
│  ├─ notices.rs   cola de avisos de los hilos vigilantes hacia la isla
│  ├─ setup.rs     ventana de instalar, actualizar y quitar Kyse
│  └─ anim.rs      resortes
└─ app/      # binario: bandeja, atajos globales y funciones
   ├─ setup.rs   instalar y quitar: archivos, accesos directos y registro
   └─ features/  keep_awake · paste_plain · quit_app · pin_window · autostart
                 auto_theme · hooks (ganchos de teclado y ratón en su propio hilo:
                 Bloq Mayús, esquinas activas, arrastres hacia el estante,
                 expansión de texto, filtros, bloqueo del modo limpieza)
                 mouse · audio_devices · clipboard_watch · sysmon
                 accessory_battery · quick_actions · cleaning · overlay
                 screen_pick (texto, color, regla y zona sobre la pantalla congelada)
                 crop_lock · mouse_fx (encontrar el ratón, resaltar clics) · accent_bar
                 config_io (exportar/importar) · processes · notes · downloads
                 text_actions (copiar la selección y devolver el portapapeles)
                 window_layout (ventanas en su sitio al cambiar de pantallas y
                 distribuciones con nombre) · app_switch (Alt+º) · shortcut_sheet
                 share_phone (servidor HTTP pequeño y QR) · bulk_rename · automations
                 functions (funciones propias) · taskbar_look (carga la DLL y le manda el aspecto)
                 search (apps, archivos y cuentas del buscador) · pin_capture · monitors
                 rates y world_clock (monedas y horas del buscador) · reminders · images
                 tidy (Descargas) · eject (USB) · app_time
                 desktops (escritorios virtuales) · bluetooth_audio · notifications
                 wireless_battery (HID++, XInput) · agents · claude_limits (`--statusline`)
                 maint/ (limpieza: clean.rs · espacio: disk.rs · ajustes reversibles:
                 tweaks.rs · inicio: startup.rs · winget: updates.rs · registro: reg.rs ·
                 duplicados: dupes.rs · salud: health.rs · desinstalar: uninstall.rs · copia con
                 permiso de administrador: admin.rs)
```

## Iconos

El logo es una navaja abierta que forma la K (*kyse* es «cuchillo» en guaraní).

Los cinco SVG de `assets/` se dibujan desde `crates/core/src/icon.rs`; al cambiarlos, cambia también ese archivo.

| Archivo | Dónde |
|---|---|
| `principal.svg` | Icono del .exe; Ajustes y Acerca de en modo claro |
| `oscuro.svg` | Ajustes y Acerca de en modo oscuro |
| `blanco-sin-fondo.svg` | Bandeja con la barra oscura; opción *Logo de Kyse* del botón |
| `negro-sin-fondo.svg` | Bandeja con la barra clara |
| `pausa.svg` | Bandeja con Kyse en pausa: la navaja cerrada |

Los tres de la bandeja están dibujados sobre una cuadrícula de 16×16 para que salgan nítidos a ese tamaño.

## Cómo funciona la UI

- Ventana `WS_EX_LAYERED | TOPMOST | TOOLWINDOW | NOACTIVATE`: no aparece en la barra de tareas
  ni en Alt+Tab y no roba el foco al hacer clic.
- Se dibuja en un DIB con alfa premultiplicado y se entrega con `UpdateLayeredWindow`:
  los píxeles transparentes dejan pasar los clics a la ventana de abajo.
- Ancho y alto se animan con un resorte amortiguado; el temporizador de animación se detiene
  cuando todo está quieto (0 % de CPU en reposo).
- Las ventanas dentro de la barra de tareas se vuelven a poner encima de ella cada vez que
  cambia la ventana activa (`SetWinEventHook`) y cada 500 ms, porque la barra se coloca
  encima al hacerle clic.
- Si el panel no cabe entre la barra y el borde de la pantalla (escalas de 125 % o más), las
  secciones se pliegan como un acordeón: abrir una cierra la otra.
- El panel sí toma el foco: se cierra al hacer clic fuera, con Alt+Tab o con Escape.
  Se maneja con teclado: Tab / Mayús+Tab o las flechas recorren los controles, Espacio o
  Intro los activan y ← → eligen la posición de la isla.
- El panel sigue el modo claro/oscuro de Windows y usa tu color de énfasis como único acento.
  La isla y el botón de ajustes son siempre negros.
- Si desactivas "Efectos de animación" en Windows, nada se desliza ni se mueve en bucle.
- Ningún módulo de dibujo declara colores: todos salen de `theme.rs`.
- La información multimedia se lee en un hilo aparte cada 700 ms y se avisa a la ventana con
  `PostMessage`.
- Mientras algo se anima, los fotogramas van al ritmo del monitor: un hilo espera cada refresco
  del compositor (`DwmFlush`) y avisa a la ventana (`vsync.rs`). Lo lento (barras, relojes)
  sigue con `SetTimer`, que gasta menos.

## El nombre

Sale de una sola constante, `APP_NAME`, en [`crates/core/src/lib.rs`](../crates/core/src/lib.rs). Al cambiarla, la configuración
pasa a buscarse en `%APPDATA%\<NuevoNombre>` y la anterior no se mueve sola.

## Lo que no hace, a propósito

- **Mezclador por app y volumen por encima del 100 %.** Windows ya trae el suyo.
