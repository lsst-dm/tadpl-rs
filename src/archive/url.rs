//! The URL parsing Python applies to a schema URL before checking its form.
//!
//! This ports `urllib.parse.urlparse` and `urllib.parse.unquote` from Python 3.14,
//! including the checks `urlparse` makes on a bracketed host with the `ipaddress` module,
//! which reject a URL by raising `ValueError`.
//! Errors carry Python's messages.

/// Schemes whose last path segment may carry `;` parameters, as `urllib.parse.uses_params` lists.
const USES_PARAMS: [&str; 16] = [
    "", "ftp", "hdl", "prospero", "http", "imap", "https", "shttp", "rtsp", "rtsps", "rtspu",
    "sip", "sips", "mms", "sftp", "tel",
];

/// Characters whose NFKC normalization contains one of `/`, `?`, `#`, `@` or `:`.
///
/// These are every such character in Unicode 16.0, the version of Python 3.14's
/// `unicodedata`, found by normalizing each code point.
/// No canonical composition consumes those five characters, so a network location's
/// normalization contains one of them exactly when it contains one of these characters.
const NFKC_DELIMITERS: [char; 19] = [
    '\u{2047}', '\u{2048}', '\u{2049}', '\u{2100}', '\u{2101}', '\u{2105}', '\u{2106}', '\u{2a74}',
    '\u{fe13}', '\u{fe16}', '\u{fe55}', '\u{fe56}', '\u{fe5f}', '\u{fe6b}', '\u{ff03}', '\u{ff0f}',
    '\u{ff1a}', '\u{ff1f}', '\u{ff20}',
];

/// The parts of a parsed URL that the schema-URL check reads.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct UrlParts {
    /// Scheme, lowercased; empty when the URL has none.
    pub scheme: String,
    /// Network location; empty when the URL has none.
    pub netloc: String,
    /// Path, without query, fragment or the last segment's parameters.
    pub path: String,
}

/// Parse `url` as Python's `urllib.parse.urlparse(url)` does.
///
/// Leading C0 controls and spaces are stripped and every tab, carriage return and line feed
/// is removed before parsing.
/// Fails with Python's `ValueError` message for a malformed bracketed host or a network
/// location that NFKC normalization would give a delimiter.
pub(crate) fn urlparse(url: &str) -> Result<UrlParts, String> {
    let cleaned: String = url
        .trim_start_matches(|c: char| c <= ' ')
        .chars()
        .filter(|c| !matches!(c, '\t' | '\r' | '\n'))
        .collect();
    let mut rest = cleaned.as_str();
    let mut scheme = String::new();
    if let Some(i) = rest.find(':') {
        let candidate = &rest[..i];
        let starts_with_letter = candidate
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic());
        if starts_with_letter
            && candidate
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
        {
            scheme = candidate.to_ascii_lowercase();
            rest = &rest[i + 1..];
        }
    }
    let mut netloc = "";
    if let Some(after) = rest.strip_prefix("//") {
        let end = after.find(['/', '?', '#']).unwrap_or(after.len());
        netloc = &after[..end];
        rest = &after[end..];
        let open = netloc.contains('[');
        let close = netloc.contains(']');
        if open != close {
            return Err("Invalid IPv6 URL".to_owned());
        }
        if open {
            check_bracketed_netloc(netloc)?;
        }
    }
    if let Some(i) = rest.find('#') {
        rest = &rest[..i];
    }
    if let Some(i) = rest.find('?') {
        rest = &rest[..i];
    }
    check_netloc(netloc)?;
    let mut path = rest;
    if USES_PARAMS.contains(&scheme.as_str()) && path.contains(';') {
        let last_segment = path.rfind('/').unwrap_or(0);
        if let Some(i) = path[last_segment..].find(';') {
            path = &path[..last_segment + i];
        }
    }
    Ok(UrlParts {
        scheme,
        netloc: netloc.to_owned(),
        path: path.to_owned(),
    })
}

/// Refuse a network location that NFKC normalization would give a delimiter,
/// as `urllib.parse._checknetloc` does.
fn check_netloc(netloc: &str) -> Result<(), String> {
    if netloc.chars().any(|c| NFKC_DELIMITERS.contains(&c)) {
        return Err(format!(
            "netloc '{netloc}' contains invalid characters under NFKC normalization"
        ));
    }
    Ok(())
}

/// Check the host of a network location holding brackets,
/// as `urllib.parse._check_bracketed_netloc` does.
fn check_bracketed_netloc(netloc: &str) -> Result<(), String> {
    let host_and_port = netloc.rsplit_once('@').map_or(netloc, |(_, h)| h);
    let host = match host_and_port.split_once('[') {
        Some((before, bracketed)) => {
            if !before.is_empty() {
                return Err("Invalid IPv6 URL".to_owned());
            }
            let (host, port) = bracketed.split_once(']').unwrap_or((bracketed, ""));
            if !port.is_empty() && !port.starts_with(':') {
                return Err("Invalid IPv6 URL".to_owned());
            }
            host
        }
        None => host_and_port
            .split_once(':')
            .map_or(host_and_port, |(h, _)| h),
    };
    check_bracketed_host(host)
}

/// Check a bracketed host, as `urllib.parse._check_bracketed_host` does.
///
/// The host must be an IPv6 address or an IPvFuture literal.
fn check_bracketed_host(host: &str) -> Result<(), String> {
    if let Some(rest) = host.strip_prefix(['v', 'V']) {
        let hex = rest.len()
            - rest
                .trim_start_matches(|c: char| c.is_ascii_hexdigit())
                .len();
        let valid = hex > 0
            && rest[hex..]
                .strip_prefix('.')
                .is_some_and(|tail| !tail.is_empty());
        if !valid {
            return Err("IPvFuture address is invalid".to_owned());
        }
        return Ok(());
    }
    if is_ipv4_address(host) {
        return Err("An IPv4 address cannot be in brackets".to_owned());
    }
    if !is_ipv6_address(host) {
        return Err(format!(
            "{} does not appear to be an IPv4 or IPv6 address",
            crate::error::py_repr(host)
        ));
    }
    Ok(())
}

/// Whether `text` is an IPv4 address to Python's `ipaddress.IPv4Address`.
fn is_ipv4_address(text: &str) -> bool {
    !text.contains('/') && ipv4_octets(text).is_some()
}

/// The four octets of a dotted-decimal IPv4 address, parsed as Python's `ipaddress` does.
///
/// Each octet has one to three ASCII digits, no leading zero, and a value up to 255.
fn ipv4_octets(text: &str) -> Option<[u8; 4]> {
    let mut octets = [0u8; 4];
    let mut parts = text.split('.');
    for octet in &mut octets {
        let part = parts.next()?;
        let digits_only = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        if !digits_only || part.len() > 3 || (part.len() > 1 && part.starts_with('0')) {
            return None;
        }
        *octet = part.parse().ok()?;
    }
    parts.next().is_none().then_some(octets)
}

/// Whether `text` is an IPv6 address to Python's `ipaddress.IPv6Address`,
/// which allows a `%` scope identifier.
fn is_ipv6_address(text: &str) -> bool {
    if text.contains('/') {
        return false;
    }
    let address = match text.split_once('%') {
        Some((address, scope)) => {
            if scope.is_empty() || scope.contains('%') {
                return false;
            }
            address
        }
        None => text,
    };
    ipv6_is_valid(address)
}

/// Whether `text` is a valid IPv6 address without scope,
/// following `ipaddress._BaseV6._ip_int_from_string`.
fn ipv6_is_valid(text: &str) -> bool {
    const HEXTETS: usize = 8;
    const MAX_PARTS: usize = HEXTETS + 1;
    if text.is_empty() || text.chars().count() > 45 {
        return false;
    }
    let mut parts: Vec<String> = text.splitn(MAX_PARTS + 1, ':').map(str::to_owned).collect();
    if parts.len() < 3 {
        return false;
    }
    if parts.last().is_some_and(|last| last.contains('.')) {
        let Some(octets) = parts.pop().as_deref().and_then(ipv4_octets) else {
            return false;
        };
        parts.push(format!("{:x}", u16::from_be_bytes([octets[0], octets[1]])));
        parts.push(format!("{:x}", u16::from_be_bytes([octets[2], octets[3]])));
    }
    if parts.len() > MAX_PARTS {
        return false;
    }
    let mut skip_index = None;
    for (i, part) in parts.iter().enumerate().take(parts.len() - 1).skip(1) {
        if part.is_empty() {
            if skip_index.is_some() {
                return false;
            }
            skip_index = Some(i);
        }
    }
    let first_empty = parts[0].is_empty();
    let last_empty = parts[parts.len() - 1].is_empty();
    let (hi, lo) = match skip_index {
        Some(skip) => {
            let mut hi = skip;
            let mut lo = parts.len() - skip - 1;
            if first_empty {
                hi -= 1;
                if hi > 0 {
                    return false;
                }
            }
            if last_empty {
                lo -= 1;
                if lo > 0 {
                    return false;
                }
            }
            if hi + lo >= HEXTETS {
                return false;
            }
            (hi, lo)
        }
        None => {
            if parts.len() != HEXTETS || first_empty || last_empty {
                return false;
            }
            (parts.len(), 0)
        }
    };
    let is_hextet =
        |p: &String| !p.is_empty() && p.len() <= 4 && p.bytes().all(|b| b.is_ascii_hexdigit());
    parts[..hi].iter().all(is_hextet) && parts[parts.len() - lo..].iter().all(is_hextet)
}

/// Replace `%xx` escapes with the bytes they encode, as Python's `urllib.parse.unquote` does.
///
/// Each run of ASCII characters is decoded as UTF-8, with every malformed sequence replaced by
/// U+FFFD; other characters are kept.
/// A `%` not followed by two hexadecimal digits is kept.
pub(crate) fn unquote(text: &str) -> String {
    if !text.contains('%') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        let ascii = rest.bytes().take_while(u8::is_ascii).count();
        out.push_str(&String::from_utf8_lossy(&percent_decode(
            &rest.as_bytes()[..ascii],
        )));
        rest = &rest[ascii..];
        let other = rest
            .char_indices()
            .find(|(_, c)| c.is_ascii())
            .map_or(rest.len(), |(i, _)| i);
        out.push_str(&rest[..other]);
        rest = &rest[other..];
    }
    out
}

/// Decode the `%xx` escapes of ASCII text, as Python's `urllib.parse._unquote_impl` does.
fn percent_decode(ascii: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(ascii.len());
    let mut items = ascii.split(|&b| b == b'%');
    out.extend_from_slice(items.next().unwrap_or_default());
    for item in items {
        match item {
            [high, low, tail @ ..] if high.is_ascii_hexdigit() && low.is_ascii_hexdigit() => {
                out.push(hex_value(*high) << 4 | hex_value(*low));
                out.extend_from_slice(tail);
            }
            _ => {
                out.push(b'%');
                out.extend_from_slice(item);
            }
        }
    }
    out
}

/// Value of an ASCII hexadecimal digit.
fn hex_value(digit: u8) -> u8 {
    match digit {
        b'0'..=b'9' => digit - b'0',
        b'a'..=b'f' => digit - b'a' + 10,
        _ => digit - b'A' + 10,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(scheme: &str, netloc: &str, path: &str) -> UrlParts {
        UrlParts {
            scheme: scheme.to_owned(),
            netloc: netloc.to_owned(),
            path: path.to_owned(),
        }
    }

    #[test]
    fn urlparse_splits_like_python() {
        for (url, want) in [
            (
                " \u{0}HTTPS://h/a;x/b;p?q=/c#f",
                parts("https", "h", "/a;x/b"),
            ),
            ("https:/\t/h/s\r\n/x", parts("https", "h", "/s/x")),
            ("https:h/s/x", parts("https", "", "h/s/x")),
            ("1https://h/x", parts("", "", "1https://h/x")),
            ("ftp://h/a;p", parts("ftp", "h", "/a")),
            ("s3://h/a;p", parts("s3", "h", "/a;p")),
            ("//h/x", parts("", "h", "/x")),
            ("https://u@[::1]:8/x", parts("https", "u@[::1]:8", "/x")),
            ("https://im\u{e4}ges/x", parts("https", "im\u{e4}ges", "/x")),
        ] {
            assert_eq!(urlparse(url).unwrap(), want, "{url:?}");
        }
    }

    #[test]
    fn urlparse_refuses_what_python_refuses() {
        for (url, message) in [
            ("https://a[::1]/x", "Invalid IPv6 URL"),
            ("https://[::1]x/x", "Invalid IPv6 URL"),
            ("https://[::1/x", "Invalid IPv6 URL"),
            ("https://::1]/x", "Invalid IPv6 URL"),
            (
                "https://[1.2.3.4]/x",
                "An IPv4 address cannot be in brackets",
            ),
            ("https://[v1.]/x", "IPvFuture address is invalid"),
            ("https://[vg.x]/x", "IPvFuture address is invalid"),
            (
                "https://[zzz]/x",
                "'zzz' does not appear to be an IPv4 or IPv6 address",
            ),
            (
                "https://[x]@host/x",
                "'host' does not appear to be an IPv4 or IPv6 address",
            ),
            (
                "https://images\u{ff0f}lsst.io/x",
                "netloc 'images\u{ff0f}lsst.io' contains invalid characters under NFKC normalization",
            ),
            (
                "https://images\u{2100}lsst.io/x",
                "netloc 'images\u{2100}lsst.io' contains invalid characters under NFKC normalization",
            ),
        ] {
            assert_eq!(urlparse(url).unwrap_err(), message, "{url:?}");
        }
    }

    #[test]
    fn ipv6_follows_python_ipaddress() {
        for valid in [
            "::",
            "::1",
            "1::",
            "1:2:3:4:5:6:7:8",
            "1:2:3:4:5:6:7::",
            "::2:3:4:5:6:7:8",
            "::ffff:1.2.3.4",
            "1:2:3:4:5:6:1.2.3.4",
            "fe80::1%eth0",
            "ABCD:ef01::",
        ] {
            assert!(is_ipv6_address(valid), "{valid}");
        }
        for invalid in [
            "",
            ":",
            "1:2",
            ":::",
            "1::2::3",
            ":1::2",
            "1::2:",
            "1::2:3:4:5:6:7:8",
            "1:2:3:4:5:6:7",
            "1:2:3:4:5:6:7:8:9",
            "12345::",
            "g::",
            "::ffff:1.2.3.04",
            "::ffff:1.2.3",
            "::ffff:256.2.3.4",
            "fe80::1%",
            "fe80::1%a%b",
            "1:2:3:4:5:6:7:8:1.2.3.4",
            "0000:0000:0000:0000:0000:0000:0000:0000:1",
        ] {
            assert!(!is_ipv6_address(invalid), "{invalid}");
        }
        assert!(is_ipv4_address("1.2.3.4"));
        assert!(!is_ipv4_address("1.2.3.04"));
        assert!(!is_ipv4_address("1.2.3"));
    }

    #[test]
    fn unquote_matches_python() {
        for (text, want) in [
            ("visit%5Fimage", "visit_image"),
            ("visit%2dimage", "visit-image"),
            ("visit%ff%e2%82image", "visit\u{fffd}\u{fffd}image"),
            ("vis\u{e9}%41", "vis\u{e9}A"),
            ("1.1%", "1.1%"),
            ("%4", "%4"),
            ("%zz%41", "%zzA"),
            ("plain", "plain"),
        ] {
            assert_eq!(unquote(text), want, "{text}");
        }
    }
}
