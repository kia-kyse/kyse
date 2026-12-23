# Custom functions

They are `.kyse` files (TOML) in `%APPDATA%\Kyse\funciones`. *Create a function* opens one with the instructions
inside; when you save it, Kyse reads it again. If something is wrong, Settings tells you the line.

```toml
name = "Sort lines"
description = "Alphabetically and without repeats"
icon = "E8CB"            # optional, from Segoe Fluent Icons
hotkey = "Ctrl+Alt+O"    # optional
input = "selection"      # none | selection | clipboard | ask | files
language = "powershell"  # powershell | python | node
script = '''
$text -split "\r?\n" | Sort-Object -Unique
'''
output = "paste"         # paste | copy | notify | none
```

Instead of `script` it can have `open = "https://…{text}"`, `text = "Template with {text}, {date} and {time}"`
or `function = "another"`. The keys work in English and in Spanish.

It can ask for several things and do several things in a row; what comes out of one step is the `{text}` of the next:

```toml
name = "Reminder email"
ask = ["client", "day"]

[[steps]]
text = "Hello, {client}. This is a reminder of our meeting on {day}."

[[steps]]
open = "mailto:?body={text}"
```

- A script can do the same things on the PC as you can. When you import one, Kyse shows its code and the default
  answer is *No*. Anything that turns up in the folder some other way starts turned off.
- The text reaches the script in the `text` variable, read from a file: it is never put inside the
  code. In links it is encoded, and it isn't accepted as an argument for a program.
- Scripts run without a window and are stopped after a minute.
