//! Reglas de seguridad compartidas: URLs que se pueden abrir y citas de shell.

/// Solo https:// (cualquier host) o http:// hacia este equipo. Sin credenciales en la URL.
pub fn safe_web_url(url: &str) -> bool {
    if url != url.trim() || url.is_empty() {
        return false;
    }
    let lower = url.to_ascii_lowercase();
    let rest = if let Some(r) = lower.strip_prefix("https://") {
        r
    } else if let Some(r) = lower.strip_prefix("http://") {
        r
    } else {
        return false;
    };
    if rest.is_empty() || rest.starts_with('/') {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let host = match authority.rsplit_once('@') {
        Some((_, h)) => h,
        None => authority,
    };
    let host = if host == "::1" {
        host
    } else {
        host.rsplit_once(':').map_or(host, |(h, p)| {
            if p.bytes().all(|b| b.is_ascii_digit()) {
                h
            } else {
                host
            }
        })
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if lower.starts_with("https://") {
        host.chars().all(|c| !c.is_whitespace())
    } else {
        matches!(host, "localhost" | "127.0.0.1" | "[::1]" | "::1")
    }
}

/// Codificación percentual de un componente de URL (deja `/` y los no reservados).
pub fn quote_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'/') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Cita una sola palabra para POSIX sh (`'it'"'"'s'`).
pub fn shlex_quote(s: &str) -> String {
    if !s.is_empty()
        && s.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'_' | b'-' | b'.' | b',' | b':' | b'/' | b'@' | b'+' | b'=' | b'%'
                )
        })
    {
        return s.to_string();
    }
    format!("'{}'", s.replace('\'', "'\"'\"'"))
}

/// Une argv en una cadena citada para POSIX sh.
pub fn shlex_join(argv: &[String]) -> String {
    argv.iter()
        .map(|s| shlex_quote(s))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Parser mínimo de shlex POSIX: suficiente para leer lo que produce `shlex_join`.
pub fn shlex_split(text: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = text.chars().peekable();
    let mut started = false;
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' | '\n' | '\r' => {
                if started {
                    out.push(std::mem::take(&mut cur));
                    started = false;
                }
            }
            '\'' => {
                started = true;
                while let Some(&next) = chars.peek() {
                    if next == '\'' {
                        chars.next();
                        break;
                    }
                    cur.push(next);
                    chars.next();
                }
                if chars.peek().is_none() && !text.ends_with('\'') {
                    return None;
                }
            }
            '"' => {
                started = true;
                let mut closed = false;
                while let Some(next) = chars.next() {
                    match next {
                        '"' => {
                            closed = true;
                            break;
                        }
                        '\\' => match chars.next() {
                            Some(escaped @ ('"' | '\\' | '$' | '`')) => cur.push(escaped),
                            Some(other) => {
                                cur.push('\\');
                                cur.push(other);
                            }
                            None => return None,
                        },
                        other => cur.push(other),
                    }
                }
                if !closed {
                    return None;
                }
            }
            '\\' => {
                started = true;
                cur.push(chars.next()?);
            }
            other => {
                started = true;
                cur.push(other);
            }
        }
    }
    if started {
        out.push(cur);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_y_shlex() {
        assert!(safe_web_url("https://example.com/x"));
        assert!(safe_web_url("http://[::1]:3000/x"));
        assert!(!safe_web_url("http://example.com"));
        assert_eq!(shlex_join(&["a b".into()]), "'a b'");
        assert_eq!(
            shlex_split("sh -c 'cd /p && exec x'"),
            Some(vec!["sh".into(), "-c".into(), "cd /p && exec x".into()])
        );
    }
}
