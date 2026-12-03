//! HTTPS through Windows' WinHTTP, for the fetch commands: a whole file, a range of a file's bytes and a HEAD
//! request, each following redirects (GitHub's release downloads redirect to its storage). Windows' proxy
//! settings are used; only https addresses are taken.

use std::ffi::c_void;
use std::io::{IsTerminal, Read, Write};
use std::marker::PhantomData;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use windows_sys::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3,
    WINHTTP_OPTION_SECURE_PROTOCOLS, WINHTTP_OPTION_URL, WINHTTP_QUERY_CONTENT_LENGTH,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect,
    WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpQueryOption, WinHttpReadData,
    WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption,
};

use crate::system::wide;

/// An address taken apart for WinHTTP.
#[derive(Debug, PartialEq)]
pub(crate) struct Url {
    pub(crate) host: String,
    pub(crate) port: u16,
    /// The path and query, from its first '/'.
    pub(crate) path: String,
}

/// Takes an https address apart; anything else (another scheme, a user name in it) is refused.
pub(crate) fn parse_url(url: &str) -> Result<Url> {
    let rest = url
        .get(..8)
        .filter(|s| s.eq_ignore_ascii_case("https://"))
        .map(|_| &url[8..])
        .ok_or_else(|| anyhow!("{url} is not an https address"))?;
    let rest = rest.split('#').next().unwrap_or(rest);
    let (authority, path) = match rest.find(['/', '?']) {
        Some(at) if rest[at..].starts_with('/') => (&rest[..at], rest[at..].to_string()),
        Some(at) => (&rest[..at], format!("/{}", &rest[at..])),
        None => (rest, "/".to_string()),
    };
    if authority.contains('@') {
        bail!("{url} has a user name in it");
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if !port.contains(']') => (
            host,
            port.parse::<u16>()
                .map_err(|_| anyhow!("{url} has a bad port"))?,
        ),
        _ => (authority, 443),
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if host.is_empty() || path.contains([' ', '\r', '\n']) {
        bail!("{url} is not a usable address");
    }
    Ok(Url {
        host: host.to_string(),
        port,
        path,
    })
}

/// A WinHTTP handle, closed when dropped.
struct Handle(*mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: a handle WinHTTP gave, closed once here.
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

/// What failed, with WinHTTP's reason for the last error.
fn failed(what: &str) -> anyhow::Error {
    let code = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
    let reason = match code {
        12002 => "it timed out",
        12007 => "the server's name was not found",
        12029 => "the server could not be reached",
        12030 => "the connection was dropped",
        12152 => "the server's answer was not understood",
        12157 | 12175 => "the secure connection failed",
        _ => "",
    };
    if reason.is_empty() {
        anyhow!("{what} failed (WinHTTP error {code})")
    } else {
        anyhow!("{what} failed: {reason} (WinHTTP error {code})")
    }
}

/// A WinHTTP session.
pub(crate) struct Client {
    session: Handle,
}

/// A response whose headers have come; its body is read through [`Read`].
pub(crate) struct Response<'a> {
    // Dropped in this order: the request before its connection.
    request: Handle,
    _connection: Handle,
    _client: PhantomData<&'a Client>,
    pub(crate) status: u32,
    /// Its Content-Length, where it gave one.
    pub(crate) length: Option<u64>,
    /// The address it came from, after redirects.
    pub(crate) url: String,
}

impl Client {
    /// A session that names itself `agent`.
    pub(crate) fn new(agent: &str) -> Result<Self> {
        let agent = wide(agent);
        // SAFETY: a NUL-terminated agent name; no proxy names (Windows' settings are used).
        let mut session = unsafe {
            WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                null(),
                null(),
                0,
            )
        };
        if session.is_null() {
            // Before Windows 8.1 there is no automatic proxy type.
            // SAFETY: as above.
            session = unsafe {
                WinHttpOpen(
                    agent.as_ptr(),
                    WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                    null(),
                    null(),
                    0,
                )
            };
        }
        if session.is_null() {
            return Err(failed("Starting WinHTTP"));
        }
        let session = Handle(session);
        // TLS 1.2 and 1.3 where Windows has 1.3, else 1.2 (the script added TLS 1.2 to .NET's protocols).
        for protocols in [
            WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3,
            WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2,
        ] {
            // SAFETY: the open session and a u32 option value of its size.
            let ok = unsafe {
                WinHttpSetOption(
                    session.0,
                    WINHTTP_OPTION_SECURE_PROTOCOLS,
                    (&raw const protocols).cast(),
                    4,
                )
            };
            if ok != 0 {
                break;
            }
        }
        Ok(Self { session })
    }

    /// Sends `method` for `url` (bytes `first..=last` of it where `range` is given) and waits for the
    /// response's headers.
    pub(crate) fn send(
        &self,
        method: &str,
        url: &str,
        range: Option<(u64, u64)>,
    ) -> Result<Response<'_>> {
        let parsed = parse_url(url)?;
        let host = wide(&parsed.host);
        // SAFETY: the open session and a NUL-terminated host name.
        let connection =
            Handle(unsafe { WinHttpConnect(self.session.0, host.as_ptr(), parsed.port, 0) });
        if connection.0.is_null() {
            return Err(failed(&format!("Connecting to {}", parsed.host)));
        }
        let (verb, path) = (wide(method), wide(&parsed.path));
        // SAFETY: the open connection and NUL-terminated strings; HTTP/1.1, no referrer, any type accepted.
        let request = Handle(unsafe {
            WinHttpOpenRequest(
                connection.0,
                verb.as_ptr(),
                path.as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE,
            )
        });
        if request.0.is_null() {
            return Err(failed(&format!("Asking for {url}")));
        }
        let headers = range.map(|(first, last)| wide(format!("Range: bytes={first}-{last}")));
        let (header_ptr, header_len) = match &headers {
            Some(h) => (h.as_ptr(), (h.len() - 1) as u32),
            None => (null(), 0),
        };
        // SAFETY: the open request; the headers (or none) live through the call; no body is sent.
        if unsafe { WinHttpSendRequest(request.0, header_ptr, header_len, null(), 0, 0, 0) } == 0 {
            return Err(failed(&format!("Asking for {url}")));
        }
        // SAFETY: the request sent above.
        if unsafe { WinHttpReceiveResponse(request.0, null_mut()) } == 0 {
            return Err(failed(&format!("Getting {url}")));
        }
        let mut status = 0u32;
        let mut size = 4u32;
        // SAFETY: the request whose response came, a u32 to fill and its size.
        let ok = unsafe {
            WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&raw mut status).cast(),
                &mut size,
                null_mut(),
            )
        };
        if ok == 0 {
            return Err(failed(&format!("Reading the answer for {url}")));
        }
        let length = query_text(|buf, len| {
            // SAFETY: as above, with a buffer of `len` bytes (or none, to learn the length).
            unsafe {
                WinHttpQueryHeaders(
                    request.0,
                    WINHTTP_QUERY_CONTENT_LENGTH,
                    null(),
                    buf,
                    len,
                    null_mut(),
                )
            }
        })
        .and_then(|text| text.trim().parse().ok());
        let final_url = query_text(|buf, len| {
            // SAFETY: as above.
            unsafe { WinHttpQueryOption(request.0, WINHTTP_OPTION_URL, buf, len) }
        })
        .unwrap_or_else(|| url.to_string());
        Ok(Response {
            request,
            _connection: connection,
            _client: PhantomData,
            status,
            length,
            url: final_url,
        })
    }

    /// The address `url` ends up at after redirects, and its length (the script's HEAD request).
    pub(crate) fn head(&self, url: &str) -> Result<(String, u64)> {
        let response = self.send("HEAD", url, None)?;
        if !(200..300).contains(&response.status) {
            bail!("the server answered {} for {url}", response.status);
        }
        let length = response
            .length
            .with_context(|| format!("the server gave no length for {url}"))?;
        Ok((response.url, length))
    }

    /// Bytes `first..=last` of `url`; the server must give a part (206), not the whole file.
    pub(crate) fn range(&self, url: &str, first: u64, last: u64) -> Result<Vec<u8>> {
        let response = self.send("GET", url, Some((first, last)))?;
        if response.status != 206 {
            bail!("the server does not give parts of the file");
        }
        let want = last - first + 1;
        let mut bytes = Vec::with_capacity(usize::try_from(want.min(64 << 20))?);
        response
            .take(want)
            .read_to_end(&mut bytes)
            .with_context(|| format!("reading {url}"))?;
        Ok(bytes)
    }

    /// Downloads `url` into the file `to` (created or replaced), with a progress line where the error output
    /// is a console; the bytes written. A status other than 2xx fails it, as curl's --fail did.
    pub(crate) fn download(&self, url: &str, to: &Path) -> Result<u64> {
        let mut response = self.send("GET", url, None)?;
        if !(200..300).contains(&response.status) {
            bail!("the server answered {}", response.status);
        }
        let total = response.length;
        let mut file = std::fs::File::create(to)
            .with_context(|| format!("could not write {}", to.display()))?;
        let mut progress = Progress::new(total);
        let mut buf = vec![0u8; 1 << 20];
        let mut done = 0u64;
        loop {
            let n = response
                .read(&mut buf)
                .with_context(|| format!("reading {url}"))?;
            if n == 0 {
                break;
            }
            file.write_all(&buf[..n])
                .with_context(|| format!("could not write {}", to.display()))?;
            done += n as u64;
            progress.show(done);
        }
        progress.end();
        file.sync_all()?;
        if let Some(total) = total
            && done != total
        {
            bail!("the download stopped at {done} of {total} bytes");
        }
        Ok(done)
    }
}

/// A WinHTTP text value (a header or an option): asked for once to learn its length, then read.
fn query_text(mut query: impl FnMut(*mut c_void, *mut u32) -> i32) -> Option<String> {
    let mut len = 0u32;
    query(null_mut(), &mut len);
    if len == 0 {
        return None;
    }
    let mut buf = vec![0u16; (len as usize).div_ceil(2) + 1];
    let mut size = (buf.len() * 2) as u32;
    if query(buf.as_mut_ptr().cast(), &mut size) == 0 {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..end]))
}

impl Read for Response<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let len = buf.len().min(u32::MAX as usize) as u32;
        let mut read = 0u32;
        // SAFETY: the request whose response came, and a buffer writable for `len` bytes.
        if unsafe { WinHttpReadData(self.request.0, buf.as_mut_ptr().cast(), len, &mut read) } == 0
        {
            return Err(std::io::Error::last_os_error());
        }
        Ok(read as usize)
    }
}

/// A download's progress on the error output (where curl's progress bar went), where that is a console.
struct Progress {
    total: Option<u64>,
    shown: Option<Instant>,
    enabled: bool,
}

impl Progress {
    fn new(total: Option<u64>) -> Self {
        Self {
            total,
            shown: None,
            enabled: std::io::stderr().is_terminal(),
        }
    }

    fn show(&mut self, done: u64) {
        if !self.enabled
            || self
                .shown
                .is_some_and(|t| t.elapsed() < Duration::from_millis(250))
        {
            return;
        }
        self.shown = Some(Instant::now());
        let mb = |n: u64| n as f64 / (1u64 << 20) as f64;
        let text = match self.total {
            Some(total) if total > 0 => {
                format!(
                    "{:5.1}%  {:.1} of {:.1} MB",
                    done as f64 * 100.0 / total as f64,
                    mb(done),
                    mb(total)
                )
            }
            _ => format!("{:.1} MB", mb(done)),
        };
        eprint!("\r    {text}   ");
    }

    fn end(&self) {
        if self.enabled && self.shown.is_some() {
            eprint!("\r{:60}\r", "");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        let u = parse_url("https://raw.githubusercontent.com/NVIDIA/DLSS/v310.9.16/LICENSE.txt")
            .unwrap();
        assert_eq!(
            u,
            Url {
                host: "raw.githubusercontent.com".into(),
                port: 443,
                path: "/NVIDIA/DLSS/v310.9.16/LICENSE.txt".into()
            }
        );
        let u = parse_url("HTTPS://example.com:8443?x=1#frag").unwrap();
        assert_eq!(
            u,
            Url {
                host: "example.com".into(),
                port: 8443,
                path: "/?x=1".into()
            }
        );
        let u = parse_url("https://[::1]:444/a").unwrap();
        assert_eq!((u.host.as_str(), u.port), ("::1", 444));
        assert_eq!(parse_url("https://example.com").unwrap().path, "/");
        for bad in [
            "http://example.com/",
            "ftp://x/",
            "https://user@example.com/",
            "https://example.com:99999/",
            "https:///x",
            "example.com",
        ] {
            assert!(parse_url(bad).is_err(), "{bad}");
        }
    }
}
