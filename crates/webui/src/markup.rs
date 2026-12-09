//! Lenient parser for the HTML and JSX subset the exporter writes (and simple
//! hand edits on it). Not a full HTML5/TSX parser.

#[derive(Clone, Debug, PartialEq)]
pub enum Attr {
    Str(String),
    /// JSX `{...}` contents, without the outer braces.
    Expr(String),
    Flag,
}

#[derive(Clone, Debug, Default)]
pub struct El {
    pub tag: String,
    pub attrs: Vec<(String, Attr)>,
    pub children: Vec<El>,
    /// Direct text (JSX expressions reduced to their string literal).
    pub text: String,
}

impl El {
    pub fn attr(&self, name: &str) -> Option<&Attr> {
        self.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v)
    }
    pub fn attr_str(&self, name: &str) -> Option<&str> {
        match self.attr(name)? {
            Attr::Str(s) => Some(s),
            _ => None,
        }
    }
}

const VOID: &[&str] = &["img", "br", "meta", "link", "input", "hr", "source"];

pub fn decode_entities(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.find(';').filter(|e| *e < 12) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let ent = &rest[1..end];
        let ch = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some('\u{a0}'),
            e if e.starts_with("#x") => u32::from_str_radix(&e[2..], 16).ok().and_then(char::from_u32),
            e if e.starts_with('#') => e[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Whitespace runs that contain a line break are source formatting.
fn trim_formatting(s: &str) -> &str {
    let mut s = s;
    let lead = s.len() - s.trim_start().len();
    if s[..lead].contains('\n') {
        s = &s[lead..];
    }
    let trail = s.trim_end().len();
    if s[trail..].contains('\n') {
        s = &s[..trail];
    }
    s
}

/// JS string literal at the start of `s`: (value, bytes used).
pub fn js_string(s: &str) -> Option<(String, usize)> {
    let q = s.chars().next().filter(|c| matches!(c, '"' | '\'' | '`'))?;
    let mut out = String::new();
    let mut it = s.char_indices().skip(1);
    while let Some((i, c)) = it.next() {
        match c {
            c if c == q => return Some((out, i + 1)),
            '\\' => {
                let (_, e) = it.next()?;
                match e {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    '0' => out.push('\0'),
                    'u' => {
                        let hex: String = (0..4).filter_map(|_| it.next().map(|x| x.1)).collect();
                        out.push(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32)?);
                    }
                    e => out.push(e),
                }
            }
            c => out.push(c),
        }
    }
    None
}

/// Text a JSX expression shows: its last string literal (`a ?? "x"`), or
/// `None` if it has none.
pub fn expr_text(expr: &str) -> Option<String> {
    let mut last = None;
    let mut i = 0;
    let b = expr.as_bytes();
    while i < b.len() {
        if matches!(b[i], b'"' | b'\'' | b'`') {
            let (v, used) = js_string(&expr[i..])?;
            last = Some(v);
            i += used;
        } else {
            i += 1;
        }
    }
    last
}

/// Index after the brace matching the one at `start`.
fn balanced(src: &str, start: usize) -> Option<usize> {
    let mut depth = 0;
    let mut i = start;
    let b = src.as_bytes();
    while i < b.len() {
        match b[i] {
            b'"' | b'\'' | b'`' => i += js_string(&src[i..])?.1 - 1,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i + 1);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Parse markup. With `jsx`, stops after the first root element closes and
/// treats `{...}` in text as expressions.
pub fn parse(src: &str, jsx: bool) -> Result<Vec<El>, String> {
    let mut stack: Vec<El> = vec![El::default()];
    let b = src.as_bytes();
    let mut i = 0;
    let close_top = |stack: &mut Vec<El>| {
        let el = stack.pop().unwrap();
        stack.last_mut().unwrap().children.push(el);
    };
    while i < b.len() {
        if jsx && stack.len() == 1 && !stack[0].children.is_empty() {
            break;
        }
        if src[i..].starts_with("<!--") {
            i = src[i..].find("-->").map(|e| i + e + 3).unwrap_or(b.len());
        } else if src[i..].starts_with("<!") || src[i..].starts_with("<?") {
            i = src[i..].find('>').map(|e| i + e + 1).unwrap_or(b.len());
        } else if src[i..].starts_with("</") {
            let end = src[i..].find('>').ok_or("etiqueta de cierre sin «>»")? + i;
            let name = src[i + 2..end].trim().to_ascii_lowercase();
            if let Some(pos) = stack.iter().rposition(|e| e.tag == name) {
                if pos > 0 {
                    while stack.len() > pos {
                        close_top(&mut stack);
                    }
                }
            }
            i = end + 1;
        } else if b[i] == b'<' && b.get(i + 1).is_some_and(|c| c.is_ascii_alphabetic()) {
            let mut j = i + 1;
            while j < b.len() && (b[j].is_ascii_alphanumeric() || matches!(b[j], b'-' | b'_' | b'.' | b':')) {
                j += 1;
            }
            let tag = src[i + 1..j].to_string();
            let tag = if jsx { tag } else { tag.to_ascii_lowercase() };
            let mut el = El { tag: tag.clone(), ..Default::default() };
            let mut self_close = false;
            loop {
                while j < b.len() && b[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j >= b.len() {
                    return Err(format!("la etiqueta «{tag}» no se cierra"));
                }
                if src[j..].starts_with("/>") {
                    self_close = true;
                    j += 2;
                    break;
                }
                if b[j] == b'>' {
                    j += 1;
                    break;
                }
                let k0 = j;
                while j < b.len() && !b[j].is_ascii_whitespace() && !matches!(b[j], b'=' | b'>' | b'/') {
                    j += 1;
                }
                if j == k0 {
                    j += 1;
                    continue;
                }
                let key = src[k0..j].to_string();
                while j < b.len() && b[j].is_ascii_whitespace() {
                    j += 1;
                }
                if b.get(j) != Some(&b'=') {
                    el.attrs.push((key, Attr::Flag));
                    continue;
                }
                j += 1;
                while j < b.len() && b[j].is_ascii_whitespace() {
                    j += 1;
                }
                let val = match b.get(j) {
                    Some(b'"') | Some(b'\'') => {
                        let q = b[j] as char;
                        let end = src[j + 1..].find(q).ok_or("valor de atributo sin cerrar")? + j + 1;
                        let raw = &src[j + 1..end];
                        j = end + 1;
                        Attr::Str(if jsx { raw.to_string() } else { decode_entities(raw) })
                    }
                    Some(b'{') => {
                        let end = balanced(src, j).ok_or("expresión sin cerrar")?;
                        let inner = src[j + 1..end - 1].trim().to_string();
                        j = end;
                        Attr::Expr(inner)
                    }
                    _ => {
                        let s0 = j;
                        while j < b.len() && !b[j].is_ascii_whitespace() && b[j] != b'>' {
                            j += 1;
                        }
                        Attr::Str(decode_entities(&src[s0..j]))
                    }
                };
                el.attrs.push((key, val));
            }
            i = j;
            let lower = tag.to_ascii_lowercase();
            if !jsx && (lower == "style" || lower == "script") && !self_close {
                let end = src[i..].to_ascii_lowercase().find(&format!("</{lower}")).map(|e| i + e).unwrap_or(b.len());
                el.text = src[i..end].to_string();
                i = src[end..].find('>').map(|e| end + e + 1).unwrap_or(b.len());
                stack.last_mut().unwrap().children.push(el);
            } else if self_close || (!jsx && VOID.contains(&lower.as_str())) {
                stack.last_mut().unwrap().children.push(el);
            } else {
                stack.push(el);
            }
        } else if jsx && b[i] == b'{' {
            let end = balanced(src, i).ok_or("expresión sin cerrar")?;
            if let Some(t) = expr_text(&src[i + 1..end - 1]) {
                stack.last_mut().unwrap().text.push_str(&t);
            }
            i = end;
        } else {
            let mut j = i + 1;
            while j < b.len() && b[j] != b'<' && !(jsx && b[j] == b'{') {
                j += 1;
            }
            let t = trim_formatting(&src[i..j]);
            if !t.trim().is_empty() {
                let t = if jsx { t.trim() } else { t };
                stack.last_mut().unwrap().text.push_str(&decode_entities(t));
            }
            i = j;
        }
    }
    while stack.len() > 1 {
        close_top(&mut stack);
    }
    Ok(stack.pop().unwrap().children)
}

pub fn escape_text(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\n' => o.push_str("&#10;"),
            '\r' => o.push_str("&#13;"),
            c => o.push(c),
        }
    }
    o
}
