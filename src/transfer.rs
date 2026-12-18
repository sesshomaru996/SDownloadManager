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
    io::{Read, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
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
    f(j);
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
                self.bytes = n;
                self.time = Instant::now()
            }
        })
    }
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
fn http(q: &Shared, j: &Job, part: &Path, url: &str, proxy: &str, retry: bool) -> Answer<()> {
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
            return Err(format!("Reserved: {k}"));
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
    let res = req.call().map_err(err)?;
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
            let (_, size) = range.split_once('/').ok_or("Missing size")?;
            (offset, Some(size.parse().map_err(err)?))
        }
        code => return Err(format!("HTTP {code}")),
    };
    let mut file = if start > 0 {
        File::options().append(true).open(part)
    } else {
        File::create(part)
    }
    .map_err(err)?;
    update(q, j.id, |item| {
        item.validator = if url == j.source {
            validator
        } else {
            String::new()
        };
        item.total = total.unwrap_or(0);
        item.bytes = start;
    })?;
    q.lock().unwrap().save()?;
    let mut reader = res.into_body().into_reader();
    let now = Instant::now();
    let mut meter = Meter {
        time: now,
        bytes: start,
    };
    let mut n = start;
    let mut buf = [0u8; 65536];
    loop {
        let size = reader.read(&mut buf).map_err(err)?;
        if size == 0 {
            break;
        }
        file.write_all(&buf[..size]).map_err(err)?;
        n += size as u64;
        meter.tick(q, j.id, n)?;
        if j.limit > 0 {
            let target = (n - start) as f64 / (j.limit as f64 * 1024.);
            while now.elapsed().as_secs_f64() < target {
                thread::sleep(Duration::from_millis(40));
                update(q, j.id, |_| {})?;
            }
        }
    }
    file.sync_all().map_err(err)?;
    if total.is_some_and(|t| t != n) {
        return Err(format!("Incomplete: {n} bytes"));
    }
    Ok(())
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
fn external(q: &Shared, j: &Job, part: &Path) -> Answer<()> {
    let mut cmd = match j.mode.as_str() {
        "multi" => {
            let mut c = command("aria2c");
            c.args([
                "--no-conf",
                "--file-allocation=none",
                "--allow-overwrite=false",
                "--auto-file-renaming=false",
                "--follow-torrent=false",
                "--follow-metalink=false",
                "--continue=true",
                "-x8",
                "-s8",
                "-k1M",
                "-d",
            ])
            .arg(&j.dir)
            .arg("-o")
            .arg(part.file_name().unwrap())
            .arg(format!("--max-download-limit={}K", j.limit));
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
            if j.limit > 0 {
                c.args(["--limit-rate", &format!("{}K", j.limit)]);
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
            let mut c = command("aria2c");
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
            .arg(format!("--max-download-limit={}K", j.limit))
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
            if j.limit > 0 {
                c.arg("--bwlimit").arg(format!("{}k", j.limit));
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
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("{program}: {e}"))?;
    let _guard = guard(&child).map_err(|e| {
        let _ = child.kill();
        err(e)
    })?;
    let mut meter = Meter {
        time: Instant::now(),
        bytes: 0,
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
        let n = if j.mode == "upload" {
            0
        } else {
            folder_size(part)
        };
        if meter.tick(q, j.id, n).is_err() {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Paused".into());
        }
        if let Some(s) = status {
            return if s.success() {
                Ok(())
            } else {
                Err(format!("{program}: {s}"))
            };
        }
        thread::sleep(Duration::from_millis(500))
    }
}
pub fn run(q: &Shared, j: &Job) -> Answer<()> {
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
                update(q, j.id, |_| {})?;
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
    update(q, j.id, |_| {})?;
    if dest.exists() {
        return Err("Đích đã tồn tại".into());
    }
    // MoveFileW fails atomically if another process created the destination.
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    if unsafe { MoveFileW(wide(&part).as_ptr(), wide(&dest).as_ptr()) } == 0 {
        return Err(err(std::io::Error::last_os_error()));
    }
    Ok(())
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
