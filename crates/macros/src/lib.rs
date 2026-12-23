//! `tf!("Quedan {n} min", …)`: como `format!`, pero la plantilla se busca en
//! el idioma elegido al ejecutarse. Los huecos se rellenan por nombre (o por
//! orden, los `{}`), así que cada idioma puede moverlos.

use proc_macro::{Delimiter, Group, TokenStream, TokenTree};

#[proc_macro]
pub fn tf(input: TokenStream) -> TokenStream {
    let mut parts = split(input);
    if parts.is_empty() {
        return error("tf! necesita un texto");
    }
    let first = parts.remove(0);
    let Some(TokenTree::Literal(text)) = unwrap(first).into_iter().next() else {
        return error("tf! necesita un texto literal");
    };
    let source = text.to_string();
    if !source.starts_with('"') {
        return error("tf! necesita un texto literal");
    }
    let mut named: Vec<(String, String)> = Vec::new();
    let mut ordered: Vec<String> = Vec::new();
    for part in parts {
        let tokens: Vec<TokenTree> = part.into_iter().collect();
        match tokens.as_slice() {
            [] => {}
            [TokenTree::Ident(name), TokenTree::Punct(eq), rest @ ..] if eq.as_char() == '=' && !rest.is_empty() => {
                named.push((name.to_string(), rest.iter().cloned().collect::<TokenStream>().to_string()));
            }
            all => ordered.push(all.iter().cloned().collect::<TokenStream>().to_string()),
        }
    }
    let mut args = String::new();
    let mut next = 0;
    let mut done: Vec<String> = Vec::new();
    for hole in holes(&source) {
        let (name, spec) = hole.split_once(':').map_or((hole.as_str(), String::new()), |(n, s)| (n, format!(":{s}")));
        let name = if name.is_empty() {
            next += 1;
            (next - 1).to_string()
        } else {
            name.to_string()
        };
        if done.contains(&name) {
            continue;
        }
        let value = match name.parse::<usize>() {
            Ok(i) => match ordered.get(i) {
                Some(v) => v.clone(),
                None => return error("faltan valores para los huecos de tf!"),
            },
            // Con nombre: el que se dio, o la variable que se llama así.
            Err(_) => named.iter().find(|(n, _)| *n == name).map_or_else(|| name.clone(), |(_, v)| v.clone()),
        };
        args.push_str(&format!("({name:?}, ::std::format!(\"{{{spec}}}\", {value})),"));
        done.push(name);
    }
    format!("::kyse_core::i18n::fill(::kyse_core::i18n::tr({source}), &[{args}])").parse().unwrap()
}

/// Lo que hay entre comas (de primer nivel).
fn split(input: TokenStream) -> Vec<TokenStream> {
    let mut out = vec![TokenStream::new()];
    for token in input {
        match &token {
            TokenTree::Punct(p) if p.as_char() == ',' => out.push(TokenStream::new()),
            _ => out.last_mut().unwrap().extend([token]),
        }
    }
    out
}

/// Un literal que pasó por otra macro llega envuelto en un grupo invisible.
fn unwrap(tokens: TokenStream) -> TokenStream {
    let list: Vec<TokenTree> = tokens.clone().into_iter().collect();
    match list.as_slice() {
        [TokenTree::Group(g)] if g.delimiter() == Delimiter::None => Group::stream(g),
        _ => tokens,
    }
}

/// Los huecos `{…}` del texto tal como está en el código.
fn holes(source: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = source.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            // `\u{2192}` no es un hueco.
            '\\' => {
                if chars.next() == Some('u') {
                    while chars.next().is_some_and(|c| c != '}') {}
                }
            }
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
            }
            '{' => out.push(chars.by_ref().take_while(|&c| c != '}').collect()),
            _ => {}
        }
    }
    out
}

fn error(text: &str) -> TokenStream {
    format!("::std::compile_error!({text:?})").parse().unwrap()
}
