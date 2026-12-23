//! `tf!("{n} min left", …)`: like `format!`, but the template is looked up in
//! the chosen language at run time. Placeholders are filled in by name (or in
//! order, the `{}` ones), so each language can move them.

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
            // With a name: the one given, or the variable with that name.
            Err(_) => named.iter().find(|(n, _)| *n == name).map_or_else(|| name.clone(), |(_, v)| v.clone()),
        };
        args.push_str(&format!("({name:?}, ::std::format!(\"{{{spec}}}\", {value})),"));
        done.push(name);
    }
    format!("::kyse_core::i18n::fill(::kyse_core::i18n::tr({source}), &[{args}])").parse().unwrap()
}

/// What is between commas (at the top level).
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

/// A literal that went through another macro arrives wrapped in an invisible
/// group.
fn unwrap(tokens: TokenStream) -> TokenStream {
    let list: Vec<TokenTree> = tokens.clone().into_iter().collect();
    match list.as_slice() {
        [TokenTree::Group(g)] if g.delimiter() == Delimiter::None => Group::stream(g),
        _ => tokens,
    }
}

/// The `{…}` placeholders of the text as it is in the code.
fn holes(source: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = source.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            // `\u{2192}` isn't a placeholder.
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
