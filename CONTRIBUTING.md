# Colaborar

Issues and pull requests in English are welcome too.

## Antes de abrir un informe

Di qué versión de Windows y de Kyse usas, qué hiciste, qué esperabas y qué pasó. Si adjuntas
`%LOCALAPPDATA%\Kyse\kyse.log`, revísalo antes: puede llevar nombres de programas y rutas de tu PC.

## Probar un cambio

```powershell
cargo clippy --workspace --all-targets --locked
cargo test --workspace --locked
```

Las dos cosas tienen que terminar sin avisos ni fallos. Cierra tu Kyse antes de abrir el que estás probando: solo
puede haber uno en marcha.

## Estilo

- Los comentarios van en español y los identificadores en inglés.
- No pases `cargo fmt`: el código no sigue su formato y el cambio tocaría todos los archivos.
- Los colores y las medidas salen de `crates/ui/src/theme.rs`.
- `core` no depende de Win32, así que lo que se pueda calcular sin Windows va ahí, con su prueba.

## Textos

El texto en español es la clave: `t!("Guardar")`. Cada texto nuevo necesita su línea en los ocho archivos de
`crates/core/lang/` (el texto en español, un tabulador y la traducción). La prueba `every_text_has_every_language`
dice cuáles faltan.

Si un texto es más largo que el que había, comprueba que cabe en todos los idiomas:

```powershell
cargo test -p kyse-ui -- --ignored every_language
```

## Licencia

Lo que aportes se publica con la licencia de Kyse, GPL-3.0-or-later.
