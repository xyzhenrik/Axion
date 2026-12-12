//! A tiny local HTTP server for the tests (no third-party sites): routes by a closure, range
//! requests, redirects, and bodies cut short to break a download off.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub struct Req {
    pub path: String,
    /// Lower-cased names.
    pub headers: HashMap<String, String>,
}

impl Req {
    pub fn header(&self, name: &str) -> &str {
        self.headers.get(name).map_or("", String::as_str)
    }

    /// `(first, last)` of a `Range: bytes=a-b` header.
    pub fn range(&self) -> Option<(u64, Option<u64>)> {
        let value = self.header("range").strip_prefix("bytes=")?;
        let (a, b) = value.split_once('-')?;
        Some((a.parse().ok()?, b.parse().ok()))
    }
}

pub struct Resp {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Promise the whole body but send only this many bytes, then close.
    pub cut_after: Option<usize>,
}

impl Resp {
    pub fn ok(body: Vec<u8>, content_type: &str) -> Self {
        Self {
            status: 200,
            headers: vec![("Content-Type".into(), content_type.into())],
            body,
            cut_after: None,
        }
    }

    pub fn text(body: &str, content_type: &str) -> Self {
        Self::ok(body.as_bytes().to_vec(), content_type)
    }

    pub fn status(status: u16) -> Self {
        Self { status, headers: Vec::new(), body: Vec::new(), cut_after: None }
    }

    pub fn redirect(to: &str) -> Self {
        let mut r = Self::status(302);
        r.headers.push(("Location".into(), to.into()));
        r
    }

    /// The file, or the part of it a `Range` header asks for (206).
    pub fn file(req: &Req, body: &[u8], content_type: &str) -> Self {
        match req.range() {
            Some((from, to)) if (from as usize) < body.len() => {
                let last = to.map_or(body.len() - 1, |t| (t as usize).min(body.len() - 1));
                let mut r = Self::ok(body[from as usize..=last].to_vec(), content_type);
                r.status = 206;
                r.headers.push(("Content-Range".into(), format!("bytes {from}-{last}/{}", body.len())));
                r
            }
            Some(_) => {
                let mut r = Self::status(416);
                r.headers.push(("Content-Range".into(), format!("bytes */{}", body.len())));
                r
            }
            None => Self::ok(body.to_vec(), content_type),
        }
    }
}

pub struct Server {
    pub base: String,
    stop: Arc<AtomicBool>,
    addr: std::net::SocketAddr,
    /// Every request path (with its query), in order.
    pub log: Arc<Mutex<Vec<String>>>,
}

impl Server {
    pub fn start(handler: impl Fn(&Req) -> Resp + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind a local port");
        let addr = listener.local_addr().expect("the local address");
        let stop = Arc::new(AtomicBool::new(false));
        let log: Arc<Mutex<Vec<String>>> = Arc::default();
        let handler = Arc::new(handler);
        let (stop2, log2) = (Arc::clone(&stop), Arc::clone(&log));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if stop2.load(Ordering::Relaxed) {
                    return;
                }
                let Ok(stream) = stream else { continue };
                let (handler, log) = (Arc::clone(&handler), Arc::clone(&log2));
                std::thread::spawn(move || serve(stream, &*handler, &log));
            }
        });
        Self { base: format!("http://{addr}"), stop, addr, log }
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    /// How many requests started with `prefix`.
    pub fn hits(&self, prefix: &str) -> usize {
        self.log.lock().expect("the log").iter().filter(|p| p.starts_with(prefix)).count()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Wakes the accept loop so it ends.
        let _ = TcpStream::connect(self.addr);
    }
}

fn serve(stream: TcpStream, handler: &(dyn Fn(&Req) -> Resp + Send + Sync), log: &Mutex<Vec<String>>) {
    let Ok(read) = stream.try_clone() else { return };
    let mut reader = BufReader::new(read);
    let mut first = String::new();
    if reader.read_line(&mut first).unwrap_or(0) == 0 {
        return;
    }
    let path = first.split_whitespace().nth(1).unwrap_or("/").to_owned();
    let mut headers = HashMap::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
        }
    }
    log.lock().expect("the log").push(path.clone());
    let response = handler(&Req { path, headers });
    let mut out = stream;
    let reason = match response.status {
        200 => "OK",
        206 => "Partial Content",
        302 => "Found",
        _ => "Status",
    };
    let mut head = format!("HTTP/1.1 {} {reason}\r\nConnection: close\r\n", response.status);
    for (k, v) in &response.headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str(&format!("Content-Length: {}\r\n\r\n", response.body.len()));
    let _ = out.write_all(head.as_bytes());
    let body = match response.cut_after {
        Some(n) => &response.body[..n.min(response.body.len())],
        None => &response.body[..],
    };
    let _ = out.write_all(body);
    let _ = out.flush();
}
