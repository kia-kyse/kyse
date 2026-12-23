# Funciones

Casi todos los atajos se pueden cambiar en Ajustes › Atajos de teclado, y cada función se instala o se quita en
Ajustes › Funciones. El icono de la bandeja tiene un menú (clic derecho) con lo más usado.

## Dynamic Island

### Dynamic Island

Píldora negra que puedes poner arriba a la izquierda, al centro, a la derecha o dentro de la barra de tareas (izquierda). Muestra lo que suena (Spotify, navegador, reproductor de Windows…) con la carátula del álbum, y el volumen cuando lo cambias (teclas multimedia o cualquier app). **Rueda** sobre la isla: volumen; **Ctrl + rueda**: brillo del monitor (DDC/CI); **clic central**: silencio. Al pasar el ratón se expande con controles ⏮ ⏯ ⏭; sin música muestra hora y fecha. También muestra avisos de la app. Se oculta sola en juegos, vídeos a pantalla completa y presentaciones.

### Isla en reposo

Ajustes › Dynamic Island › *En reposo muestra*: hora, fecha, CPU, GPU, memoria, bajada y subida de red, batería, la de los accesorios, el límite de IA más gastado y los tokens de hoy. Se pueden juntar; la píldora mide lo que ocupa el texto y, si no caben todos, los últimos se quedan fuera enteros.

### Isla abierta

Un **clic** en la isla la abre entera con pestañas arriba: **Música** (carátula, barra de progreso en la que se puede pulsar para saltar, controles, volumen, salida de audio —un clic pasa a la siguiente— y la letra en tres líneas), **Calendario** (próximas reuniones), **Sistema** (CPU, memoria, batería, red), **Temporizador** (5/15/25/45 min o pomodoro, y parar), **Estante** (arrastra un archivo fuera o vacíalo), **Portapapeles** (un clic pega), **Agentes de IA** (tokens de hoy de Claude Code y Codex, coste aproximado a precio de API y la sesión que está trabajando, leídos de sus registros locales `~/.claude/projects` y `~/.codex/sessions`) y **Vigilar** (marca una zona de la pantalla; Kyse la lee con el OCR de Windows cada 4 s y avisa cuando cambia lo que pone). Abre en la pestaña de lo que está pasando y se cierra sola al sacar el ratón. Qué pestañas y qué elementos de cada una salen, y en qué orden, se elige en Ajustes › Isla abierta, sobre su propio dibujo.

### Avisos en la isla

Bloq Mayús / Bloq Num; qué app usa el **micrófono** (icono naranja) o la **cámara** (verde) mientras los usa; **auriculares Bluetooth** al conectarlos, con su batería; un aviso único cuando un **accesorio Bluetooth baja del 20 %** (se mira cada 2 min). Cuánto dura cada aviso, el paso de volumen de la rueda y el límite de batería se eligen en Ajustes › Dynamic Island. Las barritas de lo que suena se mueven con el **sonido real** (medidor de Core Audio).

### Temporizador

Cuenta atrás (5 min a 1 h) o **pomodoro** (25 + 5 en bucle) desde el panel o Ajustes › Herramientas. La isla muestra el tiempo que queda y avisa con un sonido al terminar cada fase.

### Estante de archivos

Arrastra archivos hacia la isla (aparece aunque esté oculta) y suéltalos; luego sácalos arrastrándolos a cualquier carpeta o app. Solo guarda las rutas: no copia ni mueve nada. Al pasar el ratón se ve la lista y se puede sacar uno solo; la × lo vacía.

### Calendario en la isla

En Ajustes › Dynamic Island › Calendario, copia la dirección iCal privada de tu calendario (Google: *Configuración › Dirección secreta en formato iCal*; Outlook: *Publicar calendario › ICS*) y pulsa *Pegar enlace del calendario*. Al pasar el ratón por la isla, debajo de la hora sale la próxima reunión con cuánto falta («Daily, en 25 min»), y avisa unos minutos antes y al empezar. Se lee cada 15 min; entiende reuniones que se repiten, excepciones y las movidas a mano. Las de día completo no salen.

### Batería del portátil

Al enchufar o desenchufar el portátil, la isla dice el porcentaje y, con batería, cuánto queda. Avisa también al bajar del 20 % y del 10 %. En un PC de sobremesa no hace nada.

### Letra de lo que suena

Con la isla abierta sobre la música, debajo de los controles va la línea de la letra que se está cantando, sincronizada con la canción. La letra sale de [lrclib.net](https://lrclib.net) (gratis, sin cuenta: se le envía el título, el artista, el álbum y la duración). Si no hay letra sincronizada, la isla queda como siempre.

### Avisos de descargas

La isla avisa cuando termina de llegar un archivo a Descargas (los temporales del navegador se ignoran).

### Isla oculta al alcance

Con *Ocultar cuando no hay nada*, la isla queda invisible pero atenta: al llevar el ratón a su sitio se abre (se puede apagar en Ajustes › Dynamic Island). Ese hueco recibe el ratón aunque no se vea.

### Qué música sale en la isla

Ajustes › Avisos en la isla: Spotify, YouTube Music, YouTube, otras webs y otras apps, cada una con su interruptor. Si la sesión que Windows considera actual no está permitida, la isla muestra la primera permitida que esté sonando. Una pestaña del navegador no dice en qué web está, así que se adivina: con álbum cuenta como YouTube Music y con carátula de vídeo (16:9), como YouTube (las apps instaladas de YouTube y YouTube Music se reconocen siempre).

### Notificaciones de Windows

Ajustes › Dynamic Island (apagado de fábrica). Lo que llega al centro de notificaciones sale también en la isla. Si trae un código de verificación, un clic en la isla lo copia. Con *No molestar* solo salen los códigos. No se guarda ni sale del PC nada de lo que dicen.

### Límites de Claude Code y Codex

En la pestaña *Agentes de IA* de la isla abierta: cuánto llevas de las 5 horas y de la semana, y cuándo se renueva. Avisa al 80 % y al 95 %. Los de Codex salen de sus registros. Para los de Claude Code hay que pulsar *Ver los límites de Claude Code* (Ajustes › Dynamic Island): Kyse se añade como línea de estado en `~/.claude/settings.json`, respetando la que tengas, y *Desconectar* lo deja como estaba. No lee tus credenciales ni se conecta a nada. Claude Code solo los da con una suscripción.

### Batería de accesorios

En la pestaña *Sistema* de la isla y con un aviso cuando queda poca: lo que Windows sabe por Bluetooth, los Logitech con receptor USB (HID++), los mandos de Xbox (cuatro niveles) y los de PlayStation cuando un juego los usa. Otras marcas con receptor propio no la dicen.

### Píldora de avisos

Con la isla apagada, los avisos que tengas activados (volumen, Bloq Mayús, micrófono, descargas, los de Kyse…) salen en una píldora arriba (izquierda, centro o derecha) o abajo al centro, justo encima de la barra de tareas, y se van solos. Se apaga en Ajustes › Dynamic Island.

## Dock, barra de tareas y panel rápido

### Dock

Ajustes › Dock › *Mostrar el Dock*. Una barra con tus apps, abajo o a un lado de la pantalla, que se amplía bajo el ratón como en Mac. La primera vez copia las apps ancladas a la barra de tareas; detrás de una raya salen las abiertas que no están fijadas, con un punto debajo. Clic: abre la app, la trae al frente, la minimiza si ya estaba delante o pasa a su siguiente ventana; clic central: otra ventana. Rebota al abrir una app y cuando una app pide atención. Arrastra un icono para moverlo; sácalo del Dock para quitarlo (con un «puf»). Suelta una app, carpeta o archivo para fijarlo; un documento soltado sobre una app se abre con ella. Clic derecho: abrir, fijar o quitar, mostrar en el Explorador, cerrar ventanas y sus ajustes. Puede esconderse siempre o cuando una ventana lo tapa, y vuelve al llevar el ratón al borde. Tamaño, ampliación y opacidad con sliders y vista previa. En reposo no dibuja ni sondea nada: las ventanas que se abren y cierran las avisa Windows (gancho del shell), los iconos se cargan una vez en otro hilo, y solo anima mientras algo se mueve. Apagado no hay gancho ni hilo.

### Barra de tareas transparente

Ajustes › Barra de tareas. Fondo transparente, de un color o de cristal esmerilado, con o sin la línea de arriba, y si quieres la normal mientras haya una ventana maximizada. Al apagarla, pausar o cerrar Kyse vuelve la de Windows. Solo Windows 11, y con varias pantallas cada una puede llevar otro aspecto. No la uses a la vez que TranslucentTB.

### Botón de ajustes

Un círculo con el logo dentro de la barra de tareas. Al hacer clic despliega el panel rápido, con una fila de pestañas con icono (General, Dynamic Island, Avisos, Atajos, Ratón y teclado, Escritorio, Herramientas, Utilidades) y los interruptores de cada una; en Herramientas están el monitor del sistema y las acciones rápidas. El panel mide siempre lo que la pestaña más alta, para que los iconos no se muevan. Si hay ventanas fijadas, también las suelta. El resto está en *Todos los ajustes*. Si la isla también está en la barra, va primero la isla y después el botón, que la sigue cuando cambia de ancho. En Ajustes › Apariencia se elige su icono (rueda, cuadrícula, rayo, estrella…), su color (incluido el de énfasis de Windows), si lleva el círculo de fondo, o quitarlo: entonces el panel se abre con un clic en el icono de la bandeja.

### Dónde va el botón

Ajustes › Apariencia › *Posición del botón*: automática, al principio, en el centro o junto al reloj; o se arrastra con el ratón a cualquier punto de la barra. La automática lo pone al principio y, si ahí está el botón de Inicio (Windows 10, o Windows 11 con los iconos a la izquierda), junto al reloj; en ese caso la isla de la barra va también a ese lado. Sirve con la barra en cualquier borde. En `[taskbar]`: `launcher_place` (`auto`, `start`, `center`, `tray`, `custom`) y `launcher_at` (de 0 a 1).

### Botón a un lado u otro

Con la isla en la barra, el botón de ajustes puede ir a su izquierda o a su derecha (Ajustes › Apariencia; `launcher_side = "left" (por defecto) | "right"` en `[taskbar]`).

### Personalizar el panel y la isla

Ajustes › Panel rápido y Ajustes › Isla abierta enseñan cada uno tal como sale. Arrastra pestañas, filas, botones o elementos para cambiar el orden; la × los esconde y pasan a la bandeja de abajo, y un clic allí los trae de vuelta a su sitio. Con el teclado: Tab llega a cada cosa, las flechas cambian de pestaña, Espacio esconde o enseña y Ctrl con las flechas mueve. Se guarda y se ve al momento, y un botón lo deja todo como de fábrica. Esconder no apaga: lo que quites de la vista sigue funcionando y está en Ajustes y en el buscador.

### Acciones rápidas

Fila de botones en el panel: cambiar tema claro/oscuro, vaciar la papelera (Windows confirma), mostrar u ocultar los iconos del escritorio, copiar texto y modo limpieza.

### Monitor del sistema

CPU (el mismo contador que el Administrador de tareas), memoria, bajada, subida y batería en lo alto del panel rápido; también en la isla, con la GPU (la parte más ocupada, como en el Administrador de tareas; solo se mide mientras se ve).

## Buscador

### Buscador rápido

`Win+Alt+Espacio`: escribe qué quieres hacer (sin tildes ni mayúsculas) y pulsa Intro. Abre herramientas, lanza acciones rápidas, enciende o apaga cualquier función y abre Ajustes. Flechas o Tab para moverse; Esc o un clic fuera lo cierra.

### Apps, archivos y cuentas

El mismo buscador (`Win+Alt+Espacio`) encuentra las apps del menú Inicio, tus archivos y el resultado de una cuenta (`15 % de 80`; Intro lo copia). Los archivos salen de [Everything](https://www.voidtools.com) si está abierto y, si no, del índice de Windows, así que solo encuentra lo que Windows tiene indexado. Cada cosa se apaga por separado en Ajustes › Herramientas.

### Medidas, horas y monedas

En el mismo buscador: `10 mi en km`, `70 °F en °C`, `1 TB en GiB`; `hora en Tokio` o `15 h en Madrid` (qué hora es aquí cuando allí son las 15); y, si lo enciendes, `100 usd en euros` (`pesos` es la moneda de tu país en Windows). Las medidas y las horas se calculan en el PC. Para las monedas se descarga una vez al día la tabla de [exchangerate-api.com](https://www.exchangerate-api.com): no se envía ni la cantidad ni las monedas que escribes.

### Recordatorios

Escribe en el buscador `en 20 min sacar la pizza` o `a las 18 llamar a Ana` y pulsa Intro. A la hora suena y sale en la isla, donde se queda hasta dos minutos: clic en *+10 min* para posponerlo, en cualquier otro sitio para cerrarlo. `Win+Alt+Mayús+R` muestra los pendientes (Supr borra). Se guardan en el PC: si Kyse estaba cerrado a esa hora, avisa al abrirse.

## Ventanas y escritorio

### Fijar ventana encima

`Win+Alt+P` deja la ventana activa siempre encima; otra vez la suelta. La isla muestra cuántas hay fijadas, y Ajustes › Atajos de teclado las lista con un botón *Soltar* (también *Soltar ventanas fijadas* en la bandeja). Al salir de Kyse se sueltan todas.

### Zonas para ventanas

Arrastra una ventana con Mayús pulsada: la pantalla muestra sus zonas (dos o tres columnas, una central ancha, una grande y dos apiladas, cuartos o filas) y al soltarla ocupa la zona. Sin Mayús, Windows arrastra como siempre. Reparto y separación en Ajustes › Ventanas.

### Ventanas en su sitio

Kyse apunta cada pocos segundos dónde está cada ventana con cada combinación de pantallas. Al desconectar un monitor y volver a conectarlo, o al salir de la suspensión, espera a que Windows acabe de mover las cosas y devuelve cada ventana a donde estaba (tamaño, maximizada o minimizada), sin quitarle el foco a nadie. *Recolocar ahora* en Ajustes › Ventanas, por si está apagado.

### Distribuciones con nombre

`Win+Alt+Mayús+W`: guarda cómo están ahora las ventanas con un nombre («Trabajo», «Clase») y vuelve a ponerlas así cuando quieras. Se reconocen por programa y título, así que sirven también tras reiniciar; Supr borra una. Se guardan en `distribuciones.txt`.

### Alt + arrastrar

Con Alt pulsado, el botón izquierdo mueve la ventana que hay bajo el ratón desde cualquier punto y el derecho la cambia de tamaño desde la esquina más cercana. Una ventana maximizada se restaura bajo el ratón. Apagado por defecto.

### Ventanas de la misma app

`Alt+º` (la tecla debajo de Esc, en cualquier distribución de teclado) pasa a la siguiente ventana de la app que tienes delante; con Mayús, a la anterior.

### Cerrar la app activa

`Alt+Q`, como ⌘Q en Mac: pide cerrar todas las ventanas de la app en primer plano (puede preguntar si guardar). En el Explorador y en apps de la Tienda cierra solo la ventana activa. Por defecto hay que **mantenerlo** un momento (0,7 s): soltarlo antes no cierra nada.

### Esquinas activas

Dejar el ratón en una esquina abre la vista de tareas, muestra el escritorio, abre Inicio o las notificaciones, bloquea o apaga la pantalla (cada esquina se elige en el panel). No actúan con juegos o vídeos a pantalla completa. Desactivadas por defecto.

### Escritorios virtuales

Ajustes › Ventanas (apagado de fábrica). `Win+Ctrl+Alt+número` (o `Alt+número`) va a ese escritorio; con Mayús además, se lleva la ventana activa. `Win+Ctrl+Mayús+←/→` la lleva al de al lado. Usa interfaces internas de Windows que pueden cambiar con una actualización: si pasa, ir a un escritorio sigue funcionando con las teclas de Windows y mover ventanas avisa de que no puede.

### Recortar y fijar ventana

`Win+Alt+X` sobre la ventana activa: marcas una parte y queda en una ventana flotante, siempre encima, que se actualiza en vivo (miniatura de DWM, sin capturas). Doble clic trae la original; se cierra con su ✕ o al cerrar la original.

### Modo oscuro automático

Claro de día y oscuro de noche: con el amanecer y el atardecer (coordenadas de la config o, si no hay, el centro del país configurado en Windows) o a horas fijas. Si lo cambias a mano, se respeta hasta el siguiente cambio. Desactivado por defecto.

### Monitores externos

`Win+Alt+Re Pág` y `Av Pág` suben y bajan el brillo de todos; `Win+Alt+F3` abre una lista con el brillo, el contraste y la entrada (HDMI, DisplayPort…) de cada uno. También desde las automatizaciones. Hace falta que el monitor admita DDC/CI (a veces hay que encenderlo en su menú).

### Mantener despierto

Evita que el PC se suspenda (y opcionalmente que se apague la pantalla). Con **duración** (30 min, 1 h, 2 h, 4 h) muestra la cuenta atrás en la isla. También se activa solo mientras esté abierto algún programa de `while_running`.

### Modo limpieza

Pantalla negra con teclado y ratón bloqueados 30 s, 1 min o 2 min para limpiarlos. Para salir antes, mantén pulsados **los dos Ctrl** 1,5 s. (Ctrl+Alt+Supr siempre funciona.)

### Modo concentración

Con el pomodoro en marcha, la fase de trabajo enciende la sesión de concentración de Windows (*No molestar*, sin avisos ni parpadeos en la barra) y el descanso la apaga. Si ya tenías una sesión tuya, Kyse no la toca. Se apaga en Ajustes › Herramientas › Temporizador.

### Tiempo por app

Apagado de fábrica. `Win+Alt+Mayús+U` enseña cuánto rato estuvo delante cada programa hoy y en los últimos 7 días, sin contar los ratos de más de 10 minutos sin tocar nada. Solo se apunta el nombre del programa y los segundos de cada día, en el PC, y se borra a los 30 días o cuando quieras.

## Pantalla

### Captura rápida

`Win+Alt+S`: la pantalla se congela, arrastras una zona y se guarda como PNG en *Imágenes › Capturas de Kyse*; además queda en el estante de la isla para arrastrarla a un chat, un correo o una carpeta.

### Fijar una captura

`Win+Alt+Mayús+S`: marcas una zona y se queda flotando encima de todo, donde estaba. Se arrastra, la rueda la agranda, Ctrl + rueda la hace transparente y un doble clic la cierra; con el botón derecho se copia o se guarda.

### Copiar texto de la pantalla

`Win+Alt+Mayús+T` (o el panel, o la bandeja): la pantalla se congela, marcas una zona y su texto va al portapapeles con el OCR de Windows (`Windows.Media.Ocr`, en tu idioma). Esc cancela.

### Selector de color

`Win+Alt+C`: la pantalla se congela con una lupa que sigue al puntero; un clic copia el color en `#RRGGBB`, `rgb(…)` o `hsl(…)` (se elige en Ajustes › Herramientas).

### Regla de pantalla

`Win+Alt+E`: señala un hueco y mide de borde a borde, en horizontal y en vertical (donde cambia el color); o arrastra para medir una zona. El clic copia `ancho × alto`.

## Texto y portapapeles

### Historial del portapapeles

`Win+Alt+Z`: lo último que copiaste (texto, 50 entradas por defecto, y las 10 últimas imágenes con su miniatura) con buscador; Intro lo pega en la ventana donde estabas, `Ctrl+P` lo fija arriba y `Supr` lo borra. Se guarda en memoria; solo lo fijado se escribe en disco (`portapapeles-fijado.txt`). Lo que un gestor de contraseñas marca como privado no entra.

### Pegar como texto plano

`Win+Alt+V`: deja solo el texto en el portapapeles (sin formato) y pega.

### Pegar transformado

`Win+Alt+U` en MAYÚSCULAS, `Win+Alt+L` en minúsculas, `Win+Alt+J` en una sola línea. Tu portapapeles no cambia.

### Acciones con el texto

Selecciona texto en cualquier app y pulsa `Win+Alt+A`: abrir el enlace, mostrar la ruta en el Explorador, escribir el correo, el resultado de una cuenta (`12*3+4`, `(1,5+2)/2`, `200*15%`), buscar en la web, traducir al idioma de Windows, preguntar a Claude, MAYÚSCULAS, minúsculas, Tipo Título, en una sola línea, copiar sin formato y contar palabras. Kyse copia la selección y luego deja el portapapeles como estaba (todos sus formatos, imágenes incluidas); en las consolas copia con Ctrl+Insert para no interrumpir nada.

### Limpiar enlaces

Al copiar un enlace con rastreo (`utm_…`, `fbclid`, `si` de YouTube/Spotify…) se cambia en el portapapeles por el limpio.

### Acentos rápidos

Mantén una letra (a, e, n, c, ?, $…) y pulsa Espacio o ← →: arriba sale la barra con sus variantes (á, ñ, ç, ¿, €…); al soltar la letra se escribe la elegida. Apagado por defecto; no actúa en juegos a pantalla completa.

### Nota rápida

`Win+Alt+N`: una ventanita siempre encima con un cuadro de texto que se guarda solo en `notas.txt`. Esc o el mismo atajo la ocultan; Ctrl+A selecciona todo. Sigue el modo claro u oscuro.

## Archivos

### Vista previa con Espacio

En el Explorador o el escritorio, Espacio sobre un archivo lo muestra en grande sin abrirlo: imágenes, PDF, vídeos (lo que Windows sepa enseñar en miniatura) y archivos de texto. Esc o Espacio cierran, Intro lo abre, ← → pasan por lo seleccionado. Se puede cambiar a Ctrl+Espacio; con Espacio solo, escribir para saltar a un archivo sigue funcionando.

### Quién usa este archivo

Selecciona un archivo o una carpeta en el Explorador y pulsa `Win+Alt+I`: salen los programas que lo tienen abierto (lo que no te deja borrarlo o moverlo); Intro cierra el elegido a la fuerza.

### Cambiar el nombre a muchos

Selecciona archivos en el Explorador y pulsa `Win+Alt+F2`. Escribe un patrón y se ve el resultado antes de aplicarlo: `Viaje #` numera (`##` con ceros), `*` es el nombre de ahora, `viejo>nuevo` cambia un trozo. La extensión no cambia y avisa si dos archivos se llamarían igual o ya existe uno.

### Pasar al móvil

Selecciona archivos en el Explorador y pulsa `Win+Alt+Q`, o usa *Al móvil* en el estante de la isla: sale un código QR que el móvil abre en el navegador para descargarlos, por la red de casa y sin apps ni cuentas. La dirección lleva una clave al azar y se cierra sola a los 20 minutos sin uso o con *Dejar de compartir*. La primera vez, el cortafuegos de Windows puede preguntar si deja entrar conexiones de la red.

### Recibir del móvil

`Win+Alt+Mayús+Q` o Ajustes › Portapapeles y archivos: sale un código QR, el móvil lo abre en el navegador, elige fotos o archivos y llegan a Descargas por la red de casa, sin apps ni cuentas. Misma clave al azar y mismo cierre automático que *Pasar al móvil*.

### Convertir imágenes

Selecciona imágenes en el Explorador y pulsa `Win+Alt+Mayús+I`: a JPG, a PNG o reducidas a 2560, 1920 o 1080 píxeles de lado mayor. Sale una copia al lado; la original no se toca. Usa los códecs de Windows, así que HEIC y AVIF necesitan su extensión de la Microsoft Store. Los GIF se saltan (perderían la animación).

### Ordenar Descargas

`Win+Alt+Mayús+D` enseña qué se movería: cada archivo suelto a la carpeta de su tipo (Imágenes, Documentos, Vídeos, Música, Comprimidos, Instaladores), todo o solo un tipo. Lo de la última hora, las descargas a medias y lo que no reconoce se quedan. No borra ni pisa nada, y la última vez se puede deshacer, también otro día.

### Expulsar USB

`Win+Alt+Mayús+E` expulsa el disco USB (si hay varios, se elige). Si Windows no deja, dice qué programa lo está usando y permite cerrarlo.

## Sonido, ratón y teclado

### Sonido

`Win+Alt+Mayús+M` silencia o reactiva el micrófono (también el de llamadas, si es otro). `Win+Alt+O` pasa a la siguiente salida de audio (altavoces → auriculares → …) con la interfaz interna `IPolicyConfig`, la misma que usa el panel de Sonido.

### Seguir al dispositivo nuevo

Al conectar unos auriculares o altavoces, el sonido pasa a ellos y la isla lo dice.

### Auriculares Bluetooth

`Win+Alt+Mayús+O` conecta o desconecta los que ya emparejaste, sin abrir Configuración. Con varios, sale una lista.

### Ratón y teclado

**Expansión de texto**: escribes un atajo (`;date`, `;time` o, en español, `;fecha`, `;hora`; los tuyos en `[input].snippets`) y se cambia por su texto. **Sin aceleración** del ratón y **el foco sigue al ratón** (solo para esta sesión: al apagarlos o salir vuelve lo de antes). **Filtros** de clics fantasma y de teclas que se repiten sin querer.

### Botones laterales del ratón

Ajustes › Ratón y teclado. Atrás y adelante pueden copiar, pegar, pausar la música, silenciar el micrófono, capturar, abrir el buscador, cerrar la pestaña… En juegos a pantalla completa hacen lo de siempre.

### Tecla Copilot

Ajustes › Ratón y teclado. La de los teclados nuevos puede abrir el buscador, una app (se elige en una lista) o un enlace, volver a ser Ctrl derecho o la tecla de menú, pausar la música, capturar, silenciar el micrófono… o no hacer nada. Por dentro esa tecla pulsa Mayús + Win + F23, y algunos teclados la sueltan al momento: en esos, Ctrl derecho no se puede mantener.

### Encontrar el ratón

Pulsa Ctrl dos veces seguidas: la pantalla se oscurece salvo un círculo que se cierra sobre el puntero.

### Resaltar clics

`Win+Alt+H` lo enciende o lo apaga: un círculo amarillo (botón izquierdo) o azul (derecho) marca cada clic, útil para grabar o presentar.

### Chuleta de atajos

Mantén Ctrl un segundo sin pulsar nada más: sale una tarjeta con los atajos de la app que tienes delante (navegadores, Explorador, VS Code, Word, Excel, terminal, Bloc de notas, chats, Spotify) o, si no la conoce, los de su menú, además de los de Windows. Al soltar Ctrl se va.

## Mantenimiento

### Limpieza

Ajustes › Limpieza. Mide primero lo que ocupa cada cosa (temporales de más de un día, Papelera, cachés de Chrome, Edge, Brave y Firefox, sombreadores de DirectX y la tarjeta gráfica, miniaturas, informes de errores) y no borra nada hasta pulsar *Limpiar*. Las cachés de navegador son solo caché (rutas de BleachBit): nunca historial, cookies ni contraseñas, y un navegador abierto se salta. Lo marcado con escudo es de Windows (temporales del sistema, descargas de Windows Update, Optimización de distribución, volcados, componentes antiguos con DISM) y Windows pide permiso una vez para todo.

### Espacio en disco

Ajustes › Espacio en disco. Como TreeSize o WizTree: elige una unidad o una carpeta y Kyse la recorre en varios hilos; sale un mapa de bloques (cada uno mide lo que ocupa) y la lista de lo que más ocupa. Clic en un bloque o una carpeta para entrar, *Subir* para volver. Cada fila se puede mostrar en el Explorador o mandar a la Papelera (con la confirmación de Windows; nada de Windows ni de Archivos de programa). No sigue enlaces ni uniones, así que nada cuenta dos veces. Guarda todas las carpetas pero solo los archivos más grandes de cada una, para no gastar memoria.

### Duplicados

Ajustes › Duplicados. *Mis carpetas* busca en Documentos, Descargas, Imágenes, Vídeos, Música y Escritorio; *Otra carpeta…* en la que elijas. Compara el contenido, no el nombre: primero el tamaño, luego los primeros 64 KB y al final el archivo entero, así que solo lee del todo lo que puede ser igual. Archivos de 256 KB o más; se salta lo oculto, lo de sistema, `node_modules`, `AppData` y lo de OneDrive que solo está en la nube (leerlo lo descargaría). Salen los grupos que más sobran primero; cada copia se puede mostrar en el Explorador o mandar a la Papelera.

### Rendimiento

Ajustes › Rendimiento. Las apps que se abren al iniciar sesión, con la misma marca que el Administrador de tareas (no se borra nada). Y ajustes de Windows sacados de WinUtil y similares: «Finalizar tarea» en la barra, sin apps en segundo plano, efectos visuales al mínimo (las animaciones de Kyse siguen), plan de alto rendimiento, sin anuncios ni sugerencias, menos telemetría, sin compartir actualizaciones y quitar la hibernación. Antes de cambiar nada, Kyse apunta el valor de antes en `originales.txt`; apagar el ajuste lo deja exactamente como estaba. Antes del primer ajuste con escudo hace un punto de restauración. Kyse nunca corre como administrador: abre una copia de sí mismo con permiso solo para eso (`kyse.exe --admin <tareas>`) y se cierra. No incluye trucos sin efecto o arriesgados: limpiar la RAM, apagar SysMain, tocar el archivo de paginación o HPET.

### Actualizaciones

Ajustes › Actualizaciones. Las apps instaladas con versión nueva según winget (origen `winget`; la Tienda no, que pide aceptar sus condiciones aparte). *Actualizar* una o *Actualizar todas*: van una detrás de otra, sin ventanas ni asistentes, contando por dónde va; las que instalan para todo el PC hacen que Windows pida permiso. La tabla de winget se lee por columnas según la cabecera, en cualquier idioma.

### Salud del PC

Ajustes › Salud del PC. El estado de cada disco según Windows (bien, con avisos o mal), y en portátiles cuánta capacidad le queda a la batería frente a la de fábrica y sus ciclos de carga. *Más detalles* pide permiso una vez para leer el desgaste, la temperatura, las horas encendido y los errores de lectura de los discos, y la temperatura de la placa si el PC la da.

### Desinstalar

Ajustes › Desinstalar. Las apps instaladas (las de la máquina, en 64 y 32 bits, y las del usuario) con su tamaño. *Desinstalar* abre el desinstalador de la app; cuando su entrada desaparece, Kyse busca lo que dejó: carpetas con su nombre en AppData, ProgramData y Archivos de programa (y la de instalación) y claves suyas en `HKCU\Software`. Nunca propone lo que también es de otra app instalada (la carpeta «Python» con otras versiones dentro), ni carpetas de Windows o del usuario. *A la Papelera* manda las carpetas a la Papelera con la confirmación de Windows y borra las claves tras guardarlas en `copias del registro\*.reg`. Si una app ya no está en el disco y solo queda su entrada, se señala y el botón es *Quitar de la lista*: guarda la entrada en la misma carpeta y la borra (las de todo el PC piden permiso de administrador).

### Procesos

`Win+Alt+Supr`: los programas en marcha de más a menos memoria, con buscador; Intro cierra el elegido a la fuerza (lo no guardado se pierde). Los procesos de Windows imprescindibles no salen.

## Automatizar

### Automatizaciones

Ajustes › Automatizaciones. Reglas «cuando pase esto, haz aquello» que se encienden y apagan una a una. Cuándo: auriculares, una salida de audio, batería por debajo de un %, enchufado o sin enchufe, una app a pantalla completa, una app abierta, una franja de horas, un número de pantallas, la wifi a la que te conectas, un USB que enchufas, un rato sin tocar el PC o la vuelta después de ese rato. Qué: mientras dure, concentración, esconder el Dock, efectos mínimos o silencio (todo se deshace al acabar, al pausar Kyse y al salir); al empezar, abrir algo, un aviso, poner un perfil o fijar el volumen. También puede ejecutar una de tus funciones. *Regla nueva* pregunta cuándo y qué hacer; el + de cada regla le suma otra acción. Quedan en la sección `[automations]` de la configuración, por si prefieres escribirlas; vienen tres de ejemplo apagadas.

### Perfiles

Ajustes › Perfiles, el panel rápido, el buscador o una automatización. Varios cambios a la vez para un momento: *Trabajo*, *Juego* y *Clase* de fábrica, y los que crees. Solo hay uno puesto; al quitarlo todo vuelve a como estaba. No tienen que ver con las listas de funciones, que solo dicen qué está instalado.

### Funciones propias

Ajustes › Funciones propias. Crea las tuyas o importa las de otras personas: cada una es un archivo `.kyse` que se manda tal cual. Abre un enlace o un programa, escribe una plantilla o ejecuta un guion (PowerShell, Python o Node) con el texto seleccionado, el portapapeles, lo que escribas o los archivos seleccionados, y pega, copia o enseña el resultado. Salen en el buscador, en las acciones con el texto y en las automatizaciones, y pueden llevar atajo. Ver [Funciones propias](#funciones-propias).

## La app

### Funciones instalables

Ajustes › Funciones lista todo por categorías con *Instalar* o *Quitar*, también cada herramienta de mantenimiento por separado. Lo que quitas se apaga y desaparece de Ajustes, del panel rápido (las pestañas vacías se ocultan) y de la bandeja, y no vuelve a encenderse aunque edites la config, hasta que lo instales otra vez. Se guarda en `removed`. Arriba hay tres **listas preparadas** para no ir una a una: *Esenciales*, *Productividad* y *Completo*. Una instalación nueva, o restablecer todo, empieza con *Esenciales* (sin mantenimiento).

### Bienvenida

La primera vez que se abre: idioma y colores, con qué lista de funciones empezar (o una a una, desplegando la lista), el aspecto y los atajos que funcionan con lo elegido, de cinco en cinco y de más a menos usados, que se pueden cambiar ahí mismo. La isla es opcional: sin ella, los avisos salen en la píldora, si quieres. Con las animaciones de Windows apagadas, las páginas cambian sin moverse. Se vuelve a ver desde Ajustes › Acerca de.

### Ventana de Ajustes

Todas las opciones agrupadas (Esenciales, Isla, Escritorio, Utilidades, Automatización y Mantenimiento), con buscador (sin tildes ni mayúsculas) e historial. *Esenciales* es lo propio de Kyse y no se quita; las demás páginas desaparecen al quitar sus funciones. Se abre desde *Todos los ajustes* en el panel, *Ajustes…* en la bandeja o con doble clic en el icono.

### Apariencia

Ajustes › Apariencia: modo claro u oscuro (o el de Windows) o un **tema de colores** (Kyse oscuro y claro, con los del logo; Negro para pantallas OLED; Catppuccin Mocha y Latte, Dracula, Tokyo Night, Nord, One Dark, Gruvbox Dark y Light, Rosé Pine, Solarized Dark y Light) y color de énfasis para el panel y Ajustes, apagar las animaciones, y el icono, color y fondo del botón de la barra. La ventana de Ajustes dibuja su propia barra de título (se arrastra desde arriba, doble clic maximiza y Win+flechas la encajan), sin las flechas de atrás y adelante: Alt+← y los botones laterales del ratón siguen funcionando.

### Atajos a tu gusto

En Ajustes › Atajos de teclado, cada atajo tiene su combinación: haz clic y pulsa la nueva (Esc cancela, Retroceso vuelve a la de fábrica). Mientras eliges, Kyse suelta sus atajos para que la combinación llegue a la ventana. Rechaza las que no van a funcionar bien: sin Ctrl, Alt ni Win, Win + una sola tecla, las de las apps (Ctrl+C, Ctrl+S…), las que reserva Windows (Alt+Tab, Win+Alt+R…), las que ya usa otro atajo de Kyse y las que tiene otra app. Si al arrancar otra app ya tiene alguno, la isla avisa una vez y su fila sale en rojo hasta que lo cambies.

### Idiomas

Inglés (el de fábrica en una instalación nueva), español, portugués de Brasil, francés, alemán, italiano, ruso, chino simplificado y japonés. Se cambia en Ajustes › General, sin reiniciar.

### Pausar Kyse

Botón *Pausar* en el pie del panel rápido (también en Ajustes › General, en la bandeja y en el buscador): apaga atajos, isla, ganchos y funciones sin cerrar la app ni tocar tus ajustes. El botón de la barra muestra el icono de pausa; *Reanudar* lo deja todo como estaba.

### Copia de seguridad

Ajustes › Avanzado: exportar la configuración a un `.toml`, importarla o volver a la de fábrica.

### Iniciar con Windows

Clave `Run` del usuario, sin permisos de administrador.

### Acerca de

Ajustes › Acerca de: la versión, volver a ver la bienvenida y el enlace a [Vorssaint](https://github.com/vorssaint/vorssaint-utils), la app para Mac (solo para Mac, de otro autor) en la que se inspira Kyse.

### Versiones nuevas de Kyse

Ajustes › Acerca de. Una vez al día Kyse pregunta a GitHub (`api.github.com`) si hay una versión nueva; no envía nada tuyo. Se elige entre avisar (de fábrica), instalarla sola o no buscarla (`updates = "notify" | "auto" | "off"`). Al instalar, descarga el .zip, comprueba que llegó entero y cambia sus archivos; si algo falla, sigue la versión de antes.
