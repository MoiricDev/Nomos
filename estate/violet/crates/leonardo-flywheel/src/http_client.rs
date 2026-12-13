//! Minimal pure-std HTTP/1.1 JSON client over `std::net::TcpStream` (zero extra crates).

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::Value;

pub struct HttpResponse {
    pub status: u16,
    pub body: String,
}

pub fn http_get_json(port: u16, path: &str, timeout: Duration) -> Result<(u16, Result<Value, String>)> {
    let resp = send_request(port, "GET", path, None, timeout)?;
    let parsed = serde_json::from_str::<Value>(&resp.body).map_err(|_| resp.body.clone());
    Ok((resp.status, parsed))
}

pub fn http_post_json(
    port: u16,
    path: &str,
    payload: &Value,
    timeout: Duration,
) -> Result<(u16, Result<Value, String>)> {
    let body = serde_json::to_vec(payload)?;
    let resp = send_request(port, "POST", path, Some(&body), timeout)?;
    let parsed = serde_json::from_str::<Value>(&resp.body).map_err(|_| resp.body.clone());
    Ok((resp.status, parsed))
}

fn send_request(
    port: u16,
    method: &str,
    path: &str,
    body: Option<&[u8]>,
    timeout: Duration,
) -> Result<HttpResponse> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&addr, timeout)
        .with_context(|| format!("connecting to 127.0.0.1:{port}{path}"))?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;

    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n"
    );
    if let Some(bytes) = body {
        req.push_str("Content-Type: application/json\r\n");
        req.push_str(&format!("Content-Length: {}\r\n", bytes.len()));
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes())?;
    if let Some(bytes) = body {
        stream.write_all(bytes)?;
    }
    stream.flush()?;

    let mut raw = Vec::new();
    stream.read_to_end(&mut raw)?;

    let split = find_header_end(&raw).context("malformed HTTP response (missing CRLFCRLF)")?;
    let header_str = String::from_utf8_lossy(&raw[..split]);
    let mut lines = header_str.lines();
    let status_line = lines.next().context("empty HTTP status line")?;
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .with_context(|| format!("invalid HTTP status line: {status_line}"))?;

    let mut chunked = false;
    for line in lines {
        if let Some((k, v)) = line.split_once(':')
            && k.trim().eq_ignore_ascii_case("transfer-encoding")
            && v.to_ascii_lowercase().contains("chunked")
        {
            chunked = true;
        }
    }
    let body_raw = &raw[split + 4..];
    let body_bytes = if chunked {
        decode_chunked(body_raw)?
    } else {
        body_raw.to_vec()
    };
    Ok(HttpResponse {
        status,
        body: String::from_utf8_lossy(&body_bytes).into_owned(),
    })
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn decode_chunked(mut data: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let Some(pos) = data.windows(2).position(|w| w == b"\r\n") else {
            bail!("truncated chunked HTTP body");
        };
        let size_str = std::str::from_utf8(&data[..pos])
            .context("non-UTF8 chunk size")?
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let size = usize::from_str_radix(size_str, 16)
            .with_context(|| format!("invalid hex chunk size: {size_str}"))?;
        data = &data[pos + 2..];
        if size == 0 {
            break;
        }
        if data.len() < size + 2 {
            bail!("truncated chunk payload");
        }
        out.extend_from_slice(&data[..size]);
        data = &data[size + 2..];
    }
    Ok(out)
}
