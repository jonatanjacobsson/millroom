//! `urllib.parse` as Python 3.14 has it: only what the camera part needs.
use millroom_py::{value, Res};
use std::fmt::Write;

#[derive(Default)]
pub struct Url {
    pub scheme: Option<String>,
    pub netloc: Option<String>,
    pub path: String,
    pub query: Option<String>,
    pub fragment: Option<String>,
}

/// Characters whose compatibility form holds one of `/?#@:`; such a host could pass for another one.
const SPLITTING: &str = "\u{2047}\u{2048}\u{2049}\u{2100}\u{2101}\u{2105}\u{2106}\u{2a74}\u{fe13}\u{fe16}\u{fe55}\
\u{fe56}\u{fe5f}\u{fe6b}\u{ff03}\u{ff0f}\u{ff1a}\u{ff1f}\u{ff20}";

fn cut(text: &str, at: char) -> (String, Option<String>) {
    match text.split_once(at) {
        Some((a, b)) => (a.into(), Some(b.into())),
        None => (text.into(), None),
    }
}

/// `str.rpartition("@")[2]`.
fn host_info(netloc: &str) -> &str {
    netloc.rsplit_once('@').map_or(netloc, |(_, host)| host)
}

fn check_brackets(netloc: &str) -> Res<()> {
    let host = host_info(netloc);
    let host = match host.split_once('[') {
        Some((before, inside)) => {
            let (host, port) = inside.split_once(']').unwrap_or((inside, ""));
            if !before.is_empty() || !(port.is_empty() || port.starts_with(':')) {
                return value("Invalid IPv6 URL");
            }
            host
        }
        None => host.split(':').next().unwrap_or(""),
    };
    if host.starts_with(['v', 'V']) {
        let fits = host[1..].split_once('.').is_some_and(|(version, rest)| {
            !version.is_empty() && version.bytes().all(|b| b.is_ascii_hexdigit()) && !rest.is_empty()
        });
        return if fits { Ok(()) } else { value("IPvFuture address is invalid") };
    }
    if host.parse::<std::net::Ipv4Addr>().is_ok() {
        return value("An IPv4 address cannot be in brackets");
    }
    let (address, zone) = host.split_once('%').map_or((host, None), |(a, z)| (a, Some(z)));
    if address.parse::<std::net::Ipv6Addr>().is_err() || zone.is_some_and(|z| z.is_empty() || z.contains('%')) {
        return value(format!("{} does not appear to be an IPv4 or IPv6 address", millroom_py::repr_str(host)));
    }
    Ok(())
}

impl Url {
    /// `urlsplit(url)`.
    pub fn split(url: &str) -> Res<Url> {
        let url = url.trim_start_matches(|c| c <= ' ').replace(['\t', '\r', '\n'], "");
        let mut out = Url::default();
        let mut rest = &url[..];
        if let Some((scheme, after)) = url.split_once(':') {
            if scheme.starts_with(|c: char| c.is_ascii_alphabetic())
                && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
            {
                out.scheme = Some(scheme.to_ascii_lowercase());
                rest = after;
            }
        }
        if let Some(after) = rest.strip_prefix("//") {
            let (netloc, path) = after.split_at(after.find(['/', '?', '#']).unwrap_or(after.len()));
            if netloc.contains('[') != netloc.contains(']') {
                return value("Invalid IPv6 URL");
            }
            if netloc.contains('[') {
                check_brackets(netloc)?;
            }
            out.netloc = Some(netloc.into());
            rest = path;
        }
        let (before, fragment) = cut(rest, '#');
        let (path, query) = cut(&before, '?');
        if let Some(netloc) = out.netloc.as_ref().filter(|n| n.contains(|c| SPLITTING.contains(c))) {
            return value(format!("netloc '{netloc}' contains invalid characters under NFKC normalization"));
        }
        (out.path, out.query, out.fragment) = (path, query, fragment);
        Ok(out)
    }

    /// `urlunsplit`, where an empty but present part keeps its mark.
    pub fn join_parts(&self) -> String {
        let mut out = self.scheme.as_ref().filter(|s| !s.is_empty()).map_or_else(String::new, |s| format!("{s}:"));
        match &self.netloc {
            Some(netloc) => {
                let slash = if self.path.is_empty() || self.path.starts_with('/') { "" } else { "/" };
                out += &format!("//{netloc}{slash}");
            }
            None if self.path.starts_with("//") => out += "//",
            None => {}
        }
        out += &self.path;
        for (mark, part) in [('?', &self.query), ('#', &self.fragment)] {
            if let Some(part) = part {
                out.push(mark);
                out += part;
            }
        }
        out
    }

    pub fn has_login(&self) -> bool {
        let netloc = self.netloc.as_deref().unwrap_or("");
        netloc.rsplit_once('@').is_some_and(|(login, _)| !matches!(login, "" | ":"))
    }

    pub fn hostname(&self) -> Option<String> {
        let host = host_info(self.netloc.as_deref().unwrap_or(""));
        let host = match host.split_once('[') {
            Some((_, inside)) => inside.split(']').next(),
            None => host.split(':').next(),
        };
        let host = host.filter(|h| !h.is_empty())?;
        Some(match host.split_once('%') {
            Some((name, zone)) => format!("{}%{zone}", name.to_lowercase()),
            None => host.to_lowercase(),
        })
    }
}

/// `urljoin(base, url)` for an http(s) base.
fn join(base: &str, url: &str) -> Res<String> {
    if url.is_empty() {
        return Ok(base.into());
    }
    let (b, mut u) = (Url::split(base)?, Url::split(url)?);
    if u.scheme.is_some() && u.scheme != b.scheme {
        return Ok(url.into());
    }
    u.scheme = b.scheme;
    if u.netloc.as_ref().is_some_and(|n| !n.is_empty()) {
        return Ok(u.join_parts());
    }
    u.netloc = b.netloc;
    if u.path.is_empty() {
        u.path = b.path;
        if u.query.is_none() {
            u.query = b.query;
            u.fragment = u.fragment.or(b.fragment);
        }
        return Ok(u.join_parts());
    }
    let segments: Vec<&str> = if u.path.starts_with('/') {
        u.path.split('/').collect()
    } else {
        let mut all: Vec<&str> = b.path.split('/').collect();
        if all.last().is_some_and(|s| !s.is_empty()) {
            all.pop();
        }
        all.extend(u.path.split('/'));
        let last = all.len() - 1;
        all.into_iter().enumerate().filter(|(i, s)| *i == 0 || *i == last || !s.is_empty()).map(|(_, s)| s).collect()
    };
    let mut path: Vec<&str> = Vec::new();
    for segment in &segments {
        match *segment {
            ".." => drop(path.pop()),
            "." => {}
            s => path.push(s),
        }
    }
    if matches!(segments.last(), Some(&("." | ".."))) {
        path.push("");
    }
    let path = path.join("/");
    u.path = if path.is_empty() { "/".into() } else { path };
    Ok(u.join_parts())
}

/// Where a Location header leads (`HTTPRedirectHandler.http_error_302`). None for a scheme that is not allowed.
pub fn redirect(from: &str, location: &str) -> Res<Option<String>> {
    let mut u = Url::split(location)?;
    if !matches!(u.scheme.as_deref(), None | Some("http" | "https" | "ftp")) {
        return Ok(None);
    }
    if let Some(bare) = u.path.strip_suffix(';') {
        // Empty parameters of the last segment are dropped, as are an empty query and fragment.
        if !bare[bare.rfind('/').unwrap_or(0)..].contains(';') {
            u.path = bare.into();
        }
    }
    u.query = u.query.filter(|q| !q.is_empty());
    u.fragment = u.fragment.filter(|f| !f.is_empty());
    u.netloc = u.netloc.filter(|n| !n.is_empty());
    if u.netloc.is_none() {
        let rooted = u.path.is_empty() || u.path.starts_with('/');
        u.netloc = (u.scheme.is_some() && rooted).then(String::new);
    } else if u.path.is_empty() {
        u.path = "/".into();
    }
    // Header text is ISO-8859-1: every character stands for one byte.
    let mut quoted = String::new();
    for c in u.join_parts().chars() {
        if c.is_ascii_graphic() {
            quoted.push(c);
        } else {
            let _ = write!(quoted, "%{:02X}", c as u32);
        }
    }
    // A request forgets an empty fragment.
    join(from.strip_suffix('#').unwrap_or(from), &quoted).map(Some)
}

/// `quote(text, safe="")`.
pub fn quote(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"_.-~".contains(&b) {
            out.push(b.into());
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// `unquote(text)`.
pub fn unquote(text: &str) -> String {
    let raw = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        let hex = raw.get(i + 1..i + 3).filter(|h| raw[i] == b'%' && h.iter().all(u8::is_ascii_hexdigit));
        match hex.and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()) {
            Some(b) => {
                out.push(b);
                i += 3;
            }
            None => {
                out.push(raw[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
