# Funciones propias

Son archivos `.kyse` (TOML) en `%APPDATA%\Kyse\funciones`. *Crear una función* abre uno con las
instrucciones dentro; al guardarlo, Kyse lo vuelve a leer. Si algo está mal, Ajustes dice la línea.

```toml
nombre = "Ordenar líneas"
descripcion = "Alfabéticamente y sin repetidas"
icono = "E8CB"           # opcional, de Segoe Fluent Icons
atajo = "Ctrl+Alt+O"     # opcional
entrada = "seleccion"    # nada | seleccion | portapapeles | pregunta | archivos
lenguaje = "powershell"  # powershell | python | node
guion = '''
$texto -split "\r?\n" | Sort-Object -Unique
'''
salida = "pegar"         # pegar | copiar | avisar | nada
```

En lugar de `guion` puede llevar `abrir = "https://…{texto}"`, `texto = "Plantilla con {texto}, {fecha} y {hora}"`
o `funcion = "otra"`. Las claves valen en español y en inglés.

Puede preguntar varios datos y hacer varias cosas seguidas; lo que sale de un paso es el `{texto}` del siguiente:

```toml
nombre = "Correo de recordatorio"
ask = ["cliente", "dia"]

[[pasos]]
texto = "Hola, {cliente}: te recuerdo la reunión del {dia}."

[[pasos]]
abrir = "mailto:?body={texto}"
```

- Un guion puede hacer en el PC lo mismo que tú. Al importarlo se enseña su código y la respuesta
  de partida es «No». Lo que aparezca en la carpeta por otra vía empieza apagado.
- El texto llega al guion en la variable `texto`, leído de un archivo: nunca se mete dentro del
  código. En los enlaces va codificado, y no se admite como argumento de un programa.
- Los guiones corren sin ventana y se paran al minuto.
