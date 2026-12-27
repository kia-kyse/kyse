<p align="center">
  <img src="assets/main.svg" width="128" alt="Logo de Kyse">
</p>

<h1 align="center">Kyse</h1>

<p align="center">
  La navaja suiza de tu barra de tareas.<br>
  Instala solo lo que usas.
</p>

<p align="center">
  <a href="README.md">English</a> ·
  <a href="#instalar">Instalar</a> ·
  <a href="#todo-lo-que-hace">Funciones</a> ·
  <a href="#privada-de-fábrica">Privacidad</a> ·
  <a href="#documentación">Documentación</a> ·
  <a href="CONTRIBUTING.md">Colaborar</a>
</p>

<p align="center">
  <a href="#qué-necesitas"><img src="https://img.shields.io/badge/Windows-10%20%7C%2011-15140F" alt="Windows 10 y 11, 64 bits"></a>
  <a href="#qué-necesitas"><img src="https://img.shields.io/badge/Rust-1.88%2B-E44849" alt="Rust 1.88 o posterior"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/licencia-GPL--3.0--or--later-FDAD10" alt="Licencia GPL 3.0 o posterior"></a>
</p>

<p align="center">
  <img src="docs/img/panel-island-es.png" width="196" alt="El panel rápido en la pestaña de la isla">
  <img src="docs/img/panel-input-es.png" width="196" alt="El panel rápido en la pestaña de ratón y teclado">
  <img src="docs/img/panel-desktop-es.png" width="196" alt="El panel rápido en la pestaña de escritorio">
  <img src="docs/img/panel-tools-es.png" width="196" alt="El panel rápido en la pestaña de herramientas, con el monitor del sistema">
</p>

Una Dynamic Island, un Dock, un buscador, zonas para ventanas, historial del portapapeles, capturas, limpieza del disco y
más de sesenta funciones en una sola app. Sin cuenta, sin telemetría y sin suscripción.

**Ligera con tu PC: menos del 0,01 % de CPU y unos 22 MB de memoria en segundo plano.** [Cómo se midió](#ligera-con-tu-pc).

Kyse está **inspirada en [Vorssaint](https://github.com/vorssaint/vorssaint-utils), para Mac, pero diseñada para Windows**. Es un proyecto
independiente, escrito en Rust. *Kyse* significa «cuchillo» en guaraní.

## Instala solo lo que usas

Elige funciones una a una o empieza con una lista preparada: *Esenciales*, *Productividad* o *Completo*. Lo que quitas deja
de funcionar y desaparece de Ajustes, del panel y de la bandeja.

<p align="center">
  <img src="docs/img/features-es.png" width="720" alt="Ajustes, página Funciones: cada una con su botón para quitarla o instalarla">
</p>

Puedes ordenar o esconder las pestañas y los botones del panel, elegir entre catorce temas de colores además del claro y el oscuro, cambiar
cada atajo y exportar tus ajustes. Está en español, inglés, portugués de Brasil, francés, alemán, italiano, ruso, chino
simplificado y japonés.

## Ligera con tu PC

Kyse es un programa nativo de Windows: sin Electron y sin un navegador dentro. El instalador pesa unos 3 MB.

| En segundo plano | Kyse 0.1.1 |
| --- | --- |
| CPU | Entre 0,005 y 0,006 % del procesador (menos del 0,1 % de un núcleo) |
| Memoria propia | 22 MB al arrancar, unos 34 MB después de abrir y cerrar Ajustes y los paneles |
| Memoria con lo que comparte con Windows | 59 MB al arrancar, unos 82 MB después de ese uso |

Medido en Windows 11 con un Ryzen 5 5500X3D, en dos minutos separados, en una copia de prueba con ajustes de uso diario: la isla,
el Dock y el botón de la barra encendidos. Sube mientras la usas, hasta unos 118 MB en esa prueba contando lo que comparte, y
depende de tu PC y de las funciones que enciendas.

## Todo lo que hace

### Dynamic Island

- **Música.** Lo que suena, con carátula, controles, salida de audio y la letra sincronizada, si la enciendes.
- **Avisos.** Volumen, Bloq Mayús, micrófono y cámara en uso, auriculares que se conectan, batería baja y descargas que terminan.
- **Calendario.** Tu próxima reunión y cuánto falta, desde la dirección iCal de tu calendario.
- **Temporizador.** Cuenta atrás o pomodoro, con la concentración de Windows mientras trabajas.
- **Estante.** Suelta archivos en la isla y sácalos después en otra carpeta o app.
- **Agentes de IA.** Tokens de hoy de Claude Code y Codex, lo que llevas de tus límites y cuándo se renuevan.
- **Notificaciones de Windows.** También en la isla, con un clic para copiar los códigos de verificación.

<p align="center">
  <img src="docs/img/island-es.png" width="720" alt="La isla abierta en cuatro de sus páginas: música, sistema, calendario y temporizador">
</p>

### Buscador

- **Todo desde un campo.** `Win+Alt+Espacio` abre apps, archivos, herramientas y ajustes.
- **Cuentas y medidas.** `200 * 15%`, `10 mi en km`, `hora en Tokio` y, si lo enciendes, `100 usd en euros`.
- **Recordatorios.** Escribe `en 20 min sacar la pizza` y la isla te avisa.

<p align="center">
  <img src="docs/img/launcher-es.png" width="560" alt="El buscador con el resultado de una conversión y varias herramientas">
</p>

### Ventanas, Dock y barra de tareas

- **Zonas.** Arrastra una ventana con Mayús y suéltala en su sitio, o mándala con el teclado. Dibuja tus propias zonas, distintas en cada monitor.
- **Ventanas en su sitio.** Cada una vuelve a donde estaba al cambiar de pantallas o salir de la suspensión.
- **Distribuciones con nombre.** Guarda cómo están las ventanas y vuelve a ponerlas así cuando quieras.
- **Fijar encima.** Deja una ventana siempre a la vista, o solo un recorte de ella en vivo.
- **Alt + arrastrar.** Mueve o cambia de tamaño una ventana desde cualquier punto.
- **Escritorios virtuales.** Ve a un escritorio por su número y llévate la ventana.
- **Dock.** Tus apps en una barra con ampliación, con vistas previas de sus ventanas, una cuadrícula con todas las apps, Descargas y la Papelera. Las ventanas pueden entrar en él con el efecto genio.
- **Centro de control.** Wi-Fi, Bluetooth, luz nocturna, brillo, volumen y música en un solo panel.
- **Widgets de escritorio.** Reloj, calendario, tiempo, baterías y más sobre el fondo de pantalla.
- **Barra de tareas transparente.** Transparente, de un color o de cristal esmerilado.

### Teclado y ratón

- **Expansión de texto.** Escribe `;fecha` y sale la fecha. Los atajos los pones tú.
- **Acentos rápidos.** Mantén una letra y elige su variante.
- **Tecla Copilot y botones laterales.** Ponles la acción que quieras.
- **Chuleta de atajos.** Mantén Ctrl y verás los atajos de la app que tienes delante.
- **Cerrar la app activa.** `Alt+Q`, manteniéndolo un momento para no cerrar nada sin querer.
- **Ratón.** Sin aceleración, foco que sigue al puntero, filtro de clics repetidos y esquinas activas.

### Portapapeles y archivos

- **Historial.** Busca entre los textos y las imágenes que copiaste, y fija lo que más uses.
- **Pegar transformado.** Sin formato, en mayúsculas, en minúsculas o en una sola línea.
- **Acciones con el texto.** Traduce, busca, calcula o cambia el texto seleccionado en cualquier app.
- **Limpiar enlaces.** Quita el rastreo de los enlaces que copias.
- **Vista previa con Espacio.** Mira imágenes, PDF, vídeos y texto sin abrirlos.
- **Pasar al móvil y recibir.** Con un código QR, por la red de casa y sin instalar nada en el teléfono.
- **Archivos en lote.** Cambia nombres, convierte imágenes y ordena Descargas.
- **Menú contextual.** Un submenú *Kyse* al hacer clic derecho en archivos y carpetas: quién los está usando, enviar al celular, convertir, juntar en una carpeta nueva, vaciar una carpeta sin borrarla y más. Tú eliges cuáles.
- **Quién usa este archivo.** Descubre qué programa no te deja borrarlo o expulsar el USB.

### Pantalla

- **Captura rápida.** Marca una zona, recórtala, añade flechas o texto, tapa lo privado y arrástrala desde la isla, o déjala flotando encima de todo.
- **Copiar texto de la pantalla.** Reconoce el texto de cualquier zona con el OCR de Windows.
- **Selector de color y regla.** Copia un color o mide un hueco en píxeles.
- **Monitores externos.** Brillo, contraste y entrada, sin tocar los botones del monitor.
- **Modo oscuro automático.** Claro de día y oscuro de noche.
- **Mantener despierto.** Con duración o mientras un programa esté abierto.

### Mantenimiento

- **Limpieza.** Mide temporales, cachés y Papelera, y no borra nada hasta que lo pides.
- **Espacio en disco y duplicados.** Mira qué ocupa más y qué está repetido.
- **Desinstalar.** Quita una app y revisa lo que dejó atrás.
- **Actualizaciones.** Las apps con versión nueva, según winget.
- **Rendimiento.** Apps de inicio y ajustes de Windows que se pueden deshacer.
- **Salud del PC.** El estado de los discos y de la batería.

### Automatizar

- **Automatizaciones.** «Cuando pase esto, haz aquello»: auriculares, batería, wifi, USB, horas, pantallas o apps.
- **Perfiles.** Varios cambios a la vez para trabajar, jugar o dar clase. Al quitarlos, todo vuelve a como estaba.
- **Funciones propias.** Tus guiones en PowerShell, Python o Node, en archivos que puedes compartir.

La [lista completa](docs/features.md) explica cómo se usa cada una y cuáles vienen apagadas. Está en inglés, como el resto de `docs`.

## Instalar

<p align="center">
  <img src="docs/img/installer-es.png" width="560" alt="El instalador de Kyse, con la carpeta y el icono en el escritorio">
</p>

1. Descarga `Kyse-Setup-x64.exe` de la [página de versiones](../../releases) y ábrelo. Pesa unos 3 MB y no pide permisos de administrador.
2. Pulsa *Instalar* y después *Abrir Kyse*.
3. Elige el idioma, los colores y con qué funciones empezar.

**Windows puede decir que protegió tu PC.** Kyse no tiene firma digital, que es de pago, y SmartScreen avisa con cualquier programa nuevo
sin firmar. Si lo descargaste de esta página, pulsa *Más información* y *Ejecutar de todas formas*.

¿Prefieres no instalar nada? Descarga `Kyse-x64.zip`, descomprímelo donde quieras y abre `kyse.exe`. Junto a cada `.zip` hay un `.sha256`
para comprobar que llegó entero.

Kyse busca versiones nuevas una vez al día y te avisa. En Ajustes › Acerca de puedes elegir que se instalen solas o que no las busque.

Después, `Win+Alt+Espacio` abre el buscador, y el botón de la barra de tareas o el icono de la bandeja abren el panel rápido.
*Pausar*, en el pie del panel, lo apaga todo sin cerrar la app ni tocar tus ajustes.

## Quitarla

Si cambiaste algo de Windows en Ajustes › Rendimiento, deshazlo antes desde ahí. Después quita Kyse como cualquier otra app, en
Configuración de Windows › Aplicaciones. Tus ajustes se conservan si no eliges borrarlos.

Con la versión portátil: apaga *Iniciar con Windows* en Ajustes › General, cierra Kyse y borra su carpeta, `%APPDATA%\Kyse` (ajustes, notas
y lo fijado) y `%LOCALAPPDATA%\Kyse` (registro y datos locales).

## Privada de fábrica

Kyse no tiene cuentas, ni telemetría, ni servidor propio. Solo usa la red en estos casos:

| Cuándo | Con quién habla |
|---|---|
| Pones la dirección de tu calendario | El servidor de ese calendario |
| Enciendes *Buscar la letra en internet* (apagado de fábrica) | lrclib.net recibe el título, el artista, el álbum y la duración |
| Eliges una ciudad para el widget del tiempo (apagado de fábrica) | open-meteo.com recibe lo que escribes para encontrarla y su latitud y longitud |
| Enciendes las monedas del buscador (apagadas de fábrica) | open.er-api.com, para el cambio del día |
| Pasas archivos al móvil o los recibes | Tu móvil, por la red de casa, con una clave al azar |
| Buscas o instalas actualizaciones de otras apps | winget, el gestor de paquetes de Windows |
| Una vez al día, si hay una versión nueva de Kyse (se puede apagar) | api.github.com, sin enviar nada tuyo. La descarga, si la aceptas, viene de github.com |

El historial del portapapeles vive en memoria. Solo se guarda en disco lo que fijas.

Para los atajos, la expansión de texto o las zonas hacen falta ganchos globales de teclado y ratón. Se instalan
solo si alguna función encendida los necesita, y lo que escribes no se guarda ni se envía. La barra de tareas
transparente carga `kyse_taskbar.dll` en el Explorador mientras está encendida.

## Qué necesitas

Windows 11 de 64 bits. Kyse también está adaptada a Windows 10 de 64 bits, pero todavía no se ha probado en un equipo con Windows 10: si lo
usas, [cuenta cómo te va](../../issues). Allí no están el fondo de la barra de tareas ni la concentración, que dependen de Windows 11.

Para PC con procesador ARM (Snapdragon X y similares) hay descargas propias, las que acaban en `arm64`. Se compilan y pasan las pruebas
automáticas, pero nadie las ha usado todavía en un PC con ARM.

### Compilarla

Con [Rust](https://rustup.rs) 1.88 o posterior (toolchain MSVC) y las Visual Studio Build Tools con el paquete de C++:

```powershell
cargo build --release --workspace --locked
```

Copia `target\release\kyse.exe` y `target\release\kyse_taskbar.dll`, juntos, a la carpeta que quieras. La DLL solo hace
falta para cambiar el fondo de la barra de tareas.

## Si algo falla

- El registro está en `%LOCALAPPDATA%\Kyse\kyse.log`, y el de la vez anterior en `kyse.old.log`. Míralo antes de adjuntarlo:
  puede llevar nombres de programas y rutas de tu PC.
- Si `config.toml` no se puede leer, Kyse lo aparta como `config.broken.toml` y empieza con los ajustes de fábrica.
- El brillo solo funciona con monitores externos que admitan DDC/CI. La pantalla de un portátil no responde.
- Los atajos no actúan sobre ventanas abiertas como administrador, porque Windows no lo permite.

## Documentación

Estas páginas están en inglés.

- [Funciones](docs/features.md), cómo se usa cada una
- [Configuración](docs/configuration.md), el archivo `config.toml`
- [Funciones propias](docs/custom-functions.md), cómo crear y compartir las tuyas
- [Cómo está hecha](docs/architecture.md), las partes del código
- [Colaborar](CONTRIBUTING.md), pruebas, estilo y traducciones
- [Licencias de terceros](docs/third-party-licenses.txt), las bibliotecas que usa

## Agradecimientos

A [Vorssaint](https://github.com/vorssaint/vorssaint-utils), la app para Mac que inspiró a Kyse.

## Licencia

[GPL 3.0 o posterior](LICENSE), copyright 2026 Kia. Puedes usarla, estudiarla, cambiarla y compartirla. Si repartes una versión
cambiada, tiene que llevar la misma licencia y su código. Se ofrece sin ninguna garantía.

<p align="center">
  <sub>Hecha por Kia</sub>
</p>
