use crate::queue::{Answer, Job, Shared, err};
use std::{
    fs::File,
    io::{self, Read, Write},
    net::{TcpListener, TcpStream, UdpSocket},
    os::windows::fs::{FileExt, OpenOptionsExt},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

static SERVER: Mutex<Option<Arc<Session>>> = Mutex::new(None);

#[tauri::command]
pub fn share_qr(url: String) -> Answer<String> {
    let code = qrcode::QrCode::new(url.as_bytes()).map_err(err)?;
    Ok(code.render::<qrcode::render::svg::Color>().build())
}

#[test]
fn renders_share_link_as_svg() {
    let svg = share_qr("http://192.168.1.2:4567/abc/".into()).unwrap();
    assert!(svg.contains("<svg ") && svg.contains("<path "));
    assert!(share_qr("x".repeat(5000)).is_err());
}

struct Session {
    url: String,
    prefix: String,
    lan: bool,
    files: Vec<(String, File)>,
    pending: Mutex<Vec<String>>,
    stopped: AtomicBool,
}

#[derive(serde::Serialize)]
pub struct Status {
    url: String,
    lan: bool,
    files: Vec<String>,
    pending: Vec<String>,
}

#[tauri::command]
pub fn server(
    q: tauri::State<Shared>,
    op: String,
    lan: Option<bool>,
    files: Option<Vec<PathBuf>>,
    source: Option<String>,
) -> Answer<Option<Status>> {
    let mut server = SERVER.lock().unwrap();
    match op.as_str() {
        "start" if server.is_none() => {
            *server = Some(Session::start(
                lan.unwrap_or(false),
                files.unwrap_or_default(),
            )?)
        }
        "stop" => {
            if let Some(s) = server.take() {
                s.stopped.store(true, Ordering::Release)
            }
        }
        "approve" | "reject" => {
            let s = server.as_ref().ok_or("Server stopped")?;
            let mut pending = s.pending.lock().unwrap();
            let source = source.ok_or("Missing URL")?;
            let i = pending
                .iter()
                .position(|url| url == &source)
                .ok_or("Request expired")?;
            if op == "approve" {
                let mut state = q.lock().unwrap();
                let job = Job {
                    source,
                    dir: state.dir.clone(),
                    mode: state.prefs.mode.clone(),
                    limit: state.prefs.limit,
                    ..Job::default()
                };
                state.add_batch(vec![job])?;
            }
            pending.remove(i);
        }
        "status" => (),
        _ => return Err("Invalid server operation".into()),
    }
    Ok(server.as_ref().map(|s| Status {
        url: s.url.clone(),
        lan: s.lan,
        files: s.files.iter().map(|(n, _)| n.clone()).collect(),
        pending: s.pending.lock().unwrap().clone(),
    }))
}

impl Session {
    fn start(lan: bool, paths: Vec<PathBuf>) -> Answer<Arc<Self>> {
        let mut files = Vec::new();
        for p in paths {
            if !p.is_absolute() || !p.is_file() {
                return Err("Select regular files".into());
            }
            // Keep the exact selected object open; HTTP never supplies a filesystem path.
            let file = File::options()
                .read(true)
                .share_mode(1)
                .open(&p)
                .map_err(err)?;
            files.push((
                p.file_name()
                    .ok_or("Missing file name")?
                    .to_string_lossy()
                    .into_owned(),
                file,
            ));
        }
        let mut secret = [0u8; 24];
        getrandom::fill(&mut secret).map_err(err)?;
        let prefix = format!("/{}/", hex::encode(secret));
        let host = if lan {
            // Route lookup only, no packet is sent to the documentation address.
            let sock = UdpSocket::bind("0.0.0.0:0").map_err(err)?;
            sock.connect("192.0.2.1:80").map_err(err)?;
            sock.local_addr().map_err(err)?.ip().to_string()
        } else {
            "127.0.0.1".to_owned()
        };
        let listener = TcpListener::bind((host.as_str(), 0)).map_err(err)?;
        listener.set_nonblocking(true).map_err(err)?;
        let url = format!("http://{}{prefix}", listener.local_addr().map_err(err)?);
        let session = Arc::new(Self {
            url,
            prefix,
            lan,
            files,
            pending: Mutex::default(),
            stopped: AtomicBool::new(false),
        });
        let s = session.clone();
        thread::spawn(move || {
            while !s.stopped.load(Ordering::Acquire) {
                if let Ok((mut conn, _)) = listener.accept() {
                    if Arc::strong_count(&s) >= 10 {
                        continue;
                    }
                    let task = s.clone();
                    thread::spawn(move || {
                        let _ = task.handle(&mut conn);
                    });
                } else {
                    thread::sleep(Duration::from_millis(35))
                }
            }
        });
        Ok(session)
    }
    fn handle(&self, c: &mut TcpStream) -> io::Result<()> {
        c.set_nonblocking(false)?;
        c.set_read_timeout(Some(Duration::from_secs(5)))?;
        c.set_write_timeout(Some(Duration::from_secs(10)))?;
        let mut buf = [0; 16384];
        let mut n = 0;
        let start = Instant::now();
        while n < buf.len()
            && start.elapsed() < Duration::from_secs(8)
            && !self.stopped.load(Ordering::Acquire)
        {
            let read = c.read(&mut buf[n..])?;
            if read == 0 {
                break;
            }
            n += read;
            let mut headers = [httparse::EMPTY_HEADER; 64];
            let mut req = httparse::Request::new(&mut headers);
            let head = match req.parse(&buf[..n]) {
                Ok(httparse::Status::Complete(i)) => i,
                Ok(httparse::Status::Partial) => continue,
                Err(_) => break,
            };
            let Some(path) = req.path.unwrap_or("").strip_prefix(&self.prefix) else {
                return page(c, "404 Not Found", "Not found");
            };
            let header = |key: &str| {
                req.headers
                    .iter()
                    .find(|h| h.name.eq_ignore_ascii_case(key))
                    .and_then(|h| std::str::from_utf8(h.value).ok())
            };
            match (req.method, path) {
                (Some("GET"), "") => {
                    let mut body = String::from(
                        r#"<meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>S Download Manager</title><style>body{font:16px/1.6 system-ui;color:#134e4a;background:#f0fdfa;max-width:40rem;margin:8vh auto;padding:1rem}input,button,a{display:block;font:inherit;padding:.65rem 1rem;border:1px solid #9acdc6;border-radius:.6rem;margin:.6rem 0;background:white;color:inherit;overflow-wrap:anywhere}input{width:100%;box-sizing:border-box}button{background:#0f766e;color:white;cursor:pointer}</style><h1>S Download Manager</h1><form method="post"><label>Send a download for approval<input type="url" name="url" required placeholder="https://…" maxlength="4096"></label><button>Send request</button></form>"#,
                    );
                    for (i, (name, _)) in self.files.iter().enumerate() {
                        body.push_str(&format!(
                            "<a href=\"{i}\">{}</a>",
                            name.replace('&', "&amp;")
                                .replace('<', "&lt;")
                                .replace('>', "&gt;")
                        ));
                    }
                    return page(c, "200 OK", &body);
                }
                (Some("POST"), "") => {
                    let Some(len) = header("content-length")
                        .and_then(|h| h.parse::<usize>().ok())
                        .filter(|len| *len <= buf.len() - head)
                    else {
                        break;
                    };
                    if n < head + len {
                        continue;
                    }
                    let Some((_, value)) = url::form_urlencoded::parse(&buf[head..head + len])
                        .find(|(k, _)| k == "url")
                    else {
                        break;
                    };
                    let Ok(url) = url::Url::parse(value.trim()) else {
                        break;
                    };
                    if !matches!(url.scheme(), "http" | "https")
                        || !url.username().is_empty()
                        || url.password().is_some()
                        || url.as_str().len() > 4096
                    {
                        break;
                    }
                    let mut pending = self.pending.lock().unwrap();
                    if pending.len() >= 32 {
                        drop(pending);
                        return page(c, "429 Too Many Requests", "Inbox full");
                    }
                    if !pending.iter().any(|u| u == url.as_str()) {
                        pending.push(url.into())
                    }
                    drop(pending);
                    return page(
                        c,
                        "202 Accepted",
                        "Waiting for approval in S Download Manager. <a href=\"./\">Back</a>",
                    );
                }
                (Some("GET" | "HEAD"), _) => {
                    let Some((name, file)) =
                        path.parse::<usize>().ok().and_then(|i| self.files.get(i))
                    else {
                        return page(c, "404 Not Found", "Not found");
                    };
                    let size = file.metadata()?.len();
                    let (status, mut offset, end, range) = if let Some(r) = header("range") {
                        let Some((a, b)) = byte_range(r, size) else {
                            return write!(
                                c,
                                "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{size}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            );
                        };
                        (
                            "206 Partial Content",
                            a,
                            b + 1,
                            format!("Content-Range: bytes {a}-{b}/{size}\r\n"),
                        )
                    } else {
                        ("200 OK", 0, size, String::new())
                    };
                    let escaped = url::form_urlencoded::byte_serialize(name.as_bytes())
                        .collect::<String>()
                        .replace('+', "%20");
                    write!(
                        c,
                        "HTTP/1.1 {status}\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment; filename*=UTF-8''{escaped}\r\nCache-Control: no-store\r\nAccept-Ranges: bytes\r\n{range}Content-Length: {}\r\nConnection: close\r\n\r\n",
                        end - offset
                    )?;
                    if req.method == Some("HEAD") {
                        return Ok(());
                    }
                    let mut chunk = vec![0; 128 * 1024];
                    while offset < end && !self.stopped.load(Ordering::Acquire) {
                        let count = (end - offset).min(chunk.len() as u64) as usize;
                        let n = file.seek_read(&mut chunk[..count], offset)?;
                        if n == 0 {
                            break;
                        }
                        c.write_all(&chunk[..n])?;
                        offset += n as u64
                    }
                    return Ok(());
                }
                _ => break,
            }
        }
        page(c, "400 Bad Request", "Expected an HTTP(S) download URL")
    }
}
fn byte_range(header: &str, size: u64) -> Option<(u64, u64)> {
    let (start, end) = header.strip_prefix("bytes=")?.split_once('-')?;
    let last = size.checked_sub(1)?;
    let (a, b) = if start.is_empty() {
        (size.saturating_sub(end.parse().ok()?), last)
    } else {
        (
            start.parse().ok()?,
            if end.is_empty() {
                last
            } else {
                last.min(end.parse().ok()?)
            },
        )
    };
    (a <= b).then_some((a, b))
}
fn page(c: &mut TcpStream, status: &str, body: &str) -> io::Result<()> {
    write!(
        c,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'; form-action 'self'\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_sharing() {
        let path = std::env::current_dir().unwrap().join("Cargo.toml");
        let s = Session::start(false, vec![path]).unwrap();
        let send = |req: String| {
            let url = url::Url::parse(&s.url).unwrap();
            assert_eq!(url.host_str(), Some("127.0.0.1"));
            let mut stream = TcpStream::connect(("127.0.0.1", url.port().unwrap())).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            stream.write_all(req.as_bytes()).unwrap();
            let mut result = String::new();
            stream.read_to_string(&mut result).unwrap();
            result
        };
        assert!(send("GET / HTTP/1.1\r\n\r\n".into()).starts_with("HTTP/1.1 404"));
        assert!(
            send(format!("GET {}../Cargo.toml HTTP/1.1\r\n\r\n", s.prefix))
                .starts_with("HTTP/1.1 404")
        );
        let response = send(format!(
            "GET {}0 HTTP/1.1\r\nRange: bytes=0-3\r\n\r\n",
            s.prefix
        ));
        assert!(response.starts_with("HTTP/1.1 206"));
        assert!(response.ends_with("[pac"));
        for (body, code) in [
            ("url=file:///C:/private", "400"),
            ("url=https://example.org/a", "202"),
        ] {
            assert!(
                send(format!(
                    "POST {} HTTP/1.1\r\nContent-Length: {}\r\n\r\n{body}",
                    s.prefix,
                    body.len()
                ))
                .starts_with(&format!("HTTP/1.1 {code}"))
            );
        }
        assert_eq!(*s.pending.lock().unwrap(), ["https://example.org/a"]);
        s.stopped.store(true, Ordering::Release);
    }
}
