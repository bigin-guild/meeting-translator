//! Which proxy a request takes, as the Python app's libraries choose it on Windows: `urllib.request`'s
//! `getproxies()` and `proxy_bypass()` (environment variables first, else the registry's Internet Settings) with its
//! `_parse_proxy`, `websockets` 17's `get_proxy` and `parse_proxy`, and the Anthropic SDK's `get_environment_proxies`
//! with httpx2's `URLPattern` mount choice. Pure: the environment and the registry values are inputs.
//!
//! A proxy URL may hold a password: errors never quote it, and the `Debug` of every type here leaves values out.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use crate::text::strip;

/// One registry value, typed as `winreg.QueryValueEx` returns it.
#[derive(Clone, PartialEq, Eq)]
pub enum RegValue {
    Dword(u32),
    Qword(u64),
    /// `REG_SZ` or `REG_EXPAND_SZ` (not expanded), up to its first NUL.
    Sz(String),
    MultiSz(Vec<String>),
    /// `REG_BINARY` and every other type.
    Binary(Vec<u8>),
}

impl fmt::Debug for RegValue {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            RegValue::Dword(_) => "Dword(..)",
            RegValue::Qword(_) => "Qword(..)",
            RegValue::Sz(_) => "Sz(..)",
            RegValue::MultiSz(_) => "MultiSz(..)",
            RegValue::Binary(_) => "Binary(..)",
        })
    }
}

impl RegValue {
    // Python's truthiness of the value (an empty REG_BINARY reads as `None`).
    fn truthy(&self) -> bool {
        match self {
            RegValue::Dword(n) => *n != 0,
            RegValue::Qword(n) => *n != 0,
            RegValue::Sz(s) => !s.is_empty(),
            RegValue::MultiSz(v) => !v.is_empty(),
            RegValue::Binary(b) => !b.is_empty(),
        }
    }

    // `str()` of the value.
    fn py_str(&self) -> String {
        match self {
            RegValue::Dword(n) => n.to_string(),
            RegValue::Qword(n) => n.to_string(),
            RegValue::Sz(s) => s.clone(),
            RegValue::MultiSz(v) => format!(
                "[{}]",
                v.iter().map(|s| repr_str(s)).collect::<Vec<_>>().join(", ")
            ),
            RegValue::Binary(b) if b.is_empty() => "None".into(),
            RegValue::Binary(b) => repr_bytes(b),
        }
    }
}

/// `HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings`: the three values the proxy rules read, each
/// `None` when missing.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct InternetSettings {
    pub proxy_enable: Option<RegValue>,
    pub proxy_server: Option<RegValue>,
    pub proxy_override: Option<RegValue>,
}

impl fmt::Debug for InternetSettings {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.debug_struct("InternetSettings")
            .field("proxy_enable", &self.proxy_enable)
            .field("proxy_server", &self.proxy_server.as_ref().map(|_| ".."))
            .field(
                "proxy_override",
                &self.proxy_override.as_ref().map(|_| ".."),
            )
            .finish()
    }
}

/// A Python `dict` of strings, in insertion order.
pub type Table = Vec<(String, String)>;

/// `d.get(key)`.
pub fn get<'a>(table: &'a [(String, String)], key: &str) -> Option<&'a str> {
    table
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

fn set(table: &mut Table, key: &str, value: String) {
    match table.iter_mut().find(|(k, _)| k == key) {
        Some(entry) => entry.1 = value,
        None => table.push((key.into(), value)),
    }
}

fn pop(table: &mut Table, key: &str) {
    table.retain(|(k, _)| k != key);
}

/// An exception the Python code raises, by class name, in its words less any URL.
#[derive(Clone, PartialEq, Eq)]
pub struct ProxyError {
    pub kind: &'static str,
    pub message: String,
}

impl ProxyError {
    fn new(kind: &'static str, message: impl Into<String>) -> ProxyError {
        ProxyError {
            kind,
            message: message.into(),
        }
    }
}

impl fmt::Debug for ProxyError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}: {}", self.kind, self.message)
    }
}

impl fmt::Display for ProxyError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ProxyError {}

/// `os.environ` on Windows: names upper-cased, a repeated name keeps its first place and its last value.
pub fn environ(vars: &[(String, String)]) -> Table {
    let mut out = Table::new();
    for (name, value) in vars {
        set(&mut out, &name.to_uppercase(), value.clone());
    }
    out
}

/// `urllib.request.getproxies_environment()` over `os.environ` (see [`environ`]).
pub fn getproxies_environment(environ: &[(String, String)]) -> Table {
    let mut proxies = Table::new();
    let mut seen = Vec::new();
    for (name, value) in environ {
        let chars: Vec<char> = name.chars().collect();
        let n = chars.len();
        if n > 5
            && chars[n - 6] == '_'
            && chars[n - 5..].iter().collect::<String>().to_lowercase() == "proxy"
        {
            let proxy_name = chars[..n - 6].iter().collect::<String>().to_lowercase();
            if !value.is_empty() {
                set(&mut proxies, &proxy_name, value.clone());
            }
            seen.push((name, value, proxy_name));
        }
    }
    if environ.iter().any(|(k, _)| k == "REQUEST_METHOD") {
        pop(&mut proxies, "http");
    }
    for (name, value, proxy_name) in seen {
        if name.ends_with("_proxy") {
            if value.is_empty() {
                pop(&mut proxies, &proxy_name);
            } else {
                set(&mut proxies, &proxy_name, value.clone());
            }
        }
    }
    proxies
}

/// `urllib.request.getproxies_registry()`; `None` is a missing key.
pub fn getproxies_registry(settings: Option<&InternetSettings>) -> Table {
    let mut proxies = Table::new();
    let Some(s) = settings else {
        return proxies;
    };
    let Some(enable) = &s.proxy_enable else {
        return proxies;
    };
    if !enable.truthy() {
        return proxies;
    }
    let Some(server) = &s.proxy_server else {
        return proxies;
    };
    let mut server = server.py_str();
    if !server.contains('=') && !server.contains(';') {
        server = format!("http={server};https={server};ftp={server}");
    }
    for p in server.split(';') {
        // A part with no `=` raises ValueError: Python keeps what it read and skips the SOCKS step.
        let Some((protocol, address)) = p.split_once('=') else {
            return proxies;
        };
        let address = if has_scheme_prefix(address) {
            address.to_string()
        } else if matches!(protocol, "http" | "https" | "ftp") {
            format!("http://{address}")
        } else if protocol == "socks" {
            format!("socks://{address}")
        } else {
            address.to_string()
        };
        set(&mut proxies, protocol, address);
    }
    if let Some(socks) = get(&proxies, "socks").filter(|s| !s.is_empty()) {
        let address = match socks.strip_prefix("socks://") {
            Some(rest) => format!("socks4://{rest}"),
            None => socks.to_string(),
        };
        for key in ["http", "https"] {
            if get(&proxies, key).is_none_or(str::is_empty) {
                set(&mut proxies, key, address.clone());
            }
        }
    }
    proxies
}

// `re.match('(?:[^/:]+)://', address)`.
fn has_scheme_prefix(address: &str) -> bool {
    match address.find(['/', ':']) {
        Some(i) if i > 0 => address[i..].starts_with("://"),
        _ => false,
    }
}

/// `urllib.request.getproxies()` on Windows: the environment's, else the registry's.
pub fn getproxies(environ: &[(String, String)], settings: Option<&InternetSettings>) -> Table {
    let env = getproxies_environment(environ);
    if env.is_empty() {
        getproxies_registry(settings)
    } else {
        env
    }
}

// `urllib.parse._splitport`.
fn splitport(host: &str) -> (&str, Option<&str>) {
    if let Some(i) = host.rfind(':') {
        let port = &host[i + 1..];
        if port.bytes().all(|b| b.is_ascii_digit()) {
            return (&host[..i], (!port.is_empty()).then_some(port));
        }
    }
    (host, None)
}

/// `urllib.request.proxy_bypass_environment(host, proxies)`.
pub fn proxy_bypass_environment(host: &str, proxies: &[(String, String)]) -> bool {
    let Some(no_proxy) = get(proxies, "no") else {
        return false;
    };
    if no_proxy == "*" {
        return true;
    }
    let host = host.to_lowercase();
    let (hostonly, _) = splitport(&host);
    for name in no_proxy.split(',') {
        let name = strip(name);
        if name.is_empty() {
            continue;
        }
        let name = name.trim_start_matches('.').to_lowercase();
        if hostonly == name || host == name {
            return true;
        }
        let name = format!(".{name}");
        if hostonly.ends_with(&name) || host.ends_with(&name) {
            return true;
        }
    }
    false
}

/// `urllib.request.proxy_bypass_registry(host)`.
pub fn proxy_bypass_registry(host: &str, settings: Option<&InternetSettings>) -> bool {
    let Some(s) = settings else {
        return false;
    };
    let (Some(enable), Some(over)) = (&s.proxy_enable, &s.proxy_override) else {
        return false;
    };
    let over = over.py_str();
    if !enable.truthy() || over.is_empty() {
        return false;
    }
    let (host, _) = splitport(host);
    for test in over.split(';') {
        let test = strip(test);
        if test == "<local>" {
            if !host.contains('.') {
                return true;
            }
        } else if fnmatch(host, test) {
            return true;
        }
    }
    false
}

/// `urllib.request.proxy_bypass(host)` on Windows.
pub fn proxy_bypass(
    host: &str,
    environ: &[(String, String)],
    settings: Option<&InternetSettings>,
) -> bool {
    let env = getproxies_environment(environ);
    if env.is_empty() {
        proxy_bypass_registry(host, settings)
    } else {
        proxy_bypass_environment(host, &env)
    }
}

// `os.path.normcase` on Windows.
fn normcase(s: &str) -> Vec<char> {
    s.replace('/', "\\").to_lowercase().chars().collect()
}

enum Token {
    Star,
    Any,
    Char(char),
    /// A `[...]` set: negated, single characters and ranges.
    Set(bool, Vec<(char, char)>),
    /// A set Python's `fnmatch` turns into `(?!)`.
    Never,
}

/// `fnmatch.fnmatch(name, pat)` on Windows: case-insensitive, `/` as `\`, `*`, `?`, `[...]` and `[!...]`.
pub fn fnmatch(name: &str, pat: &str) -> bool {
    let name = normcase(name);
    let tokens = translate(&normcase(pat));
    matches_from(&name, &tokens)
}

fn translate(pat: &[char]) -> Vec<Token> {
    let (mut out, mut i, n) = (Vec::new(), 0, pat.len());
    while i < n {
        let c = pat[i];
        i += 1;
        match c {
            '*' => {
                if !matches!(out.last(), Some(Token::Star)) {
                    out.push(Token::Star);
                }
            }
            '?' => out.push(Token::Any),
            '[' => {
                let mut j = i;
                if j < n && pat[j] == '!' {
                    j += 1;
                }
                if j < n && pat[j] == ']' {
                    j += 1;
                }
                while j < n && pat[j] != ']' {
                    j += 1;
                }
                if j >= n {
                    out.push(Token::Char('['));
                    continue;
                }
                let stuff = &pat[i..j];
                i = j + 1;
                if stuff.is_empty() {
                    out.push(Token::Never);
                } else if stuff == ['!'] {
                    out.push(Token::Any);
                } else {
                    let (negated, body) = match stuff[0] {
                        '!' => (true, &stuff[1..]),
                        _ => (false, stuff),
                    };
                    out.push(set_token(negated, body));
                }
            }
            c => out.push(Token::Char(c)),
        }
    }
    out
}

// A set's members: `a-z` is a range, one whose ends are reversed matches nothing, `-` first or last is itself.
fn set_token(negated: bool, body: &[char]) -> Token {
    let mut items = Vec::new();
    let mut k = 0;
    while k < body.len() {
        if k + 2 < body.len() && body[k + 1] == '-' {
            if body[k] <= body[k + 2] {
                items.push((body[k], body[k + 2]));
            }
            k += 3;
        } else {
            items.push((body[k], body[k]));
            k += 1;
        }
    }
    if items.is_empty() && !negated {
        return Token::Never;
    }
    Token::Set(negated, items)
}

// Each token but `*` takes one character, so going back to the last `*` alone finds every match, in linear steps
// per star rather than the exponential search of trying every split.
fn matches_from(name: &[char], tokens: &[Token]) -> bool {
    let one = |t: &Token, c: char| match t {
        Token::Any => true,
        Token::Char(p) => *p == c,
        Token::Set(negated, items) => {
            items.iter().any(|(lo, hi)| (*lo..=*hi).contains(&c)) != *negated
        }
        Token::Never | Token::Star => false,
    };
    let (mut n, mut t) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while n < name.len() {
        match tokens.get(t) {
            Some(Token::Star) => {
                star = Some((t, n));
                t += 1;
            }
            Some(tok) if one(tok, name[n]) => {
                n += 1;
                t += 1;
            }
            _ => match star {
                Some((st, sn)) => {
                    star = Some((st, sn + 1));
                    t = st + 1;
                    n = sn + 1;
                }
                None => return false,
            },
        }
    }
    tokens[t..].iter().all(|tok| matches!(tok, Token::Star))
}

/// `urllib.parse.unquote(s)`: `%XX` escapes decoded as UTF-8, invalid bytes replaced.
pub fn unquote(s: &str) -> String {
    match unquote_bytes(s) {
        Some(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        None => s.to_string(),
    }
}

fn unquote_bytes(s: &str) -> Option<Vec<u8>> {
    if !s.contains('%') {
        return None;
    }
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%'
            && i + 2 < b.len()
            && let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2]))
        {
            out.push((h * 16 + l) as u8);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    Some(out)
}

// `unquote(s, errors="strict")`.
fn unquote_strict(s: &str) -> Result<String, ProxyError> {
    match unquote_bytes(s) {
        None => Ok(s.to_string()),
        Some(bytes) => String::from_utf8(bytes)
            .map_err(|_| ProxyError::new("UnicodeDecodeError", "'utf-8' codec can't decode bytes")),
    }
}

/// What `urllib.request._parse_proxy` gives: the scheme (lower case) when a URL was given, the user and password,
/// and `host:port`, all still quoted.
#[derive(Clone, PartialEq, Eq)]
pub struct UrllibProxy {
    pub scheme: Option<String>,
    pub user: Option<String>,
    pub password: Option<String>,
    pub hostport: String,
}

impl fmt::Debug for UrllibProxy {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("UrllibProxy { .. }")
    }
}

// `urllib.parse._splittype`: `([^/:]+):(.*)`.
fn splittype(url: &str) -> (Option<String>, &str) {
    match url.find(['/', ':']) {
        Some(i) if i > 0 && url[i..].starts_with(':') => {
            (Some(url[..i].to_lowercase()), &url[i + 1..])
        }
        _ => (None, url),
    }
}

/// `urllib.request._parse_proxy(proxy)`. Python's `ValueError` quotes the proxy: its message here does not.
pub fn parse_proxy_urllib(proxy: &str) -> Result<UrllibProxy, ProxyError> {
    let (mut scheme, r_scheme) = splittype(proxy);
    let authority = if !r_scheme.starts_with('/') {
        scheme = None;
        proxy
    } else {
        if !r_scheme.starts_with("//") {
            return Err(ProxyError::new("ValueError", "proxy URL with no authority"));
        }
        let end = match r_scheme.find('@') {
            Some(at) => r_scheme[at..].find('/').map(|e| e + at),
            None => r_scheme[2..].find('/').map(|e| e + 2),
        };
        &r_scheme[2..end.unwrap_or(r_scheme.len())]
    };
    let (userinfo, hostport) = match authority.rfind('@') {
        Some(at) => (Some(&authority[..at]), &authority[at + 1..]),
        None => (None, authority),
    };
    let (user, password) = match userinfo {
        None => (None, None),
        Some(info) => match info.split_once(':') {
            Some((u, p)) => (Some(u.to_string()), Some(p.to_string())),
            None => (Some(info.to_string()), None),
        },
    };
    Ok(UrllibProxy {
        scheme,
        user,
        password,
        hostport: hostport.to_string(),
    })
}

/// A proxy `urllib`'s `ProxyHandler` routes one request through: the address it connects to, the scheme of the
/// proxy URL (the request's own when it gave none), and the `Basic` credentials it sends, if any.
#[derive(Clone, PartialEq, Eq)]
pub struct UrllibRoute {
    pub proxy_type: String,
    pub hostport: String,
    pub basic: Option<String>,
}

impl fmt::Debug for UrllibRoute {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("UrllibRoute { .. }")
    }
}

/// `ProxyHandler(proxies).proxy_open` for a request of scheme `req_type` to `req_host` (the URL's authority): `None`
/// goes direct. `bypass` is `urllib.request.proxy_bypass`.
pub fn urllib_route(
    proxies: &[(String, String)],
    req_type: &str,
    req_host: &str,
    bypass: impl Fn(&str) -> bool,
) -> Result<Option<UrllibRoute>, ProxyError> {
    let Some(proxy) = proxies
        .iter()
        .rev()
        .find(|(k, _)| k.to_lowercase() == req_type)
        .map(|(_, v)| v)
    else {
        return Ok(None);
    };
    let parsed = parse_proxy_urllib(proxy)?;
    let proxy_type = parsed.scheme.unwrap_or_else(|| req_type.to_string());
    if !req_host.is_empty() && bypass(req_host) {
        return Ok(None);
    }
    let basic = match (&parsed.user, &parsed.password) {
        (Some(u), Some(p)) if !u.is_empty() && !p.is_empty() => Some(basic_auth(
            format!("{}:{}", unquote(u), unquote(p)).as_bytes(),
        )),
        _ => None,
    };
    Ok(Some(UrllibRoute {
        proxy_type,
        hostport: unquote(&parsed.hostport),
        basic,
    }))
}

/// The host and port `http.client` connects to for `host` (`HTTPConnection._get_hostport`): `default` when no port is
/// given (80 for `HTTPConnection`, 443 for `HTTPSConnection`, whatever the proxy's scheme); `None` for a port it
/// refuses or a socket cannot use.
pub fn http_client_address(host: &str, default: u16) -> Option<(String, u16)> {
    let (mut host, mut port) = (host, default);
    if let Some(i) = host.rfind(':')
        && host.rfind(']').is_none_or(|j| i > j)
    {
        let given = &host[i + 1..];
        if !given.is_empty() {
            port = given
                .bytes()
                .all(|b| b.is_ascii_digit())
                .then(|| given.parse().ok())
                .flatten()?;
        }
        host = &host[..i];
    }
    if host.len() >= 2 && host.starts_with('[') && host.ends_with(']') {
        host = &host[1..host.len() - 1];
    }
    Some((host.to_string(), port))
}

/// A `urllib.request.Request`'s `type` and `host` for `url` (`None` when it has no scheme).
pub fn urllib_request(url: &str) -> Option<(String, String)> {
    let (scheme, rest) = splittype(url);
    let rest = rest.strip_prefix("//").unwrap_or("");
    let end = rest.find(['/', '#', '?']).unwrap_or(rest.len());
    Some((scheme?, unquote(&rest[..end])))
}

/// `Basic <base64>` of the given `user:password` bytes.
pub fn basic_auth(user_pass: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::from("Basic ");
    for chunk in user_pass.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for k in 0..4 {
            if k <= chunk.len() {
                out.push(ABC[(n >> (18 - 6 * k)) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// What `urllib.parse.urlsplit` gives, with the `netloc` pieces its result's properties read.
struct Split {
    scheme: String,
    netloc: String,
    path: String,
    query: String,
    fragment: String,
}

// `urllib.parse._check_bracketed_netloc`, for a netloc holding both brackets. Python's `ipaddress` error quotes the
// host, which may come from a password holding brackets: the message leaves it out.
fn check_bracketed_netloc(netloc: &str) -> Result<(), ProxyError> {
    let invalid = |m: &str| Err(ProxyError::new("ValueError", m));
    let hostport = netloc.rsplit_once('@').map_or(netloc, |(_, h)| h);
    let host = match hostport.split_once('[') {
        Some((before, _)) if !before.is_empty() => return invalid("Invalid IPv6 URL"),
        Some((_, bracketed)) => {
            let (host, port) = bracketed.split_once(']').unwrap_or((bracketed, ""));
            if !port.is_empty() && !port.starts_with(':') {
                return invalid("Invalid IPv6 URL");
            }
            host
        }
        None => hostport.split_once(':').map_or(hostport, |(h, _)| h),
    };
    if let Some(future) = host.strip_prefix('v') {
        let valid = future.split_once('.').is_some_and(|(hex, rest)| {
            !hex.is_empty()
                && hex.bytes().all(|b| b.is_ascii_hexdigit())
                && !rest.is_empty()
                && !rest.contains('\n')
        });
        return if valid {
            Ok(())
        } else {
            invalid("IPvFuture address is invalid")
        };
    }
    let unscoped = host.split_once('%').map_or(host, |(h, _)| h);
    if unscoped.parse::<Ipv6Addr>().is_ok() && !host.ends_with('%') {
        Ok(())
    } else if host.parse::<Ipv4Addr>().is_ok() {
        invalid("An IPv4 address cannot be in brackets")
    } else {
        invalid("does not appear to be an IPv4 or IPv6 address")
    }
}

fn urlsplit(url: &str) -> Result<Split, ProxyError> {
    let url: String = url
        .trim_start_matches(|c: char| c <= ' ')
        .chars()
        .filter(|c| !matches!(c, '\t' | '\r' | '\n'))
        .collect();
    let mut rest = url.as_str();
    let mut scheme = String::new();
    if let Some(i) = rest.find(':')
        && i > 0
        && rest.as_bytes()[0].is_ascii_alphabetic()
        && rest[..i]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b))
    {
        scheme = rest[..i].to_ascii_lowercase();
        rest = &rest[i + 1..];
    }
    let mut netloc = String::new();
    if let Some(after) = rest.strip_prefix("//") {
        let end = after.find(['/', '?', '#']).unwrap_or(after.len());
        netloc = after[..end].to_string();
        rest = &after[end..];
        if netloc.contains('[') != netloc.contains(']') {
            return Err(ProxyError::new("ValueError", "Invalid IPv6 URL"));
        }
        if netloc.contains('[') {
            check_bracketed_netloc(&netloc)?;
        }
    }
    let (rest, fragment) = rest.split_once('#').unwrap_or((rest, ""));
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    Ok(Split {
        scheme,
        netloc,
        path: path.into(),
        query: query.into(),
        fragment: fragment.into(),
    })
}

impl Split {
    fn userinfo(&self) -> (Option<&str>, Option<&str>) {
        match self.netloc.rsplit_once('@') {
            None => (None, None),
            Some((info, _)) => match info.split_once(':') {
                Some((u, p)) => (Some(u), Some(p)),
                None => (Some(info), None),
            },
        }
    }

    fn hostinfo(&self) -> (&str, &str) {
        let hostinfo = self
            .netloc
            .rsplit_once('@')
            .map_or(self.netloc.as_str(), |(_, h)| h);
        match hostinfo.split_once('[') {
            Some((_, bracketed)) => {
                let (host, port) = bracketed.split_once(']').unwrap_or((bracketed, ""));
                (host, port.split_once(':').map_or("", |(_, p)| p))
            }
            None => hostinfo.split_once(':').unwrap_or((hostinfo, "")),
        }
    }

    fn hostname(&self) -> Option<String> {
        let (host, _) = self.hostinfo();
        if host.is_empty() {
            return None;
        }
        Some(match host.split_once('%') {
            Some((h, zone)) => format!("{}%{zone}", h.to_lowercase()),
            None => host.to_lowercase(),
        })
    }

    fn port(&self) -> Result<Option<u16>, ProxyError> {
        let (_, port) = self.hostinfo();
        if port.is_empty() {
            return Ok(None);
        }
        // Python quotes the port; it can be the start of a password (`user:pass/word@host`), so it is left out.
        if !port.bytes().all(|b| b.is_ascii_digit()) {
            return Err(ProxyError::new(
                "ValueError",
                "Port could not be cast to integer value",
            ));
        }
        let digits = port.trim_start_matches('0');
        let n = if digits.len() > 5 {
            None
        } else {
            u16::try_from(digits.parse::<u32>().unwrap_or(0)).ok()
        };
        n.map(Some)
            .ok_or_else(|| ProxyError::new("ValueError", "Port out of range 0-65535"))
    }
}

/// A proxy as `websockets.proxy.parse_proxy` gives it.
#[derive(Clone, PartialEq, Eq)]
pub struct WsProxy {
    /// `socks5h`, `socks5`, `socks4a`, `socks4`, `https` or `http`.
    pub scheme: String,
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<String>,
}

impl fmt::Debug for WsProxy {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "WsProxy {{ scheme: {:?}, .. }}", self.scheme)
    }
}

/// `websockets.proxy.get_proxy` for a WebSocket URI's host and port.
pub fn ws_get_proxy(
    host: &str,
    port: u16,
    secure: bool,
    environ: &[(String, String)],
    settings: Option<&InternetSettings>,
) -> Option<String> {
    if proxy_bypass(&format!("{host}:{port}"), environ, settings) {
        return None;
    }
    let proxies = getproxies(environ, settings);
    let schemes: &[&str] = if secure {
        &["wss", "socks", "https"]
    } else {
        &["ws", "socks", "https", "http"]
    };
    schemes.iter().find_map(|scheme| {
        let proxy = get(&proxies, scheme)?;
        Some(match proxy.strip_prefix("http://") {
            Some(rest) if *scheme == "socks" => format!("socks5h://{rest}"),
            _ => proxy.to_string(),
        })
    })
}

/// `websockets.proxy.parse_proxy(proxy)`; `InvalidProxy`'s message here is its reason, without the proxy.
pub fn ws_parse_proxy(proxy: &str) -> Result<WsProxy, ProxyError> {
    let invalid =
        |why: String| ProxyError::new("InvalidProxy", format!("isn't a valid proxy: {why}"));
    let parsed = urlsplit(proxy)?;
    if !matches!(
        parsed.scheme.as_str(),
        "socks5h" | "socks5" | "socks4a" | "socks4" | "https" | "http"
    ) {
        return Err(invalid(format!("scheme {} isn't supported", parsed.scheme)));
    }
    let Some(host) = parsed.hostname() else {
        return Err(invalid("hostname isn't provided".into()));
    };
    if !matches!(parsed.path.as_str(), "" | "/") {
        return Err(invalid("path is meaningless".into()));
    }
    if !parsed.query.is_empty() {
        return Err(invalid("query is meaningless".into()));
    }
    if !parsed.fragment.is_empty() {
        return Err(invalid("fragment is meaningless".into()));
    }
    let port = match parsed.port()? {
        Some(p) if p != 0 => p,
        _ if parsed.scheme == "https" => 443,
        _ => 80,
    };
    let (username, password) = match parsed.userinfo() {
        (None, _) => (None, None),
        (Some(_), None) => return Err(invalid("username provided without password".into())),
        (Some(u), Some(p)) => (Some(unquote_strict(u)?), Some(unquote_strict(p)?)),
    };
    Ok(WsProxy {
        scheme: parsed.scheme,
        host,
        port,
        username,
        password,
    })
}

/// `websockets.headers.build_host(host, port, secure)`: brackets an IPv6 address, adds a port that isn't the
/// default (or always, for `CONNECT`).
pub fn ws_build_host(host: &str, port: u16, secure: bool, always_include_port: bool) -> String {
    let host = if host.parse::<Ipv6Addr>().is_ok() {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    if always_include_port || port != if secure { 443 } else { 80 } {
        format!("{host}:{port}")
    } else {
        host
    }
}

/// `get_environment_proxies()` of the `anthropic` SDK: mount patterns and their proxy (`None` goes direct), in order.
pub fn sdk_mounts(proxies: &[(String, String)]) -> Vec<(String, Option<String>)> {
    let mut mounts: Vec<(String, Option<String>)> = Vec::new();
    let mut put =
        |key: String, value: Option<String>| match mounts.iter_mut().find(|(k, _)| *k == key) {
            Some(entry) => entry.1 = value,
            None => mounts.push((key, value)),
        };
    for scheme in ["http", "https", "all"] {
        if let Some(proxy) = get(proxies, scheme).filter(|p| !p.is_empty()) {
            let proxy = if proxy.contains("://") {
                proxy.to_string()
            } else {
                format!("http://{proxy}")
            };
            put(format!("{scheme}://"), Some(proxy));
        }
    }
    for host in get(proxies, "no").unwrap_or("").split(',') {
        let host = strip(host);
        if host == "*" {
            return vec![];
        } else if host.is_empty() {
            continue;
        } else if host.contains("://") {
            put(host.to_string(), None);
        } else if ip_before_slash::<Ipv4Addr>(host) {
            put(format!("all://{host}"), None);
        } else if ip_before_slash::<Ipv6Addr>(host) {
            put(format!("all://[{host}]"), None);
        } else if host.to_lowercase() == "localhost" {
            put(format!("all://{host}"), None);
        } else {
            put(format!("all://*{host}"), None);
        }
    }
    mounts
}

fn ip_before_slash<T: std::str::FromStr>(host: &str) -> bool {
    host.split('/').next().unwrap_or("").parse::<T>().is_ok()
}

/// An httpx2 URL's scheme, host and port (`None` for the scheme's default).
struct HttpxUrl {
    scheme: String,
    host: String,
    port: Option<u16>,
    path: String,
    username: String,
    password: String,
}

fn httpx_url(url: &str) -> Result<HttpxUrl, ProxyError> {
    let (scheme, rest) = match url.split_once("://") {
        Some((s, r)) => (s.to_ascii_lowercase(), r),
        None => (String::new(), url),
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, path) = (&rest[..end], &rest[end..]);
    let path = path.split(['?', '#']).next().unwrap_or("").to_string();
    let (userinfo, hostport) = match authority.rsplit_once('@') {
        Some((u, h)) => (u, h),
        None => ("", authority),
    };
    let (username, password) = userinfo.split_once(':').unwrap_or((userinfo, ""));
    let (host, port) = if let Some(b) = hostport.strip_prefix('[') {
        let (h, p) = b.split_once(']').unwrap_or((b, ""));
        (h, p.strip_prefix(':').unwrap_or(""))
    } else {
        hostport.split_once(':').unwrap_or((hostport, ""))
    };
    let port = if port.is_empty() {
        None
    } else {
        let n = port
            .parse::<u16>()
            .ok()
            .filter(|_| port.bytes().all(|b| b.is_ascii_digit()))
            // httpx quotes the port, which can be part of a password: left out.
            .ok_or_else(|| ProxyError::new("InvalidURL", "Invalid port"))?;
        let default = match scheme.as_str() {
            "http" | "ws" => Some(80),
            "https" | "wss" => Some(443),
            "ftp" => Some(21),
            _ => None,
        };
        (default != Some(n)).then_some(n)
    };
    Ok(HttpxUrl {
        scheme,
        host: host.to_lowercase(),
        port,
        path,
        username: unquote(username),
        password: unquote(password),
    })
}

/// A proxy the SDK's transport would use: the URL to connect to (scheme, host and port only) and its credentials.
#[derive(Clone, PartialEq, Eq)]
pub struct SdkProxy {
    /// `http` or `https`.
    pub scheme: String,
    pub host: String,
    /// `None` for the scheme's default.
    pub port: Option<u16>,
    /// `Basic <base64>` when the proxy URL has a user name or a password.
    pub basic: Option<String>,
}

impl SdkProxy {
    /// `scheme://host[:port]`, without the credentials.
    pub fn url(&self) -> String {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        match self.port {
            Some(p) => format!("{}://{host}:{p}", self.scheme),
            None => format!("{}://{host}", self.scheme),
        }
    }
}

impl fmt::Debug for SdkProxy {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("SdkProxy { .. }")
    }
}

// httpx2's `Proxy(url)` and the transport's SOCKS check, in the order the SDK builds its mounts.
fn sdk_proxy(url: &str) -> Result<SdkProxy, ProxyError> {
    let u = httpx_url(url)?;
    if !matches!(u.scheme.as_str(), "http" | "https" | "socks5" | "socks5h") {
        return Err(ProxyError::new(
            "ValueError",
            "Unknown scheme for proxy URL",
        ));
    }
    if u.scheme.starts_with("socks") {
        return Err(ProxyError::new(
            "ImportError",
            "Using SOCKS proxy, but the 'socksio' package is not installed. Make sure to install httpx using \
             `pip install httpx[socks]`.",
        ));
    }
    let basic = (!u.username.is_empty() || !u.password.is_empty())
        .then(|| basic_auth(format!("{}:{}", u.username, u.password).as_bytes()));
    Ok(SdkProxy {
        scheme: u.scheme,
        host: u.host,
        port: u.port,
        basic,
    })
}

struct Pattern {
    scheme: String,
    host: String,
    port: Option<u16>,
    network: Option<(IpAddr, u8)>,
}

impl Pattern {
    fn new(pattern: &str) -> Result<Pattern, ProxyError> {
        if !pattern.is_empty() && !pattern.contains(':') {
            return Err(ProxyError::new(
                "ValueError",
                "Proxy keys should use proper URL forms rather than plain scheme strings.",
            ));
        }
        let url = httpx_url(pattern)?;
        let prefix = url.path.strip_prefix('/').unwrap_or(&url.path);
        let mut network = None;
        if !prefix.is_empty()
            && (url.host.parse::<Ipv4Addr>().is_ok() || url.host.parse::<Ipv6Addr>().is_ok())
        {
            let bad = || ProxyError::new("InvalidURL", "Invalid network");
            let host = if url.host.contains(':') {
                format!("[{}]", url.host)
            } else {
                url.host.clone()
            };
            if pattern.contains('@')
                || pattern.contains('%')
                || !prefix.bytes().all(|b| b.is_ascii_digit())
                || !pattern.ends_with(&format!("{host}/{prefix}"))
            {
                return Err(bad());
            }
            let ip: IpAddr = url.host.parse().map_err(|_| bad())?;
            let bits: u8 = prefix.parse().map_err(|_| bad())?;
            if bits > if ip.is_ipv4() { 32 } else { 128 } {
                return Err(bad());
            }
            network = Some((ip, bits));
        }
        Ok(Pattern {
            scheme: if url.scheme == "all" {
                String::new()
            } else {
                url.scheme
            },
            host: if url.host == "*" {
                String::new()
            } else {
                url.host
            },
            port: url.port,
            network,
        })
    }

    fn matches(&self, other: &HttpxUrl) -> bool {
        if !self.scheme.is_empty() && self.scheme != other.scheme {
            return false;
        }
        if let Some((net, bits)) = self.network {
            let Ok(ip) = other.host.parse::<IpAddr>() else {
                return false;
            };
            if !in_network(ip, net, bits) {
                return false;
            }
        } else if !self.host.is_empty() && !self.host_matches(&other.host) {
            return false;
        }
        self.port.is_none() || self.port == other.port
    }

    fn host_matches(&self, host: &str) -> bool {
        if let Some(domain) = self.host.strip_prefix("*.") {
            host.len() > domain.len() + 1 && host.ends_with(&format!(".{domain}"))
        } else if let Some(domain) = self.host.strip_prefix('*') {
            host == domain
                || (host.len() > domain.len() + 1 && host.ends_with(&format!(".{domain}")))
        } else {
            host == self.host
        }
    }

    fn priority(&self) -> (u8, u8, u128, i64, i64) {
        let size = match self.network {
            Some((ip, bits)) => {
                let width = if ip.is_ipv4() { 32 } else { 128 };
                1u128
                    .checked_shl(width - u32::from(bits))
                    .unwrap_or(u128::MAX)
            }
            None => 0,
        };
        (
            u8::from(self.port.is_none()),
            if self.network.is_some() {
                1
            } else if self.host.is_empty() {
                2
            } else {
                0
            },
            size,
            if self.network.is_none() {
                -(self.host.chars().count() as i64)
            } else {
                0
            },
            -(self.scheme.chars().count() as i64),
        )
    }
}

fn in_network(ip: IpAddr, net: IpAddr, bits: u8) -> bool {
    match (ip, net) {
        (IpAddr::V4(a), IpAddr::V4(n)) => {
            let mask = u32::MAX.checked_shl(32 - u32::from(bits)).unwrap_or(0);
            u32::from(a) & mask == u32::from(n) & mask
        }
        (IpAddr::V6(a), IpAddr::V6(n)) => {
            let mask = u128::MAX.checked_shl(128 - u32::from(bits)).unwrap_or(0);
            u128::from(a) & mask == u128::from(n) & mask
        }
        _ => false,
    }
}

/// The proxy the SDK's client sends a request for `url` through (`None`: direct), its mounts built as the SDK
/// builds them, so a bad proxy URL among them fails the call whatever its target.
pub fn sdk_proxy_for(
    mounts: &[(String, Option<String>)],
    url: &str,
) -> Result<Option<SdkProxy>, ProxyError> {
    let mut built = Vec::new();
    for (key, proxy) in mounts {
        built.push((key, proxy.as_deref().map(sdk_proxy).transpose()?));
    }
    let mut patterns = Vec::new();
    for (key, proxy) in built {
        patterns.push((Pattern::new(key)?, proxy));
    }
    patterns.sort_by_key(|(p, _)| p.priority());
    let target = httpx_url(url)?;
    Ok(patterns
        .into_iter()
        .find(|(p, _)| p.matches(&target))
        .and_then(|(_, proxy)| proxy))
}

/// Python's `repr()` of a string.
fn repr_str(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::from(quote);
    for c in s.chars() {
        match c {
            '\\' => out += "\\\\",
            '\t' => out += "\\t",
            '\n' => out += "\\n",
            '\r' => out += "\\r",
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || c as u32 == 0x7f => out += &format!("\\x{:02x}", c as u32),
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// Python's `repr()` of a `bytes`.
fn repr_bytes(b: &[u8]) -> String {
    let quote = if b.contains(&b'\'') && !b.contains(&b'"') {
        '"'
    } else {
        '\''
    };
    let mut out = format!("b{quote}");
    for &c in b {
        match c {
            b'\\' => out += "\\\\",
            b'\t' => out += "\\t",
            b'\n' => out += "\\n",
            b'\r' => out += "\\r",
            c if c as char == quote => {
                out.push('\\');
                out.push(quote);
            }
            0x20..=0x7e => out.push(c as char),
            c => out += &format!("\\x{c:02x}"),
        }
    }
    out.push(quote);
    out
}
