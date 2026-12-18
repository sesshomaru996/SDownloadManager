use crate::queue::*;
use std::os::windows::{
    ffi::OsStrExt,
    io::{AsRawHandle, FromRawHandle, OwnedHandle},
};
use windows_sys::Win32::{Storage::FileSystem::MoveFileW, System::JobObjects::*};

fn guard(child: &std::process::Child) -> std::io::Result<OwnedHandle> {
    // Kill transfer helpers when the desktop process exits, including abnormal exits.
    unsafe {
        let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if handle.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        let owned = OwnedHandle::from_raw_handle(handle);
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            handle,
            JobObjectExtendedLimitInformation,
            (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            size_of_val(&info) as u32,
        ) == 0
            || AssignProcessToJobObject(handle, child.as_raw_handle()) == 0
        {
            return Err(std::io::Error::last_os_error());
        }
        Ok(owned)
    }
}
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, Read, Seek, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
#[derive(Debug)]
pub enum Failure {
    Retry(String),
    Stop(String),
}
impl From<String> for Failure {
    fn from(s: String) -> Self {
        Self::Stop(s)
    }
}
impl From<&str> for Failure {
    fn from(s: &str) -> Self {
        Self::Stop(s.into())
    }
}
type Transfer = Result<(), Failure>;
fn request_error(e: ureq::Error) -> Failure {
    match e {
        ureq::Error::StatusCode(408 | 425 | 429 | 500 | 502 | 503 | 504)
        | ureq::Error::Io(_)
        | ureq::Error::Timeout(_)
        | ureq::Error::ConnectionFailed
        | ureq::Error::HostNotFound => Failure::Retry(err(e)),
        _ => Failure::Stop(err(e)),
    }
}
pub fn command(name: &str) -> Command {
    let local = std::env::current_exe()
        .unwrap()
        .with_file_name(format!("{name}.exe"));
    let mut cmd = if local.is_file() {
        Command::new(local)
    } else {
        Command::new(name)
    };
    cmd.creation_flags(0x08000000);
    cmd
}
pub fn remote(s: &str) -> Answer<()> {
    let (host, _) = s.split_once(':').ok_or("Cần remote:path của rclone")?;
    if host.len() < 2
        || !host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
        || host.starts_with('-')
    {
        return Err("Tên remote không hợp lệ".into());
    }
    Ok(())
}
fn update(q: &Shared, id: u64, f: impl FnOnce(&mut Job)) -> Answer<()> {
    let mut s = q.lock().unwrap();
    let j = s.jobs.iter_mut().find(|j| j.id == id).ok_or("Removed")?;
    if !matches!(j.status.as_str(), "running" | "finishing") {
        return Err("Paused".into());
    }
    let http = j.mode == "http";
    let before = if http { j.received } else { j.bytes };
    f(j);
    let after = if http { j.received } else { j.bytes };
    s.record_traffic(http, after.saturating_sub(before));
    Ok(())
}
struct Meter {
    time: Instant,
    bytes: u64,
}
impl Meter {
    fn tick(&mut self, q: &Shared, id: u64, n: u64) -> Answer<()> {
        let t = self.time.elapsed().as_secs_f64();
        update(q, id, |j| {
            j.bytes = n;
            if t > 0.4 {
                j.speed = (n.saturating_sub(self.bytes) as f64 / t) as u64;
                j.peak_speed = j.peak_speed.max(j.speed);
                self.bytes = n;
                self.time = Instant::now()
            }
        })
    }
}
// Serialize only the rate reservations, never disk/network I/O or the wait.
fn pace(q: &Shared, j: &Job, size: usize, index: usize) -> Answer<()> {
    let now = Instant::now();
    let cost = |rate: u32| Duration::from_secs_f64(size as f64 / (rate as f64 * 1024.));
    let until = {
        let mut state = q.lock().unwrap();
        let mut ready = now;
        if j.limit > 0 {
            let item = state
                .jobs
                .iter_mut()
                .find(|x| x.id == j.id)
                .ok_or("Removed")?;
            ready = item.rate_ready.unwrap_or(now).max(now) + cost(j.limit);
            item.rate_ready = Some(ready);
        }
        let budget = state.http_budget();
        if budget > 0 {
            let deadline = state.http_ready.unwrap_or(now).max(now) + cost(budget);
            state.http_ready = Some(deadline);
            deadline.max(ready)
        } else {
            ready
        }
    };
    let mut remaining = until.saturating_duration_since(Instant::now());
    let throttled = remaining > Duration::from_millis(15);
    if throttled {
        update(q, j.id, |item| {
            item.blocks[index].stage = "throttled".into();
            item.stage = "throttled".into()
        })?;
    }
    while !remaining.is_zero() {
        thread::sleep(remaining.min(Duration::from_millis(100)));
        update(q, j.id, |_| {})?;
        remaining = until.saturating_duration_since(Instant::now());
    }
    if throttled {
        update(q, j.id, |item| {
            item.blocks[index].stage = "downloading".into();
            item.stage = "downloading".into()
        })?;
    }
    Ok(())
}
fn proxy_plan(j: &Job) -> Vec<&str> {
    let mut list = j
        .proxy
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    if list.is_empty() {
        return vec![""];
    }
    match j.proxy_mode.as_str() {
        "backup" => list.insert(0, "direct"),
        "available" => list.push("direct"),
        "rotate" => {
            let i = (j.id as usize - 1) % list.len();
            list.rotate_left(i)
        }
        _ => {}
    }
    list
}
fn http(q: &Shared, j: &Job, part: &Path, url: &str, proxy: &str, retry: bool) -> Transfer {
    if !matches!(
        url::Url::parse(url).map_err(err)?.scheme(),
        "http" | "https"
    ) {
        return Err("HTTP(S) only".into());
    }
    let mut cfg = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(12)))
        .timeout_recv_response(Some(Duration::from_secs(25)))
        .timeout_per_read(Some(Duration::from_secs(15)));
    if proxy == "direct" {
        cfg = cfg.proxy(None)
    } else if !proxy.is_empty() {
        cfg = cfg.proxy(Some(ureq::Proxy::new(proxy).map_err(err)?))
    }
    if !j.headers.is_empty() {
        cfg = cfg.max_redirects(0)
    }
    let agent: ureq::Agent = cfg.build().into();
    let mut req = agent.get(url).header("Accept-Encoding", "identity");
    let headers = if url == j.source { &j.headers[..] } else { "" };
    for h in headers.lines().filter(|s| !s.trim().is_empty()) {
        let (k, v) = h.split_once(':').ok_or("Header: Value")?;
        if matches!(
            k.trim().to_ascii_lowercase().as_str(),
            "range"
                | "if-range"
                | "content-length"
                | "host"
                | "transfer-encoding"
                | "accept-encoding"
        ) {
            return Err(format!("Reserved: {k}").into());
        }
        req = req.header(k.trim(), v.trim())
    }
    let offset = if !retry && !j.validator.is_empty() && url == j.source {
        part.metadata()
            .ok()
            .map(|m| m.len())
            .filter(|n| j.total == 0 || *n < j.total)
            .unwrap_or(0)
    } else {
        0
    };
    if offset > 0 {
        req = req
            .header("Range", format!("bytes={offset}-"))
            .header("If-Range", &j.validator)
    }
    let res = req.call().map_err(request_error)?;
    let header = |k: &str| {
        res.headers()
            .get(k)
            .and_then(|x| x.to_str().ok())
            .unwrap_or("")
    };
    let validator = if header("etag").starts_with('"') {
        header("etag")
    } else {
        header("last-modified")
    }
    .to_owned();
    let len = header("content-length").parse::<u64>().ok();
    let (start, total) = match res.status().as_u16() {
        200 => (0, len),
        206 if offset > 0 && validator == j.validator => {
            let range = header("content-range")
                .strip_prefix(&format!("bytes {offset}-"))
                .ok_or("Invalid Content-Range")?;
            let (last, size) = range.split_once('/').ok_or("Missing size")?;
            let size = size.parse::<u64>().map_err(err)?;
            if offset >= size
                || last.parse::<u64>().map_err(err)? != size - 1
                || len.is_some_and(|n| n != size - offset)
                || (j.total != 0 && size != j.total)
            {
                return Err("Invalid resume range".into());
            }
            (offset, Some(size))
        }
        code => return Err(format!("HTTP {code}").into()),
    };

    let file = if start > 0 {
        File::options().write(true).open(part)
    } else {
        File::create(part)
    }
    .map_err(err)?;
    let ceiling = if j.adaptive && j.retries == 0 {
        q.lock().unwrap().prefs.connections
    } else {
        1
    };
    let end = total.unwrap_or(0);
    if end < start {
        return Err("Invalid range size".into());
    }
    let note = if j.adaptive && j.retries > 0 {
        "retry"
    } else if ceiling == 1 {
        "single"
    } else if end - start < 2 * 1024 * 1024 {
        "size"
    } else if !validator.starts_with('"')
        || !headers.is_empty()
        || header("accept-ranges") == "none"
        || !matches!(header("content-encoding"), "" | "identity")
    {
        "unsupported"
    } else {
        ""
    };
    let split = note.is_empty();
    let saved = if url == j.source {
        validator.clone()
    } else {
        String::new()
    };
    update(q, j.id, |item| {
        // A sparse partial file is not a resumable prefix until workers have joined.
        item.validator = if split { String::new() } else { saved.clone() };
        item.blocks = vec![Block {
            start,
            end,
            stage: "downloading".into(),
            ..Default::default()
        }];
        item.ceiling = ceiling;
        item.split_note = note.into();
        item.total = end;
        item.bytes = start;
        item.offset = start;
        item.connections = 1;
        item.received = 0;
        item.written = 0;
        item.stage = "downloading".into();
    })?;
    q.lock().unwrap().save()?;
    let reader = res.into_body().into_reader();
    let result = if !split {
        read_block(q, j, part, 0, start, reader)
    } else {
        thread::scope(|scope| -> Transfer {
            let mut workers = vec![scope.spawn(move || read_block(q, j, part, 0, start, reader))];
            for index in 1..usize::from(ceiling) {
                thread::sleep(Duration::from_millis(120));
                let mut candidate = None;
                update(q, j.id, |item| {
                    if item.blocks.iter().any(|b| b.stage == "error") {
                        return;
                    }
                    candidate = item
                        .blocks
                        .iter()
                        .enumerate()
                        .map(|(i, b)| (b.end - b.start - b.received, i, b.end))
                        .filter(|(left, _, _)| *left >= 2 * 1024 * 1024)
                        .max();
                    if let Some((left, _, end)) = candidate {
                        item.blocks.push(Block {
                            start: end - left / 2,
                            end,
                            stage: "connecting".into(),
                            ..Default::default()
                        });
                    }
                })?;
                let Some((left, parent, end)) = candidate else {
                    break;
                };
                let from = end - left / 2;
                let range = format!("{from}-{}", end - 1);
                let response = agent
                    .get(url)
                    .header("Accept-Encoding", "identity")
                    .header("Range", format!("bytes={range}"))
                    .header("If-Range", &validator)
                    .config()
                    .timeout_recv_response(Some(Duration::from_secs(4)))
                    .build()
                    .call();
                let valid = response.ok().filter(|r| {
                    r.status() == 206
                        && r.headers()
                            .get("etag")
                            .is_some_and(|v| v == validator.as_str())
                        && r.headers().get("content-range").is_some_and(|v| {
                            v == format!("bytes {range}/{}", total.unwrap()).as_str()
                        })
                        && r.headers()
                            .get("content-encoding")
                            .is_none_or(|v| v == "identity")
                });
                let mut accepted = false;
                update(q, j.id, |item| {
                    let b = &mut item.blocks[parent];
                    if valid.is_some() && b.stage != "error" && b.start + b.received < from {
                        b.end = from;
                        item.blocks[index].stage = "downloading".into();
                        item.connections += 1;
                        accepted = true;
                    } else {
                        item.blocks.pop();
                        if valid.is_none() {
                            item.split_note = "limited".into()
                        }
                    }
                })?;
                if !accepted {
                    break;
                }
                let reader = valid.unwrap().into_body().into_reader();
                workers.push(scope.spawn(move || read_block(q, j, part, index, from, reader)));
            }
            for worker in workers {
                worker.join().map_err(|_| "HTTP worker failed")??;
            }
            Ok(())
        })
    };
    if split && result.is_err() {
        let mut s = q.lock().unwrap();
        if let Some(item) = s.jobs.iter_mut().find(|x| x.id == j.id) {
            let prefix = start + item.blocks[0].written;
            item.connections = 0;
            item.blocks.truncate(1);
            item.blocks[0].end = end;
            item.blocks[0].stage = "interrupted".into();
            item.split_note = "prefix".into();
            file.set_len(prefix).map_err(err)?;
            item.bytes = prefix;
            item.validator = saved;
        }
    }
    result?;
    update(q, j.id, |item| item.stage = "syncing".into())?;
    file.sync_all().map_err(err)?;
    Ok(())
}
fn read_block(
    q: &Shared,
    j: &Job,
    part: &Path,
    index: usize,
    start: u64,
    mut reader: impl Read,
) -> Transfer {
    let result = (|| -> Transfer {
        let mut file = File::options().write(true).open(part).map_err(err)?;
        file.seek(std::io::SeekFrom::Start(start)).map_err(err)?;
        let mut buf = [0u8; 65536];
        loop {
            let chunk = {
                let state = q.lock().unwrap();
                let rate = [state.http_budget(), j.limit]
                    .into_iter()
                    .filter(|r| *r > 0)
                    .min();
                rate.map_or(buf.len(), |r| (r as usize * 128).min(buf.len()))
            };

            let mut left = 0;
            update(q, j.id, |item| {
                let b = &item.blocks[index];
                left = if item.total == 0 {
                    u64::MAX
                } else {
                    b.end - b.start - b.received
                };
            })?;
            if left == 0 {
                break;
            }
            let size = reader
                .read(&mut buf[..chunk.min(left as usize)])
                .map_err(|e| Failure::Retry(err(e)))?;
            if size == 0 {
                if left != u64::MAX {
                    return Err(Failure::Retry("Incomplete HTTP block".into()));
                }
                break;
            }
            let mut used = size as u64;
            update(q, j.id, |item| {
                let b = &mut item.blocks[index];
                if item.total != 0 {
                    used = used.min(b.end - b.start - b.received)
                }
                b.received += used;
                item.received += size as u64;
                "writing".clone_into(&mut b.stage);
                "writing".clone_into(&mut item.stage);
            })?;
            file.write_all(&buf[..used as usize]).map_err(err)?;
            update(q, j.id, |item| {
                let b = &mut item.blocks[index];
                b.written += used;
                item.written += used;
                item.bytes += used;
                "downloading".clone_into(&mut b.stage);
                "downloading".clone_into(&mut item.stage);
            })?;
            pace(q, j, size, index)?;
        }
        Ok(())
    })();
    update(q, j.id, |item| {
        let b = &mut item.blocks[index];
        if b.end == 0 && result.is_ok() {
            b.end = b.start + b.written
        }
        b.stage = if result.is_ok() { "done" } else { "error" }.into();
        item.connections -= 1;
    })?;
    result
}
fn folder_size(path: &Path) -> u64 {
    let Ok(m) = path.symlink_metadata() else {
        return 0;
    };
    if m.is_symlink() {
        return 0;
    }
    if m.is_file() {
        return m.len();
    }
    fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| folder_size(&e.path()))
        .sum()
}
#[derive(Clone, Copy)]
struct Progress {
    bytes: u64,
    total: u64,
    connections: u32,
    speed: u64,
}
fn aria_progress(line: &str) -> Option<Progress> {
    let mut fields = line
        .trim()
        .strip_prefix("[#")?
        .trim_end_matches(']')
        .split_whitespace();
    let gid = fields.next()?;
    if !gid.bytes().all(|n| n.is_ascii_hexdigit()) {
        return None;
    }
    let (n, total) = fields.next()?.split_once("B/")?;
    let connections = fields.find_map(|f| f.strip_prefix("CN:"))?;
    let speed = fields.find_map(|f| f.strip_prefix("DL:"))?;
    Some(Progress {
        bytes: n.parse().ok()?,
        total: total.split_once('B')?.0.parse().ok()?,
        connections: connections.parse().ok()?,
        speed: speed.strip_suffix('B')?.parse().ok()?,
    })
}
fn external(q: &Shared, j: &Job, part: &Path) -> Transfer {
    let limit = if j.effective_limit == 0 {
        j.limit
    } else {
        j.effective_limit
    };
    let aria = matches!(j.mode.as_str(), "multi" | "torrent" | "metadata");
    let aria_command = || {
        let mut cmd = command("aria2c");
        cmd.args([
            "--human-readable=false",
            "--enable-color=false",
            "--show-console-readout=true",
            "--truncate-console-readout=false",
            "--summary-interval=1",
            "--console-log-level=warn",
            "--max-tries=1",
        ])
        .arg(format!("--max-overall-download-limit={limit}K"));
        cmd
    };
    let mut cmd = match j.mode.as_str() {
        "multi" => {
            let connections = q.lock().unwrap().prefs.connections;
            let mut c = aria_command();
            c.args([
                "--no-conf",
                "--file-allocation=none",
                "--allow-overwrite=false",
                "--auto-file-renaming=false",
                "--follow-torrent=false",
                "--follow-metalink=false",
                "--continue=true",
                &format!("-x{connections}"),
                &format!("-s{connections}"),
                "-k1M",
                "-d",
            ])
            .arg(&j.dir)
            .arg("-o")
            .arg(part.file_name().unwrap());
            if !j.proxy.is_empty() {
                c.arg(format!("--all-proxy={}", j.proxy));
            }
            c.arg("--").arg(&j.source);
            for mirror in &j.mirrors {
                if !matches!(
                    url::Url::parse(mirror).map_err(err)?.scheme(),
                    "http" | "https"
                ) {
                    return Err("Invalid HTTP mirror".into());
                }
                c.arg(mirror);
            }
            c
        }
        "ftp" => {
            let mut c = command("curl");
            c.args([
                "-q",
                "--fail",
                "--silent",
                "--proto",
                "=ftp,ftps",
                "-C",
                "-",
                "-o",
            ])
            .arg(part);
            if limit > 0 {
                c.args(["--limit-rate", &format!("{}K", limit)]);
            }
            if !j.proxy.is_empty() {
                c.arg("--proxy").arg(&j.proxy);
            }
            c.arg("--").arg(&j.source);
            c
        }
        "stream" => {
            let mut c = command("ffmpeg");
            c.args([
                "-y",
                "-protocol_whitelist",
                "http,https,tcp,tls,crypto",
                "-i",
                &j.source,
                "-c",
                "copy",
                "-f",
                "mp4",
            ])
            .arg(part);
            c
        }
        "torrent" | "metadata" => {
            let mut c = aria_command();
            c.args([
                "--no-conf",
                "--file-allocation=none",
                "--allow-overwrite=false",
                "--auto-file-renaming=false",
                "--bt-save-metadata=true",
                "--follow-torrent=true",
                "--continue=true",
            ])
            .arg(format!("--dir={}", part.display()))
            .arg(format!("--seed-time={}", j.seed))
            .arg(format!("--max-upload-limit={}K", j.upload));
            if !j.trackers.is_empty() {
                c.arg(format!("--bt-tracker={}", j.trackers));
            }
            if j.mode == "metadata" {
                c.arg("--bt-metadata-only=true");
            }
            if !j.proxy.is_empty() {
                c.arg(format!("--all-proxy={}", j.proxy));
            }
            c.arg("--").arg(&j.source);
            c
        }
        "remote" | "upload" => {
            remote(&j.source)?;
            let mut c = command("rclone");
            c.args(["copy", "--immutable", "--create-empty-src-dirs"]);
            if j.mode == "remote" {
                c.arg("--retries=1");
            }
            if limit > 0 {
                c.arg("--bwlimit").arg(format!("{}k", limit));
            }
            if j.mode == "upload" {
                c.arg(&j.dir).arg(&j.source);
            } else {
                c.arg(&j.source).arg(part);
            }
            c
        }
        _ => return Err("Unknown mode".into()),
    };
    let program = cmd.get_program().to_string_lossy().into_owned();
    let mut child = cmd
        .stdin(if j.mode == "stream" {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(if aria { Stdio::piped() } else { Stdio::null() })
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("{program}: {e}"))?;
    let _guard = guard(&child).map_err(|e| {
        let _ = child.kill();
        let _ = child.wait();
        err(e)
    })?;
    let progress = std::sync::Arc::new(std::sync::Mutex::new(None));
    if let Some(out) = child.stdout.take() {
        let progress = progress.clone();
        thread::spawn(move || {
            for line in BufReader::new(out).split(b'\n').map_while(Result::ok) {
                for row in line.split(|b| *b == b'\r') {
                    if let Some(data) = std::str::from_utf8(row).ok().and_then(aria_progress) {
                        *progress.lock().unwrap() = Some(data);
                    }
                }
            }
        });
    }
    let mut io_time = Instant::now();
    let mut io_bytes = 0u64;
    let mut meter = Meter {
        time: Instant::now(),
        bytes: j.bytes,
    };
    loop {
        let status = child.try_wait().map_err(err)?;
        if child.stdin.is_some()
            && status.is_none()
            && q.lock()
                .unwrap()
                .jobs
                .iter()
                .any(|x| x.id == j.id && x.status == "finishing")
        {
            let _ = child.stdin.take().unwrap().write_all(b"q\n");
        }
        let mut io = windows_sys::Win32::System::Threading::IO_COUNTERS::default();
        let got_io = unsafe {
            windows_sys::Win32::System::Threading::GetProcessIoCounters(
                child.as_raw_handle(),
                &mut io,
            )
        } != 0;
        let stats = *progress.lock().unwrap();
        let ok = update(q, j.id, |item| {
            if item.status == "finishing" {
                item.stage = "saving".into();
            } else {
                item.stage = "downloading".into();
            }
            if got_io {
                item.io_written = io.WriteTransferCount;
                let t = io_time.elapsed().as_secs_f64();
                if t > 0.4 {
                    item.io_write_speed =
                        (item.io_written.saturating_sub(io_bytes) as f64 / t) as u64;
                    io_bytes = item.io_written;
                    io_time = Instant::now();
                }
            }
            if let Some(data) = stats {
                item.bytes = data.bytes;
                item.total = data.total;
                item.connections = data.connections;
                item.speed = data.speed;
                item.peak_speed = item.peak_speed.max(data.speed);
            }
        });
        // A partially populated sparse file may already have the final length.
        let measure = j.mode != "upload" && (!aria || status.is_some_and(|s| s.success()));
        if ok.is_err() || (measure && meter.tick(q, j.id, folder_size(part)).is_err()) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Paused".into());
        }
        if let Some(s) = status {
            return if s.success() {
                Ok(())
            } else {
                let msg = format!("{program}: {s}");
                match (j.mode.as_str(), s.code()) {
                    ("multi" | "torrent" | "metadata", Some(2 | 5 | 6 | 19 | 29))
                    | ("ftp", Some(5 | 6 | 7 | 18 | 28 | 52 | 55 | 56))
                    | ("remote", Some(5)) => Err(Failure::Retry(msg)),
                    _ => Err(Failure::Stop(msg)),
                }
            };
        }
        thread::sleep(Duration::from_millis(500))
    }
}
pub fn run(q: &Shared, j: &Job) -> Transfer {
    if j.mode == "upload" {
        return external(q, j, Path::new(""));
    }
    fs::create_dir_all(&j.dir).map_err(err)?;
    let dest = j.dir.join(&j.name);
    let part: PathBuf = j.dir.join(format!(".fluxdown-{}-{}.part", j.id, j.token));
    if dest.exists() || part.is_symlink() {
        return Err("Đích đã tồn tại".into());
    }
    if j.mode == "http" {
        let mut result = Err("No source".into());
        let mut retry = false;
        'outer: for url in std::iter::once(&j.source).chain(&j.mirrors) {
            for proxy in proxy_plan(j) {
                update(q, j.id, |item| {
                    item.stage = "connecting".into();
                    item.connections = 0;
                })?;
                result = http(q, j, &part, url, proxy, retry);
                if result.is_ok() {
                    break 'outer;
                }
                retry = true
            }
        }
        result?;
    } else {
        external(q, j, &part)?
    }
    update(q, j.id, |item| item.stage = "saving".into())?;
    if dest.exists() {
        return Err("Đích đã tồn tại".into());
    }
    // MoveFileW fails atomically if another process created the destination.
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    if unsafe { MoveFileW(wide(&part).as_ptr(), wide(&dest).as_ptr()) } == 0 {
        return Err(err(std::io::Error::last_os_error()).into());
    }
    Ok(())
}
#[test]
fn retryable_errors_and_aria_metrics() {
    assert!(matches!(
        request_error(ureq::Error::StatusCode(503)),
        Failure::Retry(_)
    ));
    assert!(matches!(
        request_error(ureq::Error::StatusCode(401)),
        Failure::Stop(_)
    ));
    let p = aria_progress("[#001e0a 327680B/1048576B(31%) CN:1 DL:330655B ETA:2s]").unwrap();
    assert_eq!(
        (p.bytes, p.total, p.connections, p.speed),
        (327680, 1048576, 1, 330655)
    );
    assert!(aria_progress("FILE: foo").is_none());
}
#[test]
fn proxy_modes() {
    let mut j = Job {
        proxy: "http://first;http://second".into(),
        proxy_mode: "rotate".into(),
        id: 2,
        ..Default::default()
    };
    assert_eq!(proxy_plan(&j), ["http://second", "http://first"]);
    j.proxy_mode = "backup".into();
    assert_eq!(proxy_plan(&j)[0], "direct");
    j.proxy_mode = "always".into();
    assert!(!proxy_plan(&j).contains(&"direct"));
}
