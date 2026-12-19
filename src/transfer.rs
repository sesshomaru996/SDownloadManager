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

type Response = ureq::http::Response<ureq::Body>;
fn header<'a>(res: &'a Response, name: &str) -> &'a str {
    res.headers()
        .get(name)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
}
fn validator(res: &Response) -> &str {
    let tag = header(res, "etag");
    if tag.len() >= 2 && tag.starts_with('"') && tag.ends_with('"') {
        tag
    } else {
        header(res, "last-modified")
    }
}
fn get(
    agent: &ureq::Agent,
    url: &str,
    headers: &str,
    range: Option<(u64, u64, &str)>,
) -> Result<(Response, url::Url), Failure> {
    let mut current = url::Url::parse(url).map_err(err)?;
    let mut credentials = true;
    for _ in 0..=10 {
        if !matches!(current.scheme(), "http" | "https") {
            return Err("HTTP(S) only".into());
        }
        let mut req = agent
            .get(current.as_str())
            .header("Accept-Encoding", "identity");
        for line in headers.lines().filter(|s| !s.trim().is_empty()) {
            let (k, v) = line.split_once(':').ok_or("Header: Value")?;
            match k.trim().to_ascii_lowercase().as_str() {
                "range" | "if-range" | "content-length" | "host" | "transfer-encoding"
                | "accept-encoding" => return Err(format!("Reserved: {k}").into()),
                "cookie" | "authorization" if !credentials => continue,
                _ => req = req.header(k.trim(), v.trim()),
            }
        }
        if let Some((from, end, tag)) = range {
            req = req.header("Range", format!("bytes={from}-{}", end - 1));
            if !tag.is_empty() {
                req = req.header("If-Range", tag);
            }
        }
        let res = match req.call() {
            Err(ureq::Error::StatusCode(416)) if range.is_some() => return Err("HTTP 416".into()),
            result => result.map_err(request_error)?,
        };
        if !matches!(res.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
            return Ok((res, current));
        }
        let location = header(&res, "location");
        if location.is_empty() {
            return Err("Missing redirect location".into());
        }
        let next = current.join(location).map_err(err)?;
        credentials &= next.host() == current.host()
            && !(current.scheme() == "https" && next.scheme() == "http");
        current = next;
    }
    Err("Too many redirects".into())
}
fn decode_name(value: &str) -> Option<String> {
    let mut bytes = value.bytes();
    let mut out = Vec::new();
    while let Some(b) = bytes.next() {
        out.push(if b == b'%' {
            let mut decoded = [0];
            hex::decode_to_slice([bytes.next()?, bytes.next()?], &mut decoded).ok()?;
            decoded[0]
        } else {
            b
        });
    }
    String::from_utf8(out).ok()
}
fn disposition(value: &str) -> Option<String> {
    static PARAM: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r#";\s*([^=;\s]+)\s*=\s*(?:"((?:\\.|[^"\\])*)"|([^;]*))"#).unwrap()
    });
    let mut fallback = None;
    for caps in PARAM.captures_iter(value) {
        let raw = caps.get(2).or_else(|| caps.get(3)).unwrap().as_str().trim();
        if caps[1].eq_ignore_ascii_case("filename*") {
            let mut parts = raw.splitn(3, '\'');
            if parts.next().unwrap().eq_ignore_ascii_case("utf-8")
                && let Some(name) = parts.nth(1).and_then(decode_name).filter(|n| !n.is_empty())
            {
                return Some(clean(&name));
            }
        } else if caps[1].eq_ignore_ascii_case("filename") && !raw.is_empty() {
            fallback = Some(clean(&raw.replace("\\\"", "\"").replace("\\\\", "\\")));
        }
    }
    fallback
}
fn url_name(url: &url::Url) -> &str {
    url.path_segments()
        .and_then(|mut p| p.next_back())
        .unwrap_or("")
}
fn response_name(q: &Shared, j: &Job, res: &Response, url: &url::Url) -> Answer<()> {
    let original = url::Url::parse(&j.source).map_err(err)?;
    if !j.name.is_empty() && j.name != clean(url_name(&original)) {
        return Ok(());
    }
    let Some(base) = disposition(header(res, "content-disposition")).or_else(|| {
        decode_name(url_name(url))
            .filter(|n| !n.is_empty())
            .map(|n| clean(&n))
    }) else {
        return Ok(());
    };
    let mut state = q.lock().unwrap();
    let mut name = base.clone();
    let path = Path::new(&base);
    let mut n = 1;
    while j.dir.join(&name).exists()
        || state
            .jobs
            .iter()
            .any(|x| x.id != j.id && x.dir == j.dir && x.name.eq_ignore_ascii_case(&name))
    {
        name = format!(
            "{} ({n}){}",
            path.file_stem().unwrap().to_string_lossy(),
            path.extension()
                .map(|e| format!(".{}", e.to_string_lossy()))
                .unwrap_or_default()
        );
        n += 1;
    }
    state
        .jobs
        .iter_mut()
        .find(|x| x.id == j.id)
        .ok_or("Removed")?
        .name = name;
    Ok(())
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Checkpoint {
    total: u64,
    validator: String,
    blocks: Vec<Block>,
}
fn sidecar(part: &Path) -> PathBuf {
    part.with_extension("part.json")
}
impl Checkpoint {
    fn load(part: &Path, j: &Job) -> Option<Self> {
        let len = part.metadata().ok()?.len();
        let path = sidecar(part);
        if path.is_symlink() || path.exists() && path.metadata().ok()?.len() > 65536 {
            return None;
        }
        let mut map: Self = if path.exists() {
            serde_json::from_slice(&fs::read(path).ok()?).ok()?
        } else if !j.checkpointed && len > 0 && len < j.total {
            Self {
                total: j.total,
                validator: j.validator.clone(),
                blocks: vec![Block {
                    end: j.total,
                    received: len,
                    written: len,
                    ..Default::default()
                }],
            }
        } else {
            return None;
        };
        if map.total == 0
            || map.total != j.total
            || len > map.total
            || map.validator != j.validator
            || (map.validator.is_empty() && !j.refresh_pending)
            || map.blocks.len() > 16
        {
            return None;
        }
        map.blocks.sort_by_key(|b| b.start);
        let mut end = 0;
        for b in &mut map.blocks {
            if b.start != end
                || b.end <= end
                || b.end > map.total
                || b.received > b.end - b.start
                || b.written > b.received
                || (b.written != 0 && b.start + b.written > len)
            {
                return None;
            }
            b.received = b.written;
            b.stage = if b.start + b.written == b.end {
                "done"
            } else {
                "connecting"
            }
            .into();
            end = b.end;
        }
        (end == map.total).then_some(map)
    }
}
struct Journal<'a> {
    q: &'a Shared,
    id: u64,
    part: &'a Path,
    file: File,
    last: std::sync::Mutex<Instant>,
}
impl Journal<'_> {
    fn save(&self, force: bool) -> Answer<()> {
        let mut last = self.last.lock().unwrap();
        if !force && last.elapsed() < Duration::from_secs(1) {
            return Ok(());
        }
        let map = {
            let state = self.q.lock().unwrap();
            let item = state
                .jobs
                .iter()
                .find(|x| x.id == self.id)
                .ok_or("Removed")?;
            Checkpoint {
                total: item.total,
                validator: item.validator.clone(),
                blocks: item.blocks.clone(),
            }
        };
        self.file.sync_all().map_err(err)?;
        let path = sidecar(self.part);
        let tmp = path.with_extension(format!("{}.tmp", getrandom::u64().map_err(err)?));
        let mut out = File::create_new(&tmp).map_err(err)?;
        let result = (|| -> Answer<()> {
            serde_json::to_writer(&mut out, &map).map_err(err)?;
            out.sync_all().map_err(err)?;
            drop(out);
            fs::rename(&tmp, path).map_err(err)
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        *last = Instant::now();
        result
    }
}
const DIFFERENT: &str = "Liên kết mới khác tệp / New link points to a different file";
fn valid_range(res: &Response, from: u64, end: u64, total: u64) -> bool {
    res.status() == 206
        && header(res, "content-range") == format!("bytes {from}-{}/{total}", end - 1)
        && matches!(header(res, "content-encoding"), "" | "identity")
        && res
            .headers()
            .get("content-length")
            .is_none_or(|_| header(res, "content-length").parse() == Ok(end - from))
}
fn http(q: &Shared, j: &Job, part: &Path, url: &str, proxy: &str) -> Transfer {
    let mut cfg = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(12)))
        .timeout_recv_response(Some(Duration::from_secs(25)))
        .timeout_per_read(Some(Duration::from_secs(15)));
    if proxy == "direct" {
        cfg = cfg.proxy(None)
    } else if !proxy.is_empty() {
        cfg = cfg.proxy(Some(ureq::Proxy::new(proxy).map_err(err)?))
    }
    let agent: ureq::Agent = cfg.max_redirects(0).build().into();
    let headers = if url == j.source {
        j.headers.as_str()
    } else {
        ""
    };
    let mut map = if url == j.source {
        Checkpoint::load(part, j)
    } else {
        None
    };
    let first = map
        .as_ref()
        .and_then(|m| m.blocks.iter().position(|b| b.stage != "done"));
    let range = map.as_ref().map(|m| {
        let (from, end) = first
            .map(|i| {
                let b = &m.blocks[i];
                (b.start + b.written, b.end)
            })
            .unwrap_or((m.total - 1, m.total));
        (from, end, m.validator.as_str())
    });
    let (mut res, mut final_url) = match get(&agent, url, headers, range) {
        Err(Failure::Stop(e)) if range.is_some() && e == "HTTP 416" => {
            if j.refresh_pending {
                return Err(DIFFERENT.into());
            }
            get(&agent, url, headers, None)?
        }
        result => result?,
    };
    if let Some((from, end, tag)) = range {
        // A replacement server without validators can ignore If-Range even when it supports ranges.
        if j.refresh_pending
            && res.status() == 200
            && !tag.is_empty()
            && validator(&res).is_empty()
            && header(&res, "content-length").parse() == Ok(j.total)
        {
            (res, final_url) = get(&agent, url, headers, Some((from, end, "")))?;
        }
        let same = validator(&res) == tag
            || j.refresh_pending && (tag.is_empty() || validator(&res).is_empty());
        if !same || !valid_range(&res, from, end, j.total) {
            if j.refresh_pending {
                if same
                    && res.status() == 200
                    && header(&res, "content-length").parse() == Ok(j.total)
                {
                    return Err("New link does not support range requests".into());
                }
                return Err(DIFFERENT.into());
            }
            map = None;
            if res.status() != 200 {
                (res, final_url) = get(&agent, url, headers, None)?;
            }
        }
    }
    let total = if map.is_some() {
        j.total
    } else {
        if res.status() != 200 {
            return Err(format!("HTTP {}", res.status()).into());
        }
        let len = header(&res, "content-length").parse::<u64>().ok();
        if j.refresh_pending
            && (j.total == 0
                || len != Some(j.total)
                || !j.validator.is_empty()
                    && !validator(&res).is_empty()
                    && validator(&res) != j.validator)
        {
            return Err(DIFFERENT.into());
        }
        len.unwrap_or(0)
    };
    let tag = if matches!(header(&res, "content-encoding"), "" | "identity") {
        validator(&res).to_owned()
    } else {
        String::new()
    };
    if url == j.source {
        response_name(q, j, &res, &final_url)?;
    }
    let ceiling = if j.adaptive && j.retries == 0 {
        q.lock().unwrap().prefs.connections
    } else {
        1
    };
    let note = if j.adaptive && j.retries > 0 {
        "retry"
    } else if ceiling == 1 {
        "single"
    } else if total < 2 * 1024 * 1024 {
        "size"
    } else if tag.is_empty() || header(&res, "accept-ranges") == "none" {
        "unsupported"
    } else {
        ""
    };
    let resume = map.is_some();
    let blocks = map.map(|m| m.blocks).unwrap_or_else(|| {
        vec![Block {
            end: total,
            stage: "connecting".into(),
            ..Default::default()
        }]
    });
    let offset = blocks.iter().map(|b| b.written).sum();
    let pending: Vec<_> = blocks
        .iter()
        .enumerate()
        .filter(|(_, b)| b.stage != "done")
        .map(|(i, b)| (i, b.start + b.written, b.end))
        .collect();
    update(q, j.id, |item| {
        item.validator = if url == j.source {
            tag.clone()
        } else {
            String::new()
        };
        item.refresh_pending = false;
        item.checkpointed = true;
        item.blocks = blocks;
        item.ceiling = ceiling;
        item.split_note = note.into();
        item.total = total;
        item.bytes = offset;
        item.offset = offset;
        item.connections = 0;
        item.received = 0;
        item.written = 0;
        item.stage = "downloading".into();
    })?;
    q.lock().unwrap().save()?;
    if !resume && sidecar(part).try_exists().map_err(err)? {
        fs::remove_file(sidecar(part)).map_err(err)?;
    }
    let file = File::options()
        .write(true)
        .create(!resume)
        .truncate(!resume)
        .open(part)
        .map_err(err)?;
    let journal = Journal {
        q,
        id: j.id,
        part,
        file,
        last: std::sync::Mutex::new(Instant::now()),
    };
    journal.save(true)?;
    let mut initial = Some(res);
    let journal = &journal;
    let agent = &agent;
    let tag = tag.as_str();
    let result = thread::scope(|scope| -> Transfer {
        let mut workers = Vec::new();
        for (index, from, end) in pending {
            if workers.len() >= usize::from(ceiling.max(1)) {
                let worker: thread::ScopedJoinHandle<'_, Transfer> = workers.remove(0);
                worker.join().map_err(|_| "HTTP worker failed")??;
            }
            let response = if let Some(r) = initial.take() {
                r
            } else {
                let (r, _) = get(agent, url, headers, Some((from, end, tag)))?;
                if !valid_range(&r, from, end, total) || validator(&r) != tag {
                    return Err("Invalid resume range".into());
                }
                r
            };
            update(q, j.id, |item| {
                item.blocks[index].stage = "downloading".into();
                item.connections += 1;
            })?;
            workers.push(scope.spawn(move || {
                read_block(journal, j, index, from, response.into_body().into_reader())
            }));
        }
        if !resume && note.is_empty() {
            for index in 1..usize::from(ceiling) {
                thread::sleep(Duration::from_millis(120));
                let mut candidate = None;
                update(q, j.id, |item| {
                    if !item.blocks.iter().any(|b| b.stage == "error") {
                        candidate = item
                            .blocks
                            .iter()
                            .enumerate()
                            .map(|(i, b)| (b.end - b.start - b.received, i, b.end))
                            .filter(|(left, _, _)| *left >= 2 * 1024 * 1024)
                            .max();
                    }
                })?;
                let Some((left, parent, end)) = candidate else {
                    break;
                };
                let from = end - left / 2;
                let valid = get(agent, url, headers, Some((from, end, tag)))
                    .ok()
                    .filter(|(r, _)| valid_range(r, from, end, total) && validator(r) == tag);
                let mut accepted = false;
                update(q, j.id, |item| {
                    let b = &mut item.blocks[parent];
                    if valid.is_some() && b.stage != "error" && b.start + b.received < from {
                        b.end = from;
                        item.blocks.push(Block {
                            start: from,
                            end,
                            stage: "downloading".into(),
                            ..Default::default()
                        });
                        item.connections += 1;
                        accepted = true;
                    } else if valid.is_none() {
                        item.split_note = "limited".into()
                    }
                })?;
                if !accepted {
                    break;
                }
                let reader = valid.unwrap().0.into_body().into_reader();
                workers.push(scope.spawn(move || read_block(journal, j, index, from, reader)));
            }
        }
        for worker in workers {
            worker.join().map_err(|_| "HTTP worker failed")??;
        }
        Ok(())
    });
    journal.save(true)?;
    result?;
    update(q, j.id, |item| item.stage = "syncing".into())?;
    Ok(())
}
fn read_block(
    journal: &Journal,
    j: &Job,
    index: usize,
    start: u64,
    mut reader: impl Read,
) -> Transfer {
    let q = journal.q;
    let part = journal.part;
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
            journal.save(false)?;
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
pub(crate) fn stream_args(j: &Job) -> Answer<Vec<String>> {
    let mut args = vec![
        "-y".into(),
        "-hide_banner".into(),
        "-nostats".into(),
        "-progress".into(),
        "pipe:1".into(),
        "-allowed_extensions".into(),
        "ALL".into(),
        "-protocol_whitelist".into(),
        "file,http,https,tcp,tls,crypto".into(),
    ];
    let mut headers = String::new();
    for line in j.headers.lines().filter(|s| !s.is_empty()) {
        let (key, value) = line.split_once(':').ok_or("Invalid stream header")?;
        if line.contains(char::is_control) {
            return Err("Invalid stream header".into());
        }
        match key.to_ascii_lowercase().as_str() {
            "user-agent" => args.extend(["-user_agent".into(), value.trim().into()]),
            "cookie" | "referer" => {
                if key.eq_ignore_ascii_case("referer") {
                    args.extend(["-referer".into(), value.trim().into()]);
                }
                headers.push_str(line);
                headers.push_str("\r\n");
            }
            _ => return Err("Unsupported stream header".into()),
        }
    }
    if !headers.is_empty() {
        args.extend(["-headers".into(), headers]);
    }
    args.extend(["-i".into(), j.source.clone()]);
    if let Some(v) = j.stream_video_id {
        args.extend(["-map".into(), format!("0:v:{v}")]);
        if j.stream_audio_id.is_none() {
            args.extend(["-map".into(), "0:a:0?".into()]);
        }
    }
    if let Some(a) = j.stream_audio_id {
        args.extend(["-map".into(), format!("0:a:{a}")]);
    }
    args.extend(["-c".into(), "copy".into(), "-f".into(), "mp4".into()]);
    Ok(args)
}

pub(crate) fn stream_duration(line: &str) -> Option<f64> {
    let mut fields = line
        .trim()
        .strip_prefix("Duration: ")?
        .split(',')
        .next()?
        .split(':');
    let mut next = || fields.next()?.parse::<f64>().ok();
    let seconds = next()? * 3600. + next()? * 60. + next()?;
    (seconds.is_finite() && seconds > 0.).then_some(seconds)
}

#[derive(Default, Clone, Copy)]
pub(crate) struct StreamProgress {
    pub duration: Option<f64>,
    seconds: f64,
    rate: f64,
}

impl StreamProgress {
    pub fn parse(&mut self, line: &str) {
        // FFmpeg reports microseconds even for the legacy out_time_ms key.
        if let Some(v) = line.strip_prefix("out_time_ms=") {
            self.seconds = v.parse::<u64>().unwrap_or_default() as f64 / 1e6;
        } else if let Some(v) = line.strip_prefix("speed=") {
            self.rate = v.trim().trim_end_matches('x').parse().unwrap_or_default();
        }
    }

    pub fn apply(self, job: &mut Job, size: u64) {
        job.bytes = size;
        if let Some(duration) = self.duration.filter(|_| self.seconds > 0.) {
            let bytes_per_second = size as f64 / self.seconds;
            job.total = ((duration * bytes_per_second) as u64).max(size.saturating_add(1));
            job.speed = (self.rate * bytes_per_second) as u64;
            job.peak_speed = job.peak_speed.max(job.speed);
        }
    }
}

pub(crate) fn check_duration(expected: Option<f64>, actual: f64) -> Answer<()> {
    if let Some(d) = expected {
        if (actual - d).abs() > d * 0.05 {
            return Err(format!(
                "FFmpeg duration mismatch: {actual:.2}s vs {d:.2}s (limit 5%)"
            ));
        }
    }
    Ok(())
}

fn verify_stream(part: &Path, expected: Option<f64>) -> Answer<u64> {
    let size = fs::metadata(part).map_err(err)?.len();
    if size == 0 {
        return Err("FFmpeg: empty output".into());
    }
    let probe = command("ffmpeg")
        .args(["-hide_banner", "-nostdin", "-i"])
        .arg(part)
        .args(["-t", "0", "-c", "copy", "-f", "null", "-"])
        .output()
        .map_err(err)?;
    let actual = String::from_utf8_lossy(&probe.stderr)
        .lines()
        .find_map(stream_duration)
        .filter(|_| probe.status.success())
        .ok_or("FFmpeg: cannot verify output duration")?;
    check_duration(expected, actual)?;
    Ok(size)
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
            c.args(stream_args(j)?).arg(part);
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
    let stream = j.mode == "stream";
    let program = cmd.get_program().to_string_lossy().into_owned();
    let mut child = cmd
        .stdin(if stream {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(if aria || stream {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stderr(if stream {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .spawn()
        .map_err(|e| format!("{program}: {e}"))?;
    let _guard = guard(&child).map_err(|e| {
        let _ = child.kill();
        let _ = child.wait();
        err(e)
    })?;
    let progress = std::sync::Arc::new(std::sync::Mutex::new(None));
    let readers = if stream {
        let media = std::sync::Arc::new(std::sync::Mutex::new(StreamProgress::default()));
        let stderr = child.stderr.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let duration = media.clone();
        let time = media.clone();
        Some((
            media,
            thread::spawn(move || {
                for line in BufReader::new(stderr).split(b'\n').map_while(Result::ok) {
                    if let Some(d) = stream_duration(&String::from_utf8_lossy(&line)) {
                        duration.lock().unwrap().duration.get_or_insert(d);
                    }
                }
            }),
            thread::spawn(move || {
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    time.lock().unwrap().parse(&line);
                }
            }),
        ))
    } else {
        None
    };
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
        let timing = readers.as_ref().map(|(media, _, _)| {
            let size = folder_size(part);
            (*media.lock().unwrap(), size)
        });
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
            if let Some((time, size)) = timing {
                time.apply(item, size);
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
        let measure =
            !stream && j.mode != "upload" && (!aria || status.is_some_and(|s| s.success()));
        if ok.is_err() || (measure && meter.tick(q, j.id, folder_size(part)).is_err()) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Paused".into());
        }
        if let Some(s) = status {
            if let Some((media, stderr, stdout)) = readers {
                let _ = stderr.join();
                let _ = stdout.join();
                if s.success() {
                    let size = verify_stream(part, media.lock().unwrap().duration)?;
                    update(q, j.id, |item| {
                        item.bytes = size;
                        item.total = size;
                    })?;
                }
            }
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
    let mut dest = j.dir.join(&j.name);
    let part: PathBuf = j.dir.join(format!(".fluxdown-{}-{}.part", j.id, j.token));
    if (!j.name.is_empty() && dest.exists()) || part.is_symlink() {
        return Err("Đích đã tồn tại".into());
    }
    if j.mode == "http" {
        let mut result = Err("No source".into());
        'outer: for url in std::iter::once(&j.source).chain(&j.mirrors) {
            for proxy in proxy_plan(j) {
                update(q, j.id, |item| {
                    item.stage = "connecting".into();
                    item.connections = 0;
                })?;
                let current = q
                    .lock()
                    .unwrap()
                    .jobs
                    .iter()
                    .find(|x| x.id == j.id)
                    .ok_or("Removed")?
                    .clone();
                result = http(q, &current, &part, url, proxy);
                if result.is_ok() {
                    break 'outer;
                }
                if j.refresh_pending {
                    return result;
                }
            }
        }
        result?;
    } else {
        external(q, j, &part)?
    }
    update(q, j.id, |item| {
        item.stage = "saving".into();
        // An overwrite is staged under a temporary name; keep it until the final rename.
        if !j.overwrite {
            dest = item.dir.join(&item.name);
        }
    })?;
    if dest.exists() {
        return Err("Đích đã tồn tại".into());
    }
    // MoveFileW fails atomically if another process created the destination.
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    if unsafe { MoveFileW(wide(&part).as_ptr(), wide(&dest).as_ptr()) } == 0 {
        return Err(err(std::io::Error::last_os_error()).into());
    }
    if j.mode == "http" {
        let _ = fs::remove_file(sidecar(&part));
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

#[test]
fn download_names() {
    for (value, name) in [
        ("attachment; filename=plain.txt", "plain.txt"),
        (r#"attachment; filename="a (1); b?.txt""#, "a (1); b_.txt"),
        (
            "attachment; filename=old; filename*=UTF-8'vi'T%E1%BA%A3i%20%2B.zip",
            "Tải +.zip",
        ),
        ("attachment; filename=ok; filename*=UTF-8''%FF", "ok"),
        (r#"attachment; filename="a<b>:c|*.txt""#, "a_b__c__.txt"),
    ] {
        assert_eq!(disposition(value).as_deref(), Some(name));
    }
}
