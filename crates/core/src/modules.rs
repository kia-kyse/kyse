//! Funciones instalables: cada una se puede quitar desde Ajustes › Funciones.
//! Quitada, desaparece del panel, de Ajustes y de la bandeja, y no se carga
//! (sus interruptores se apagan, así que ni su gancho ni su atajo se registran).

use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use crate::config::Config;

/// Lo dice la app al arrancar: `core` no le pregunta nada a Windows.
static WINDOWS_10: AtomicBool = AtomicBool::new(false);

pub fn set_windows_10(yes: bool) {
    WINDOWS_10.store(yes, Ordering::Relaxed);
}

pub fn windows_10() -> bool {
    WINDOWS_10.load(Ordering::Relaxed)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Module {
    // Ventanas
    PinWindow,
    CropLock,
    QuitApp,
    Zones,
    RestoreWindows,
    VirtualDesktops,
    // Ratón y teclado
    Snippets,
    MouseTweaks,
    QuickAccent,
    FindMouse,
    Highlighter,
    MouseButtons,
    CopilotKey,
    // Portapapeles y archivos
    PastePlain,
    TextTools,
    CleanUrls,
    ClipboardHistory,
    Shelf,
    Peek,
    // Sonido
    MuteMic,
    SwitchOutput,
    FollowOutput,
    BluetoothAudio,
    // Energía y pantalla
    KeepAwake,
    AutoTheme,
    MonitorControl,
    // Herramientas
    CommandBar,
    Processes,
    Notes,
    Reminders,
    FileLocks,
    EjectUsb,
    AppTime,
    Capture,
    PinCapture,
    TextActions,
    AltDrag,
    AppWindows,
    ShortcutSheet,
    ShareToPhone,
    BulkRename,
    ConvertImages,
    TidyDownloads,
    Automations,
    ColorPicker,
    ScreenRuler,
    CopyText,
    QuickActions,
    Cleaning,
    SystemMonitor,
    Timer,
    // Dynamic Island
    Island,
    Downloads,
    Calendar,
    Lyrics,
    Notifications,
    // Escritorio
    HotCorners,
    TaskbarLook,
    Dock,
    // Mantenimiento: cada herramienta, por separado.
    CleanUp,
    DiskSpace,
    Performance,
    AppUpdates,
    Duplicates,
    PcHealth,
    Uninstaller,
    // Automatización
    /// Las que escribe o importa cada uno.
    Functions,
    Profiles,
}

impl Module {
    pub const ALL: [Module; 68] = [
        Module::PinWindow,
        Module::CropLock,
        Module::QuitApp,
        Module::Zones,
        Module::RestoreWindows,
        Module::VirtualDesktops,
        Module::Snippets,
        Module::MouseTweaks,
        Module::QuickAccent,
        Module::FindMouse,
        Module::Highlighter,
        Module::MouseButtons,
        Module::CopilotKey,
        Module::PastePlain,
        Module::TextTools,
        Module::CleanUrls,
        Module::ClipboardHistory,
        Module::Shelf,
        Module::Peek,
        Module::MuteMic,
        Module::SwitchOutput,
        Module::FollowOutput,
        Module::BluetoothAudio,
        Module::KeepAwake,
        Module::AutoTheme,
        Module::MonitorControl,
        Module::CommandBar,
        Module::Processes,
        Module::Notes,
        Module::Reminders,
        Module::FileLocks,
        Module::EjectUsb,
        Module::AppTime,
        Module::Capture,
        Module::PinCapture,
        Module::TextActions,
        Module::AltDrag,
        Module::AppWindows,
        Module::ShortcutSheet,
        Module::ShareToPhone,
        Module::BulkRename,
        Module::ConvertImages,
        Module::TidyDownloads,
        Module::ColorPicker,
        Module::ScreenRuler,
        Module::CopyText,
        Module::QuickActions,
        Module::Cleaning,
        Module::SystemMonitor,
        Module::Timer,
        Module::Island,
        Module::Downloads,
        Module::Calendar,
        Module::Lyrics,
        Module::Notifications,
        Module::HotCorners,
        Module::TaskbarLook,
        Module::Dock,
        Module::Profiles,
        Module::Automations,
        Module::Functions,
        Module::CleanUp,
        Module::DiskSpace,
        Module::Performance,
        Module::AppUpdates,
        Module::Duplicates,
        Module::PcHealth,
        Module::Uninstaller,
    ];

    /// Grupo en la página de funciones: el nombre de su página en la barra
    /// lateral o, si tiene una propia, el de su grupo.
    /// Si este Windows puede con ella: la barra de tareas transparente entra en
    /// la barra de Windows 11, y la de Windows 10 es otra cosa.
    pub fn available(self) -> bool {
        self != Module::TaskbarLook || !windows_10()
    }

    /// Las que se ofrecen en este Windows.
    pub fn offered() -> impl Iterator<Item = Module> {
        Module::ALL.into_iter().filter(|m| m.available())
    }

    pub fn category(self) -> &'static str {
        use Module::*;
        match self {
            PinWindow | CropLock | QuitApp | Zones | RestoreWindows | VirtualDesktops | AltDrag | AppWindows => t!("Ventanas"),
            Snippets | MouseTweaks | QuickAccent | FindMouse | Highlighter | MouseButtons | CopilotKey | ShortcutSheet => t!("Ratón y teclado"),
            PastePlain | TextTools | CleanUrls | ClipboardHistory | Shelf | Peek | TextActions | ShareToPhone | BulkRename | ConvertImages | TidyDownloads => t!("Portapapeles y archivos"),
            MuteMic | SwitchOutput | FollowOutput | BluetoothAudio => t!("Sonido"),
            KeepAwake | AutoTheme | MonitorControl => t!("Energía y pantalla"),
            CommandBar | Processes | Notes | Reminders | FileLocks | EjectUsb | AppTime | Capture | PinCapture | ColorPicker | ScreenRuler | CopyText | QuickActions | Cleaning | SystemMonitor | Timer => {
                t!("Herramientas")
            }
            Island | Downloads | Calendar | Lyrics | Notifications => "Dynamic Island",
            HotCorners | TaskbarLook | Dock => t!("Escritorio"),
            Automations | Functions | Profiles => t!("Automatización"),
            CleanUp | DiskSpace | Performance | AppUpdates | Duplicates | PcHealth | Uninstaller => t!("Mantenimiento"),
        }
    }

    pub fn label(self) -> &'static str {
        use Module::*;
        match self {
            PinWindow => t!("Fijar ventanas encima"),
            CropLock => t!("Recortar y fijar"),
            QuitApp => t!("Cerrar la app activa"),
            Zones => t!("Zonas para ventanas"),
            RestoreWindows => t!("Ventanas en su sitio"),
            VirtualDesktops => t!("Escritorios virtuales"),
            MouseButtons => t!("Botones laterales del ratón"),
            CopilotKey => t!("Tecla Copilot"),
            BluetoothAudio => t!("Conectar auriculares Bluetooth"),
            MonitorControl => t!("Control del monitor"),
            PinCapture => t!("Fijar una captura"),
            Notifications => t!("Notificaciones en la isla"),
            Snippets => t!("Expansión de texto"),
            MouseTweaks => t!("Ajustes del ratón y el teclado"),
            QuickAccent => t!("Acentos rápidos"),
            FindMouse => t!("Encontrar el ratón"),
            Highlighter => t!("Resaltar clics"),
            PastePlain => t!("Pegar como texto plano"),
            TextTools => t!("Pegar transformado"),
            CleanUrls => t!("Limpiar enlaces"),
            ClipboardHistory => t!("Historial del portapapeles"),
            Shelf => t!("Estante de archivos"),
            Peek => t!("Vista previa con Espacio"),
            MuteMic => t!("Silenciar el micrófono"),
            SwitchOutput => t!("Cambiar la salida de audio"),
            FollowOutput => t!("Seguir al dispositivo nuevo"),
            KeepAwake => t!("Mantener despierto"),
            AutoTheme => t!("Modo oscuro automático"),
            CommandBar => t!("Buscador rápido"),
            Processes => t!("Procesos"),
            Notes => t!("Nota rápida"),
            FileLocks => t!("Quién usa este archivo"),
            Reminders => t!("Recordatorios"),
            ConvertImages => t!("Convertir imágenes"),
            TidyDownloads => t!("Ordenar Descargas"),
            EjectUsb => t!("Expulsar USB"),
            AppTime => t!("Tiempo por app"),
            Capture => t!("Captura rápida"),
            TextActions => t!("Acciones con el texto"),
            AltDrag => t!("Alt + arrastrar"),
            AppWindows => t!("Ventanas de la misma app"),
            ShortcutSheet => t!("Chuleta de atajos"),
            ShareToPhone => t!("Pasar al móvil"),
            BulkRename => t!("Cambiar el nombre a muchos"),
            Automations => t!("Automatizaciones"),
            ColorPicker => t!("Selector de color"),
            ScreenRuler => t!("Regla de pantalla"),
            CopyText => t!("Copiar texto de la pantalla"),
            QuickActions => t!("Acciones rápidas"),
            Cleaning => t!("Modo limpieza"),
            SystemMonitor => t!("Monitor del sistema"),
            Timer => t!("Temporizador"),
            Island => "Dynamic Island",
            Downloads => t!("Avisos de descargas"),
            Calendar => t!("Calendario en la isla"),
            Lyrics => t!("Letra de lo que suena"),
            HotCorners => t!("Esquinas activas"),
            TaskbarLook => t!("Barra de tareas transparente"),
            Dock => "Dock",
            CleanUp => t!("Limpieza"),
            DiskSpace => t!("Espacio en disco"),
            Performance => t!("Rendimiento"),
            AppUpdates => t!("Actualizaciones"),
            Duplicates => t!("Duplicados"),
            PcHealth => t!("Salud del PC"),
            Uninstaller => t!("Desinstalar"),
            Functions => t!("Funciones propias"),
            Profiles => t!("Perfiles"),
        }
    }

    /// Palabras con las que alguien la buscaría y que no están en su nombre:
    /// sinónimos, para qué sirve y programas parecidos. Sin traducir: la clave
    /// que se pasa a `tr` o `tr_in`.
    pub(crate) fn keywords(self) -> &'static str {
        use Module::*;
        match self {
            PinWindow => n!("siempre visible arriba encima adelante chincheta sujetar anclar"),
            CropLock => n!("miniatura trozo parte ventana flotante pip video en vivo recorte"),
            QuitApp => n!("salir terminar matar mac cmd q alt q cerrar programa ventana"),
            Zones => n!("dividir pantalla organizar acomodar mosaico columnas snap fancyzones mitad partir"),
            RestoreWindows => n!("monitor pantalla recolocar posicion recordar volver acomodar desconectar suspender"),
            VirtualDesktops => n!("espacios trabajo mover ventana cambiar escritorio spaces"),
            MouseButtons => n!("mouse botones extra remapear asignar x1 x2 atras adelante gaming"),
            CopilotKey => n!("teclado remapear cambiar asignar boton ia inteligencia artificial ctrl derecho f23 microsoft tecla"),
            BluetoothAudio => n!("cascos audifonos parlantes emparejar airpods inalambrico sonido vincular"),
            MonitorControl => n!("brillo contraste pantalla externa ddc hdmi displayport entrada subir bajar oscurecer luz"),
            PinCapture => n!("captura pantalla pantallazo flotante referencia pegar imagen encima screenshot snipaste"),
            Notifications => n!("avisos mensajes whatsapp correo codigo verificacion sms otp alertas dos pasos"),
            Snippets => n!("abreviaturas plantillas frases atajos autocompletar texto rapido firma reemplazo escribir"),
            MouseTweaks => n!("mouse aceleracion precision doble clic rebote teclas repetidas foco gaming raton"),
            QuickAccent => n!("tildes enie dieresis simbolos caracteres especiales euro idiomas letras"),
            FindMouse => n!("puntero cursor perdido ubicar localizar mouse donde esta"),
            Highlighter => n!("presentacion grabar tutorial mouse circulo mostrar clic demo ensenar"),
            PastePlain => n!("sin formato plano pegar copiar portapapeles limpio word"),
            TextTools => n!("mayusculas minusculas transformar convertir texto saltos linea unir pegar"),
            CleanUrls => n!("url link privacidad rastreo utm seguimiento limpiar enlace compartir"),
            ClipboardHistory => n!("copiado copiar pegar anteriores ditto lista guardado"),
            Shelf => n!("arrastrar soltar bandeja dejar temporal dropover guardar mover archivos"),
            Peek => n!("quick look previsualizar ver archivo mac espacio pdf imagen foto rapido"),
            MuteMic => n!("mute microfono callar llamada reunion zoom teams discord meet voz"),
            SwitchOutput => n!("parlantes cascos auriculares sonido dispositivo altavoz cambiar salida volumen"),
            FollowOutput => n!("automatico conectar auriculares cascos parlantes sonido usb hdmi"),
            KeepAwake => n!("cafeina insomnio no dormir duerma suspender pantalla encendida bloquear reposo apagar energia"),
            AutoTheme => n!("dark mode noche claro apariencia atardecer amanecer horario vista color"),
            CommandBar => n!("spotlight launcher lanzador abrir programas buscar archivos calculadora comandos raycast powertoys monedas unidades hora"),
            Processes => n!("administrador tareas matar colgado congelado no responde terminar cerrar programa memoria"),
            Notes => n!("bloc apuntes anotar sticky post it papel escribir recordar borrador"),
            FileLocks => n!("bloqueado en uso borrar eliminar no se puede mover desbloquear unlocker carpeta"),
            Reminders => n!("alarma aviso recordar despertador tarea pendiente pizza olvidar hora agenda"),
            ConvertImages => n!("foto fotos jpg jpeg png webp heic achicar comprimir redimensionar tamano peso cambiar formato"),
            TidyDownloads => n!("organizar carpeta limpiar desorden acomodar clasificar archivos bajados"),
            EjectUsb => n!("pendrive memoria flash disco externo desconectar quitar seguro extraer sacar"),
            AppTime => n!("uso pantalla screen time estadisticas productividad horas cuanto programa control"),
            Capture => n!("pantallazo screenshot recorte imprimir pantalla printscreen foto imagen"),
            TextActions => n!("traducir buscar google seleccion calcular claude ia popclip definicion contar palabras"),
            AltDrag => n!("mover ventana cambiar tamano redimensionar linux arrastrar facil alt"),
            AppWindows => n!("alternar alt tab cambiar ventana misma aplicacion mac cmd siguiente"),
            ShortcutSheet => n!("teclas combinaciones ayuda guia cheat sheet teclado aprender hotkeys"),
            ShareToPhone => n!("celular telefono enviar archivos compartir qr wifi android iphone airdrop fotos transferir recibir"),
            BulkRename => n!("renombrar masivo lote varios archivos nombres numerar fotos"),
            Automations => n!("reglas automatico cuando entonces ifttt atajos macro programar disparador"),
            ColorPicker => n!("cuentagotas gotero hex rgb hsl diseno codigo color pantalla tono"),
            ScreenRuler => n!("medir pixeles distancia tamano ancho alto diseno"),
            CopyText => n!("ocr reconocer leer imagen extraer foto video texto"),
            QuickActions => n!("vaciar basura papelera reciclaje ocultar iconos tema oscuro botones"),
            Cleaning => n!("limpiar teclado raton pantalla bloquear teclas trapo polvo"),
            SystemMonitor => n!("cpu ram gpu uso procesador temperatura velocidad red internet recursos rendimiento"),
            Timer => n!("cronometro alarma cuenta regresiva pomodoro estudiar concentracion minutos descanso"),
            Island => n!("isla notch iphone mac musica spotify volumen reloj reproductor bateria"),
            Downloads => n!("bajar archivo navegador chrome terminar notificacion progreso"),
            Calendar => n!("agenda reunion evento cita google outlook ical horario zoom meet"),
            Lyrics => n!("karaoke cancion musica spotify cantar letras verso"),
            HotCorners => n!("esquina borde gesto mac bloquear mostrar escritorio raton rincon"),
            TaskbarLook => n!("translucenttb transparencia vidrio cristal color blur personalizar inicio acrilico"),
            Dock => n!("mac barra aplicaciones iconos lanzador favoritos zoom inferior rocketdock"),
            CleanUp => n!("basura temporales cache liberar espacio ccleaner borrar residuos papelera disco lleno"),
            DiskSpace => n!("almacenamiento lleno treesize windirstat carpetas grandes pesadas ocupa analizar"),
            Performance => n!("lento acelerar optimizar rapido arranque inicio boot fps juegos aligerar"),
            AppUpdates => n!("actualizar nueva version winget programas update al dia instalar"),
            Duplicates => n!("repetidos copias iguales fotos archivos dobles liberar espacio"),
            PcHealth => n!("temperatura smart disco duro ssd vida util desgaste bateria diagnostico falla calor"),
            Uninstaller => n!("eliminar borrar programas quitar restos revo residuos aplicaciones"),
            Functions => n!("extensiones plugins scripts powershell personalizar crear importar guion"),
            Profiles => n!("modos trabajo juego clase estudio noche concentracion cambiar configuracion"),
        }
    }

    pub fn description(self) -> &'static str {
        use Module::*;
        match self {
            PinWindow => t!("Una ventana siempre visible, con un atajo"),
            CropLock => t!("Una parte de una ventana, flotando encima"),
            QuitApp => t!("Alt+Q cierra la app, como en Mac"),
            Zones => t!("Arrastra una ventana con Mayús y suéltala en una zona"),
            RestoreWindows => t!("Al volver a conectar una pantalla, cada ventana vuelve a donde estaba"),
            VirtualDesktops => t!("Ve a cualquier escritorio o llévate la ventana, con el teclado"),
            MouseButtons => t!("Que atrás y adelante hagan otra cosa: copiar, pausar, capturar…"),
            CopilotKey => t!("Que abra el buscador, una app o un enlace, o que vuelva a ser Ctrl derecho"),
            BluetoothAudio => t!("Conéctalos o desconéctalos con un atajo, sin abrir Configuración"),
            MonitorControl => t!("Brillo, contraste y entrada de los monitores externos, desde el teclado"),
            PinCapture => t!("Una zona de la pantalla se queda flotando encima de todo"),
            Notifications => t!("Las de Windows, con los códigos listos para copiar"),
            Snippets => t!("Un atajo escrito se cambia por un texto"),
            MouseTweaks => t!("Sin aceleración, foco que sigue al ratón y filtros"),
            QuickAccent => t!("Mantén una letra para elegir su acento"),
            FindMouse => t!("Ctrl dos veces señala el puntero"),
            Highlighter => t!("Un círculo marca cada clic"),
            PastePlain => t!("Pega sin formato"),
            TextTools => t!("Mayúsculas, minúsculas o una línea"),
            CleanUrls => t!("Quita el rastreo de los enlaces copiados"),
            ClipboardHistory => t!("Lo último que copiaste, con búsqueda"),
            Shelf => t!("Deja archivos en la isla para después"),
            Peek => t!("Mira un archivo del Explorador sin abrirlo"),
            MuteMic => t!("Silencia o reactiva desde cualquier app"),
            SwitchOutput => t!("Altavoces, auriculares… con un atajo"),
            FollowOutput => t!("Al conectar unos auriculares, el sonido pasa a ellos"),
            KeepAwake => t!("Que el PC no se suspenda"),
            AutoTheme => t!("Claro de día, oscuro de noche"),
            CommandBar => t!("Un campo que encuentra y hace cualquier cosa de Kyse"),
            Processes => t!("Busca un proceso y ciérralo"),
            Notes => t!("Una nota flotante que se guarda sola"),
            FileLocks => t!("Qué programa no te deja borrar o mover un archivo"),
            Reminders => t!("Escribe en el buscador «en 20 min sacar la pizza» y Kyse te avisa"),
            ConvertImages => t!("Pasa a JPG o PNG, o reduce, las imágenes seleccionadas en el Explorador"),
            TidyDownloads => t!("Lleva cada archivo suelto a la carpeta de su tipo, y se puede deshacer"),
            EjectUsb => t!("Expulsa un disco USB y, si no se deja, dice qué programa lo usa"),
            AppTime => t!("Cuánto usaste cada programa hoy y esta semana. Se guarda solo en este PC"),
            Capture => t!("Una zona de la pantalla, directa al estante de la isla"),
            TextActions => t!("Selecciona texto y búscalo, tradúcelo, calcúlalo o cámbialo"),
            AltDrag => t!("Mueve una ventana desde cualquier punto con Alt pulsado; con el botón derecho, la cambia de tamaño"),
            AppWindows => t!("Pasa a la siguiente ventana de la app que estás usando, como en Mac"),
            ShortcutSheet => t!("Mantén Ctrl un momento y salen los atajos de la app que tienes delante"),
            ShareToPhone => t!("Archivos del PC al móvil con un QR, por la red de casa y sin nube"),
            BulkRename => t!("Varios archivos a la vez, con vista previa: numerar, reemplazar o añadir texto"),
            Automations => t!("Reglas «cuando pase esto, haz aquello»: auriculares, batería, juegos y apps"),
            ColorPicker => t!("Copia el color de cualquier punto"),
            ScreenRuler => t!("Mide en píxeles"),
            CopyText => t!("El texto de una imagen, al portapapeles"),
            QuickActions => t!("Tema, papelera e iconos en un clic"),
            Cleaning => t!("Bloquea teclado y ratón para limpiarlos"),
            SystemMonitor => t!("CPU, memoria, red y batería"),
            Timer => t!("Cuenta atrás y pomodoro en la isla"),
            Island => t!("Música, avisos y estante arriba de la pantalla"),
            Downloads => t!("La isla avisa cuando termina una descarga"),
            Calendar => t!("La próxima reunión y cuánto falta"),
            Lyrics => t!("La letra sincronizada con la canción"),
            HotCorners => t!("Acciones al llevar el ratón a una esquina"),
            TaskbarLook => t!("Transparente, de un color o de cristal"),
            Dock => t!("Tus apps en una barra con ampliación, como en Mac"),
            Profiles => t!("Trabajo, Juego, Clase: varios cambios a la vez, con un clic o con una regla"),
            Functions => t!("Crea las tuyas o importa las de otros: enlaces, plantillas y guiones"),
            CleanUp => t!("Borra temporales, cachés y lo que hay en la papelera"),
            DiskSpace => t!("Un mapa de lo que más ocupa"),
            Performance => t!("Apps que se abren al iniciar y ajustes que aligeran Windows"),
            AppUpdates => t!("Pone al día las apps instaladas, con winget"),
            Duplicates => t!("Encuentra archivos repetidos, aunque tengan otro nombre"),
            PcHealth => t!("Discos, batería y temperaturas"),
            Uninstaller => t!("Quita apps y lo que dejan olvidado"),
        }
    }

    /// Apaga sus interruptores (al quitarla).
    pub fn turn_off(self, c: &mut Config) {
        use Module::*;
        match self {
            PinWindow => c.pin_window.enabled = false,
            CropLock => c.tools.crop_lock = false,
            QuitApp => c.quit_app.enabled = false,
            Zones => c.zones.enabled = false,
            RestoreWindows => c.zones.restore_windows = false,
            VirtualDesktops => c.desktops.enabled = false,
            MouseButtons => {
                c.input.back_button = Default::default();
                c.input.forward_button = Default::default();
            }
            CopilotKey => c.input.copilot_key = Default::default(),
            BluetoothAudio => c.audio.bluetooth = false,
            MonitorControl => c.monitors.enabled = false,
            PinCapture => c.tools.pin_capture = false,
            Notifications => c.island.notifications = false,
            Snippets => c.input.snippets_enabled = false,
            MouseTweaks => {
                c.input.no_acceleration = false;
                c.input.focus_follows_mouse = false;
                c.input.click_filter = false;
                c.input.key_filter = false;
            }
            QuickAccent => c.input.quick_accent = false,
            FindMouse => c.input.find_mouse = false,
            Highlighter => c.input.mouse_highlighter = false,
            PastePlain => c.paste_plain.enabled = false,
            TextTools => c.text_tools.enabled = false,
            CleanUrls => c.clipboard.clean_urls = false,
            ClipboardHistory => c.clipboard.history = false,
            Shelf => c.island.shelf = false,
            Peek => c.clipboard.peek = false,
            MuteMic => c.audio.mute_mic = false,
            SwitchOutput => c.audio.switch_output = false,
            FollowOutput => c.audio.follow_new_output = false,
            KeepAwake => c.keep_awake.enabled = false,
            AutoTheme => c.auto_theme.enabled = false,
            CommandBar => c.tools.command_bar = false,
            Processes => c.tools.processes = false,
            Notes => c.tools.notes = false,
            FileLocks => c.tools.file_locks = false,
            Reminders => c.tools.reminders = false,
            ConvertImages => c.tools.convert_images = false,
            TidyDownloads => c.tools.tidy_downloads = false,
            EjectUsb => c.tools.eject_usb = false,
            AppTime => c.tools.app_time = false,
            Capture => c.tools.capture = false,
            TextActions => c.tools.text_actions = false,
            AltDrag => c.input.alt_drag = false,
            AppWindows => c.input.app_windows = false,
            ShortcutSheet => c.input.shortcut_sheet = false,
            ShareToPhone => c.tools.share_phone = false,
            BulkRename => c.tools.bulk_rename = false,
            Automations => c.automations.enabled = false,
            Functions => c.functions.enabled = false,
            Profiles => c.profiles.active.clear(),
            ColorPicker => c.tools.color_picker = false,
            ScreenRuler => c.tools.screen_ruler = false,
            CopyText => c.tools.copy_text = false,
            QuickActions => c.tools.quick_actions = false,
            Cleaning => {}
            SystemMonitor => c.tools.monitor_in_panel = false,
            Timer => c.timer.running = false,
            Island => c.island.enabled = false,
            Downloads => c.island.downloads = false,
            Calendar => c.calendar.enabled = false,
            Lyrics => c.island.lyrics = false,
            HotCorners => c.hot_corners.enabled = false,
            TaskbarLook => c.bar.enabled = false,
            Dock => c.dock.enabled = false,
            // Solo hace algo cuando se le pide: no hay nada que apagar.
            CleanUp | DiskSpace | Performance | AppUpdates | Duplicates | PcHealth | Uninstaller => {}
        }
    }

    /// Enciende su interruptor principal (al instalarla otra vez).
    pub fn turn_on(self, c: &mut Config) {
        use Module::*;
        let defaults = Config::default();
        match self {
            PinWindow => c.pin_window.enabled = true,
            CropLock => c.tools.crop_lock = true,
            QuitApp => c.quit_app.enabled = true,
            Zones => c.zones.enabled = true,
            RestoreWindows => c.zones.restore_windows = true,
            VirtualDesktops => c.desktops.enabled = true,
            BluetoothAudio => c.audio.bluetooth = true,
            MonitorControl => c.monitors.enabled = true,
            PinCapture => c.tools.pin_capture = true,
            Notifications => c.island.notifications = true,
            Snippets => c.input.snippets_enabled = true,
            MouseTweaks | MouseButtons | CopilotKey | Cleaning | Timer | Profiles => {}
            QuickAccent => c.input.quick_accent = true,
            FindMouse => c.input.find_mouse = true,
            Highlighter => c.input.mouse_highlighter = true,
            PastePlain => c.paste_plain.enabled = true,
            TextTools => c.text_tools.enabled = true,
            CleanUrls => c.clipboard.clean_urls = true,
            ClipboardHistory => c.clipboard.history = true,
            Shelf => c.island.shelf = true,
            Peek => c.clipboard.peek = true,
            MuteMic => c.audio.mute_mic = true,
            SwitchOutput => c.audio.switch_output = true,
            FollowOutput => c.audio.follow_new_output = true,
            KeepAwake => {}
            AutoTheme => c.auto_theme.enabled = true,
            CommandBar => c.tools.command_bar = true,
            Processes => c.tools.processes = true,
            Notes => c.tools.notes = true,
            FileLocks => c.tools.file_locks = true,
            Reminders => c.tools.reminders = true,
            ConvertImages => c.tools.convert_images = true,
            TidyDownloads => c.tools.tidy_downloads = true,
            EjectUsb => c.tools.eject_usb = true,
            AppTime => c.tools.app_time = true,
            Capture => c.tools.capture = true,
            TextActions => c.tools.text_actions = true,
            AltDrag => c.input.alt_drag = true,
            AppWindows => c.input.app_windows = true,
            ShortcutSheet => c.input.shortcut_sheet = true,
            ShareToPhone => c.tools.share_phone = true,
            BulkRename => c.tools.bulk_rename = true,
            Automations => c.automations.enabled = true,
            Functions => c.functions.enabled = true,
            ColorPicker => c.tools.color_picker = true,
            ScreenRuler => c.tools.screen_ruler = true,
            CopyText => c.tools.copy_text = true,
            QuickActions => c.tools.quick_actions = true,
            SystemMonitor => c.tools.monitor_in_panel = defaults.tools.monitor_in_panel,
            Island => c.island.enabled = true,
            Downloads => c.island.downloads = true,
            Calendar => c.calendar.enabled = true,
            Lyrics => c.island.lyrics = true,
            HotCorners => c.hot_corners.enabled = true,
            TaskbarLook => c.bar.enabled = true,
            Dock => c.dock.enabled = true,
            CleanUp | DiskSpace | Performance | AppUpdates | Duplicates | PcHealth | Uninstaller => {}
        }
    }
}

/// Lee las funciones quitadas. Hasta la 2026-12-22 el mantenimiento era una
/// sola (`maintenance`): pasa a ser las siete. Un nombre que no se conoce se
/// ignora, en vez de dar por rota la configuración entera.
pub(crate) fn read_removed<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Module>, D::Error> {
    use serde::de::{value, IntoDeserializer};
    use Module::*;
    let mut removed = Vec::new();
    for name in Vec::<String>::deserialize(d)? {
        let found: Vec<Module> = if name == "maintenance" {
            vec![CleanUp, DiskSpace, Performance, AppUpdates, Duplicates, PcHealth, Uninstaller]
        } else {
            let de: value::StrDeserializer<value::Error> = name.as_str().into_deserializer();
            Module::deserialize(de).into_iter().collect()
        };
        for module in found {
            if !removed.contains(&module) {
                removed.push(module);
            }
        }
    }
    Ok(removed)
}

/// Listas preparadas de funciones, para no tener que elegir una a una.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    Essentials,
    Productivity,
    Everything,
}

impl Preset {
    pub const ALL: [Preset; 3] = [Preset::Essentials, Preset::Productivity, Preset::Everything];

    pub fn label(self) -> &'static str {
        match self {
            Preset::Essentials => t!("Esenciales"),
            Preset::Productivity => t!("Productividad"),
            Preset::Everything => t!("Completo"),
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Preset::Essentials => t!("La isla, el buscador, el portapapeles, las capturas y poco más"),
            Preset::Productivity => t!("Lo esencial y además ventanas, notas, calendario, texto y archivos"),
            Preset::Everything => t!("Todas las funciones de Kyse"),
        }
    }

    pub fn has(self, module: Module) -> bool {
        use Module::*;
        let essential = matches!(
            module,
            Island | Shelf | CommandBar | ClipboardHistory | PastePlain | Capture | CopyText | PinWindow | KeepAwake | SwitchOutput | QuickActions
        );
        match self {
            Preset::Essentials => essential,
            Preset::Productivity => {
                essential
                    || matches!(
                        module,
                        Zones | RestoreWindows
                            | AppWindows
                            | Snippets
                            | ShortcutSheet
                            | TextTools
                            | CleanUrls
                            | TextActions
                            | BulkRename
                            | Peek
                            | FileLocks
                            | Reminders
                            | ConvertImages
                            | TidyDownloads
                            | EjectUsb
                            | ShareToPhone
                            | MuteMic
                            | FollowOutput
                            | Notes
                            | Timer
                            | Calendar
                            | Downloads
                            | Automations
                            | Profiles
                            | AutoTheme
                            | PinCapture
                            | MonitorControl
                            | BluetoothAudio
                            | VirtualDesktops
                            | CleanUp
                            | DiskSpace
                            | Performance
                            | AppUpdates
                            | Duplicates
                            | PcHealth
                            | Uninstaller
                    )
            }
            Preset::Everything => true,
        }
    }

    pub fn count(self) -> usize {
        Module::offered().filter(|m| self.has(*m)).count()
    }
}

impl Config {
    /// La lista que coincide con lo instalado, si hay alguna.
    pub fn preset(&self) -> Option<Preset> {
        Preset::ALL.into_iter().find(|p| Module::offered().all(|m| p.has(m) == self.installed(m)))
    }

    /// Deja instalado justo lo de la lista. Lo que ya estaba se queda como
    /// está; lo que vuelve se enciende solo si de fábrica viene encendido.
    pub fn use_preset(&mut self, preset: Preset) {
        let factory = Config::default();
        for module in Module::offered() {
            match (preset.has(module), self.installed(module)) {
                (true, false) => {
                    let mut off = factory.clone();
                    module.turn_off(&mut off);
                    self.removed.retain(|&m| m != module);
                    if off != factory {
                        module.turn_on(self);
                    }
                }
                (false, true) => self.set_installed(module, false),
                _ => {}
            }
        }
    }

    pub fn installed(&self, module: Module) -> bool {
        module.available() && !self.removed.contains(&module)
    }

    /// Instala o quita una función.
    pub fn set_installed(&mut self, module: Module, installed: bool) {
        self.removed.retain(|&m| m != module);
        if installed {
            module.turn_on(self);
        } else {
            self.removed.push(module);
            module.turn_off(self);
        }
    }

    /// Por si se editó el archivo a mano: lo quitado sigue apagado.
    pub fn enforce_removed(&mut self) {
        for module in self.removed.clone() {
            module.turn_off(self);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_leave_exactly_their_list() {
        let mut c = Config::default();
        assert_eq!(c.preset(), Some(Preset::Everything));
        for preset in [Preset::Essentials, Preset::Productivity, Preset::Everything, Preset::Essentials] {
            c.use_preset(preset);
            assert_eq!(c.preset(), Some(preset));
            assert_eq!(c.removed.len(), Module::ALL.len() - preset.count());
        }
        assert!(c.island.enabled && !c.tools.notes);
        // Vuelve lo que venía encendido; el Dock, apagado de fábrica, no.
        c.use_preset(Preset::Everything);
        assert!(c.tools.notes && !c.dock.enabled && c.installed(Module::Dock));
        assert!(Module::ALL.into_iter().all(|m| !Preset::Essentials.has(m) || Preset::Productivity.has(m)));
    }

    /// Lo de todo el proceso no se toca aquí: estropearía las otras pruebas.
    #[test]
    fn everything_is_offered_on_windows_11() {
        assert!(!windows_10());
        assert_eq!(Module::offered().count(), Module::ALL.len());
    }

    #[test]
    fn maintenance_split_keeps_what_was_removed() {
        let old = Config::parse("removed = [\"notes\", \"maintenance\", \"algo_futuro\"]\n").unwrap();
        assert_eq!(old.removed.len(), 8);
        assert!(!old.installed(Module::Notes) && !old.installed(Module::CleanUp) && !old.installed(Module::Uninstaller));
        let mut one = Config::parse("removed = [\"notes\"]\n").unwrap();
        assert!(one.installed(Module::PcHealth));
        one.set_installed(Module::Duplicates, false);
        assert!(one.installed(Module::CleanUp) && !one.installed(Module::Duplicates));
        // De fábrica no viene ninguna.
        assert!(Module::ALL.into_iter().all(|m| m.category() != Module::CleanUp.category() || !Preset::Essentials.has(m)));
    }

    #[test]
    fn removing_turns_off_and_survives_a_save() {
        let mut c = Config::default();
        c.set_installed(Module::Island, false);
        assert!(!c.island.enabled && !c.installed(Module::Island));
        let back = Config::parse(&c.to_toml().unwrap()).unwrap();
        assert_eq!(back.removed, vec![Module::Island]);
        c.set_installed(Module::Island, true);
        assert!(c.island.enabled && c.installed(Module::Island));
        for m in Module::ALL {
            assert!(!m.label().is_empty() && !m.category().is_empty());
        }
    }
}
