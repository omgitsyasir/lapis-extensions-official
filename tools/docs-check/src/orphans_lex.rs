//! The light lexer of the orphan-module check: finds `mod NAME;` declarations while skipping
//! comments, string and char literals and lifetimes. Not a Rust parser.

/// One `mod NAME;` declaration: its `#[path]` value and the inline modules around it.
#[derive(Debug, PartialEq)]
pub(crate) struct ModDecl {
    pub(crate) name: String,
    pub(crate) path_attr: Option<String>,
    pub(crate) inline: Vec<String>,
}

#[derive(Debug, PartialEq)]
enum Tok {
    Ident(String, bool),
    Str(String),
    Punct(char),
}

/// Every `mod NAME;` in `source` (inline `mod NAME { .. }` bodies are walked, not reported).
pub(crate) fn mod_decls(source: &str) -> Vec<ModDecl> {
    let toks = tokens(source);
    let at = |i: usize| toks.get(i);
    let (mut out, mut stack, mut depth, mut path_attr) =
        (Vec::new(), Vec::<(String, usize)>::new(), 0, None);
    let mut i = 0;
    while i < toks.len() {
        match &toks[i] {
            Tok::Punct('#') if at(i + 1) == Some(&Tok::Punct('!')) => {
                i = group_end(&toks, i + 2, '[', ']')
            }
            Tok::Punct('#') if at(i + 1) == Some(&Tok::Punct('[')) => {
                let end = group_end(&toks, i + 1, '[', ']');
                for w in toks[i + 1..end].windows(3) {
                    if let [Tok::Ident(p, false), Tok::Punct('='), Tok::Str(v)] = w {
                        if p == "path" {
                            path_attr = Some(v.clone());
                        }
                    }
                }
                i = end;
            }
            Tok::Ident(kw, false) if kw == "pub" && at(i + 1) == Some(&Tok::Punct('(')) => {
                i = group_end(&toks, i + 1, '(', ')');
            }
            Tok::Ident(kw, false) if kw == "mod" => match (at(i + 1), at(i + 2)) {
                (Some(Tok::Ident(name, _)), Some(Tok::Punct(';'))) => {
                    let inline = stack.iter().map(|(n, _)| n.clone()).collect();
                    out.push(ModDecl {
                        name: name.clone(),
                        path_attr: path_attr.take(),
                        inline,
                    });
                    i += 3;
                }
                (Some(Tok::Ident(name, _)), Some(Tok::Punct('{'))) => {
                    depth += 1;
                    stack.push((name.clone(), depth));
                    path_attr = None;
                    i += 3;
                }
                _ => i += 1,
            },
            Tok::Punct(c @ ('{' | '}' | ';')) => {
                if *c == '{' {
                    depth += 1;
                } else if *c == '}' {
                    if stack.last().is_some_and(|(_, d)| *d == depth) {
                        stack.pop();
                    }
                    depth = depth.saturating_sub(1);
                }
                path_attr = None;
                i += 1;
            }
            _ => i += 1,
        }
    }
    out
}

/// Index just past the group opened by `toks[start] == open` (bracket-balanced).
fn group_end(toks: &[Tok], start: usize, open: char, close: char) -> usize {
    let mut level = 0usize;
    for (i, t) in toks.iter().enumerate().skip(start) {
        match t {
            Tok::Punct(c) if *c == open => level += 1,
            Tok::Punct(c) if *c == close => {
                level = level.saturating_sub(1);
                if level == 0 {
                    return i + 1;
                }
            }
            _ if level == 0 => return i,
            _ => {}
        }
    }
    toks.len()
}

fn is_ident_start(c: char) -> bool {
    c == '_' || c.is_alphabetic()
}

fn is_ident_char(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

/// Identifiers, string literal values and punctuation; comments, chars and lifetimes dropped.
fn tokens(source: &str) -> Vec<Tok> {
    let s: Vec<char> = source.chars().collect();
    let at = |i: usize| s.get(i).copied().unwrap_or('\0');
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == '/' && at(i + 1) == '/' {
            while i < s.len() && s[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && at(i + 1) == '*' {
            let mut level = 0;
            while i < s.len() {
                if s[i] == '/' && at(i + 1) == '*' {
                    level += 1;
                    i += 2;
                } else if s[i] == '*' && at(i + 1) == '/' {
                    level -= 1;
                    i += 2;
                    if level == 0 {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
        } else if let Some((value, end)) = raw_string(&s, i) {
            out.push(Tok::Str(value));
            i = end;
        } else if c == '"' || (matches!(c, 'b' | 'c') && at(i + 1) == '"') {
            let mut j = if c == '"' { i + 1 } else { i + 2 };
            let mut value = String::new();
            while j < s.len() && s[j] != '"' {
                if s[j] == '\\' {
                    j += 1;
                }
                value.extend(s.get(j));
                j += 1;
            }
            out.push(Tok::Str(value));
            i = j + 1;
        } else if c == '\'' || (c == 'b' && at(i + 1) == '\'') {
            let q = if c == '\'' { i } else { i + 1 };
            if at(q + 1) == '\\' {
                let mut j = q + 3;
                while j < s.len() && s[j] != '\'' {
                    j += 1;
                }
                i = j + 1;
            } else if at(q + 2) == '\'' {
                i = q + 3;
            } else {
                // A lifetime or label: skip the quote and its name.
                i = q + 1;
                while i < s.len() && is_ident_char(s[i]) {
                    i += 1;
                }
            }
        } else if c == 'r' && at(i + 1) == '#' && is_ident_start(at(i + 2)) {
            let start = i + 2;
            i = start;
            while i < s.len() && is_ident_char(s[i]) {
                i += 1;
            }
            out.push(Tok::Ident(s[start..i].iter().collect(), true));
        } else if is_ident_start(c) || c.is_ascii_digit() {
            let start = i;
            while i < s.len() && is_ident_char(s[i]) {
                i += 1;
            }
            if is_ident_start(c) {
                out.push(Tok::Ident(s[start..i].iter().collect(), false));
            }
        } else {
            out.push(Tok::Punct(c));
            i += 1;
        }
    }
    out
}

/// A raw string (`r"…"`, `r#"…"#`, `br##"…"##`, `cr"…"`) starting at `i`: its value and end.
fn raw_string(s: &[char], i: usize) -> Option<(String, usize)> {
    let mut j = i;
    if matches!(s.get(j), Some('b' | 'c')) {
        j += 1;
    }
    if s.get(j) != Some(&'r') {
        return None;
    }
    j += 1;
    let hashes = s[j..].iter().take_while(|c| **c == '#').count();
    j += hashes;
    if s.get(j) != Some(&'"') {
        return None;
    }
    let body = j + 1;
    let mut k = body;
    while k < s.len() {
        if s[k] == '"'
            && s[k + 1..]
                .iter()
                .take(hashes)
                .filter(|c| **c == '#')
                .count()
                == hashes
        {
            return Some((s[body..k].iter().collect(), k + 1 + hashes));
        }
        k += 1;
    }
    Some((s[body..].iter().collect(), s.len()))
}
