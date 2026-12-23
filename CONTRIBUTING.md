# Contributing

Issues and pull requests are welcome in English and in Spanish.

## Before you open an issue

Say which versions of Windows and Kyse you use, what you did, what you expected and what happened. If you attach
`%LOCALAPPDATA%\Kyse\kyse.log`, read it first: it can contain program names and paths from your PC.

## Testing a change

```powershell
cargo clippy --workspace --all-targets --locked
cargo test --workspace --locked
```

Both have to finish with no warnings and no failures. Quit your own Kyse before you open the one you are testing: only
one can run at a time.

## Style

- Comments, names and commit messages are in English.
- Don't run `cargo fmt`: the code doesn't follow its format and the change would touch every file.
- Colors and sizes come from `crates/ui/src/theme.rs`.
- `core` doesn't depend on Win32, so anything that can be worked out without Windows goes there, with its test.

## Texts and translations

The English text in the code is the key: `t!("Save")`. Each new text needs a line in the eight files in `crates/core/lang/`
(the English text, a tab and the translation), Spanish included. The test `every_text_has_every_language` tells you which ones
are missing. If you don't speak some of the languages, say so in the pull request.

When the same English word needs two translations, add a note after a `|`, as in `t!("Left|side of the screen")`. The note is
never shown: `en.tsv` holds only those texts, without it.

If a text is longer than the one it replaces, check that it fits in every language:

```powershell
cargo test -p kyse-ui -- --ignored every_language
```

## License

What you contribute is published under Kyse's license, GPL-3.0-or-later.
