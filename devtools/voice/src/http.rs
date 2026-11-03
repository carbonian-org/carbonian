// HTTP/1.1 to the local servers (llama-server, whisper-server) on 127.0.0.1: a request, Connection: close, the
// body back (Content-Length or chunked). Nothing else is ever asked of the network.
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

fn local(url: &str) -> Result<(SocketAddr, String), String> {
    let rest = url.strip_prefix("http://").ok_or_else(|| format!("{url}: http:// only"))?;
    let (host, path) = rest.split_once('/').map_or((rest, "/".to_string()), |(h, p)| (h, format!("/{p}")));
    let addr: SocketAddr = host.parse().map_err(|_| format!("{host}: an address and port on this machine (127.0.0.1:8091)"))?;
    if !addr.ip().is_loopback() {
        return Err(format!("{host}: only this machine"));
    }
    Ok((addr, path))
}

fn dechunk(mut b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(nl) = b.windows(2).position(|w| w == b"\r\n") {
        let n = usize::from_str_radix(String::from_utf8_lossy(&b[..nl]).trim(), 16).unwrap_or(0);
        if n == 0 || nl + 2 + n > b.len() {
            break;
        }
        out.extend_from_slice(&b[nl + 2..nl + 2 + n]);
        b = &b[(nl + 4 + n).min(b.len())..];
    }
    out
}

pub fn request(method: &str, url: &str, content_type: &str, body: &[u8], timeout: Duration) -> Result<(u16, Vec<u8>), String> {
    let (addr, path) = local(url)?;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).map_err(|e| format!("{addr}: {e}"))?;
    s.set_read_timeout(Some(timeout)).ok();
    let head = format!("{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\r\n", body.len());
    s.write_all(head.as_bytes()).and_then(|()| s.write_all(body)).map_err(|e| e.to_string())?;
    let mut all = Vec::new();
    s.read_to_end(&mut all).map_err(|e| format!("{addr}: {e}"))?;
    let split = all.windows(4).position(|w| w == b"\r\n\r\n").ok_or("no HTTP answer")?;
    let header = String::from_utf8_lossy(&all[..split]).to_lowercase();
    let status = header.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    let body = &all[split + 4..];
    Ok((status, if header.contains("transfer-encoding: chunked") { dechunk(body) } else { body.to_vec() }))
}

pub fn post_json(url: &str, v: &serde_json::Value, timeout: Duration) -> Result<serde_json::Value, String> {
    let (status, body) = request("POST", url, "application/json", v.to_string().as_bytes(), timeout)?;
    if status != 200 {
        return Err(format!("{url}: {status} {}", String::from_utf8_lossy(&body).chars().take(200).collect::<String>()));
    }
    serde_json::from_slice(&body).map_err(|e| format!("{url}: {e}"))
}

pub fn alive(url: &str) -> bool {
    request("GET", url, "text/plain", b"", Duration::from_secs(2)).is_ok_and(|(s, _)| s == 200)
}

// a multipart/form-data body: text fields and one file
pub fn multipart(fields: &[(&str, &str)], file: (&str, &str, &[u8])) -> (String, Vec<u8>) {
    let boundary = "carbonian-voice-0b5f2a7e";
    let mut b = Vec::new();
    for (k, v) in fields {
        b.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n").as_bytes());
    }
    let (name, filename, data) = file;
    b.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"; filename=\"{filename}\"\r\nContent-Type: audio/wav\r\n\r\n").as_bytes());
    b.extend_from_slice(data);
    b.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_local() {
        assert!(local("http://127.0.0.1:8091/health").is_ok());
        assert!(local("http://10.0.0.1:80/").is_err());
        assert!(local("https://127.0.0.1:1/").is_err());
        assert_eq!(dechunk(b"3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n"), b"abcde");
    }
}
