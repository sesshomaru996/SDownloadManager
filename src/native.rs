use crate::queue::{Answer, Job, Shared, err};
use serde::{Deserialize, Serialize};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::{
    env, fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use tauri::Manager;
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

const HOST: &str = "app.fluxdown.desktop";
const REGISTRY: &str = r"Software\Google\Chrome\NativeMessagingHosts\app.fluxdown.desktop";
// Edge and Brave read their own keys; the same extension ID and manifest work for all three.
const OTHER_REGISTRIES: [&str; 2] = [
    r"Software\Microsoft\Edge\NativeMessagingHosts\app.fluxdown.desktop",
    r"Software\BraveSoftware\Brave-Browser\NativeMessagingHosts\app.fluxdown.desktop",
];
const ORIGIN: &str = "chrome-extension://cddendeohfpeakiapfahpcchkfddppjd/";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Request {
    url: String,
    #[serde(default)]
    site_video: bool,
    #[serde(default)]
    stream: bool,
    #[serde(default)]
    stream_video_id: Option<u16>,
    #[serde(default)]
    stream_audio_id: Option<u16>,
    #[serde(default)]
    filename: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    mime: String,
    #[serde(default)]
    referrer: String,
    #[serde(default)]
    headers: String,
    #[serde(default)]
    capture: bool,
}

fn valid_name(name: &str) -> bool {
    name.chars().count() <= 255
        && !matches!(name.trim(), "." | "..")
        && !name.contains(|c: char| c.is_control() || "<>:\"/\\|?*".contains(c))
}

impl Request {
    fn headers(&self) -> String {
        let mut h = self.headers.clone();
        if !self.referrer.is_empty()
            && !h.lines().any(|line| {
                line.split_once(':')
                    .is_some_and(|(k, _)| k.eq_ignore_ascii_case("referer"))
            })
        {
            if !h.is_empty() {
                h.push('\n');
            }
            h.push_str("Referer: ");
            h.push_str(&self.referrer);
        }
        h
    }

    fn validate(&self) -> Answer<()> {
        let u = url::Url::parse(&self.url).map_err(err)?;
        if self.url.len() > 4096
            || !matches!(u.scheme(), "http" | "https")
            || !u.username().is_empty()
            || u.password().is_some()
            || u.fragment().is_some()
            || self.url != u.as_str()
        {
            return Err("Invalid URL".into());
        }
        for index in [self.stream_video_id, self.stream_audio_id]
            .into_iter()
            .flatten()
        {
            if !self.stream || index >= 512 {
                return Err("Invalid stream index".into());
            }
        }
        if !valid_name(&self.filename) || self.mime.chars().count() > 255 {
            return Err("Invalid file metadata".into());
        }
        if !self.referrer.is_empty() {
            let r = url::Url::parse(&self.referrer).map_err(err)?;
            if self.referrer.len() > 4096
                || self.referrer.contains(char::is_control)
                || !matches!(r.scheme(), "http" | "https")
                || !r.username().is_empty()
                || r.password().is_some()
            {
                return Err("Invalid referrer".into());
            }
        }
        if self.headers.chars().count() > 32768
            || self.headers.lines().any(|line| {
                line.contains(char::is_control)
                    || !line.split_once(':').is_some_and(|(key, _)| {
                        matches!(
                            key.to_ascii_lowercase().as_str(),
                            "cookie" | "referer" | "user-agent"
                        )
                    })
            })
        {
            return Err("Invalid headers".into());
        }
        Ok(())
    }
}

fn registration() -> Answer<Option<PathBuf>> {
    match RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(REGISTRY)
        .and_then(|k| k.get_value::<String, _>(""))
    {
        Ok(path) => Ok(Some(path.into())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(err(e)),
    }
}

fn register_all(path: &Path) -> Answer<()> {
    let registry = RegKey::predef(HKEY_CURRENT_USER);
    let value = path.to_str().ok_or("Invalid manifest path")?;
    for key in std::iter::once(REGISTRY).chain(OTHER_REGISTRIES) {
        registry
            .create_subkey(key)
            .map_err(err)?
            .0
            .set_value("", &value)
            .map_err(err)?;
    }
    Ok(())
}

/// Register the native host for the current user on startup, so nothing has to be done by hand.
/// An existing registration that points at a live manifest from another install is left alone.
pub fn auto_register(root: &Path) {
    let path = root.join("chrome-host.json");
    let result = (|| -> Answer<()> {
        let current = registration()?;
        let foreign = current.as_ref().is_some_and(|p| p != &path && p.exists());
        if foreign {
            return Ok(());
        }
        let wanted = manifest()?;
        if fs::read(&path).ok().as_deref() != Some(wanted.as_slice()) {
            replace(&path, &wanted)?;
        }
        register_all(&path)
    })();
    let _ = result;
}

fn manifest() -> Answer<Vec<u8>> {
    serde_json::to_vec(&serde_json::json!({
        "name": HOST, "description": "S Download Manager", "type": "stdio",
        "path": env::current_exe().map_err(err)?, "allowed_origins": [ORIGIN],
    }))
    .map_err(err)
}

fn replace(path: &Path, bytes: &[u8]) -> Answer<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes).map_err(err)?;
    fs::rename(tmp, path).map_err(err)
}

// Chrome starts one process per sendNativeMessage. Hold a separate lock across
// read-modify-rename so concurrent sends and desktop approvals cannot race.
fn chrome_lock(root: &Path) -> Answer<fs::File> {
    let lock = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join("chrome.lock"))
        .map_err(err)?;
    lock.lock().map_err(err)?;
    Ok(lock)
}

fn read_list<T: serde::de::DeserializeOwned>(path: &Path) -> Answer<Vec<T>> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(err),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(err(e)),
    }
}

fn inbox(
    root: &Path,
    update: impl FnOnce(&mut Vec<Request>) -> Answer<()>,
) -> Answer<Vec<Request>> {
    let _lock = chrome_lock(root)?;
    let path = root.join("chrome-inbox.json");
    let mut pending = read_list(&path)?;
    update(&mut pending)?;
    replace(&path, &serde_json::to_vec(&pending).map_err(err)?)?;
    Ok(pending)
}

#[derive(Serialize, Deserialize)]
struct Bypass {
    url: String,
    until: u64,
}

// Caller holds chrome.lock.
fn bypass(root: &Path, url: &str, insert: bool) -> Answer<bool> {
    let path = root.join("chrome-bypass.json");
    let mut entries: Vec<Bypass> = read_list(&path)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(err)?
        .as_secs();
    let before = entries.len();
    let mut hit = false;
    entries.retain(|e| {
        if e.until <= now {
            return false;
        }
        if e.url == url {
            hit = true;
            return false;
        }
        true
    });
    if insert {
        entries.push(Bypass {
            url: url.into(),
            until: now + 120,
        })
    }
    if insert || entries.len() != before {
        replace(&path, &serde_json::to_vec(&entries).map_err(err)?)?
    }
    Ok(hit)
}

#[derive(Default, Serialize)]
struct Reply {
    ok: bool,
    types: String,
    bypass: bool,
    min_size: u64,
    #[serde(skip_serializing_if = "String::is_empty")]
    error: String,
}

fn receive(
    mut input: impl Read,
    root: &Path,
    wake: impl FnOnce(&Path) -> Answer<()>,
) -> Answer<Reply> {
    let mut header = [0; 4];
    input.read_exact(&mut header).map_err(err)?;
    let len = u32::from_le_bytes(header);
    if !(1..=65536).contains(&len) {
        return Err("Invalid message size".into());
    }
    let mut bytes = vec![0; len as usize];
    input.read_exact(&mut bytes).map_err(err)?;
    let mut reply = Reply {
        ok: true,
        ..Default::default()
    };
    let path = root.join("queue.json");
    if path.exists() {
        let queue: serde_json::Value =
            serde_json::from_slice(&fs::read(path).map_err(err)?).map_err(err)?;
        reply.types = queue["prefs"]["capture_types"]
            .as_str()
            .unwrap_or_default()
            .into();
        reply.min_size = queue["prefs"]["capture_min_size"]
            .as_u64()
            .unwrap_or_default()
            .saturating_mul(1024);
    }
    if serde_json::from_slice::<serde_json::Value>(&bytes).map_err(err)?
        == serde_json::json!({"ping":true})
    {
        return Ok(reply);
    }
    let request: Request = serde_json::from_slice(&bytes).map_err(err)?;
    request.validate()?;
    let _lock = chrome_lock(root)?;
    if bypass(root, &request.url, false)? {
        reply.bypass = true;
        return Ok(reply);
    }
    let path = root.join("chrome-inbox.json");
    let mut pending: Vec<Request> = read_list(&path)?;
    let fresh = !pending.iter().any(|p| p.url == request.url);
    if fresh {
        if pending.len() >= 32 {
            return Err("Inbox full".into());
        }
        pending.push(request);
        replace(&path, &serde_json::to_vec(&pending).map_err(err)?)?;
    }
    if let Err(e) = wake(root) {
        if fresh {
            pending.pop();
            replace(&path, &serde_json::to_vec(&pending).map_err(err)?)?;
        }
        return Err(e);
    }
    Ok(reply)
}

fn wake(root: &Path) -> Answer<()> {
    use std::{
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    use windows_sys::Win32::System::Threading::{CREATE_BREAKAWAY_FROM_JOB, DETACHED_PROCESS};
    let lock = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join("queue.lock"))
        .map_err(err)?;
    match lock.try_lock() {
        Err(fs::TryLockError::WouldBlock) => return Ok(()),
        Err(e) => return Err(err(e)),
        Ok(()) => drop(lock),
    }
    let mut cmd = Command::new(env::current_exe().map_err(err)?);
    cmd.arg("--capture")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd.creation_flags(DETACHED_PROCESS | CREATE_BREAKAWAY_FROM_JOB)
        .spawn()
        .or_else(|_| cmd.creation_flags(DETACHED_PROCESS).spawn())
        .map_err(err)?;
    Ok(())
}

pub fn run_host() -> bool {
    let Some(arg) = env::args_os().nth(1) else {
        return false;
    };
    if !arg.to_string_lossy().starts_with("chrome-extension://") {
        return false;
    }
    let result = (|| -> Answer<Reply> {
        let path = registration()?.ok_or("Not installed")?;
        if arg != ORIGIN || fs::read(&path).map_err(err)? != manifest()? {
            return Err("Invalid origin or host".into());
        }
        receive(
            io::stdin().lock(),
            &crate::queue::data_root().map_err(err)?,
            wake,
        )
    })();
    let reply = result.unwrap_or_else(|error| Reply {
        error: error.chars().take(200).collect(),
        ..Default::default()
    });
    let body = serde_json::to_string(&reply).unwrap();
    let mut output = io::stdout().lock();
    let _ = output
        .write_all(&(body.len() as u32).to_le_bytes())
        .and_then(|_| output.write_all(body.as_bytes()))
        .and_then(|_| output.flush());
    true
}

#[derive(Serialize)]
pub struct Status {
    installed: bool,
    pending: Vec<String>,
    streams: Vec<String>,
}

#[derive(Default)]
struct Options {
    ytdlp_format: Option<String>,
    name: Option<String>,
    dir: Option<PathBuf>,
    mode: Option<String>,
    queue: Option<String>,
    paused: Option<bool>,
    auto: Option<bool>,
}

impl Request {
    fn id(&self) -> String {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        self.url.hash(&mut h);
        h.finish().to_string()
    }

    fn job(&self, state: &crate::queue::Queue, opts: Options) -> Answer<Job> {
        self.validate()?;
        let headers = self.headers();
        // The capture dialog defaults private requests to adaptive HTTP.
        let mode = if self.site_video {
            "ytdlp".into()
        } else if self.stream && matches!(opts.mode.as_deref(), None | Some("adaptive")) {
            "stream".into()
        } else {
            opts.mode.unwrap_or_else(|| if !headers.is_empty() {
                "adaptive".into()
            } else {
                state.prefs.mode.clone()
            })
        };
        if !matches!(
            mode.as_str(),
            "auto" | "adaptive" | "http" | "multi" | "stream" | "torrent" | "ytdlp"
        ) {
            return Err("Invalid mode".into());
        }
        let mut name = opts.name.unwrap_or_else(|| self.filename.clone());
        if !valid_name(&name) {
            return Err("Invalid filename".into());
        }
        if name.is_empty() {
            let url = url::Url::parse(&self.url).map_err(err)?;
            name = url
                .path_segments()
                .and_then(|mut p| p.next_back())
                .unwrap_or_default()
                .into();
            if mode == "stream" {
                name.push_str(".mp4")
            }
        }
        Ok(Job {
            source: self.url.clone(),
            ytdlp_format: opts.ytdlp_format.unwrap_or_default(),
            stream_video_id: self.stream_video_id,
            stream_audio_id: self.stream_audio_id,
            headers,
            mode,
            name: crate::queue::clean(&name),
            dir: opts.dir.unwrap_or_else(|| state.dir.clone()),
            queue: opts.queue.unwrap_or_default(),
            limit: state.prefs.limit,
            ..Default::default()
        })
    }
}

fn decide(root: &Path, q: &Shared, op: &str, source: &str, opts: Options) -> Answer<Vec<Request>> {
    inbox(root, |pending| {
        let index = pending
            .iter()
            .position(|p| p.url == source)
            .ok_or("Request expired")?;
        let request = pending.remove(index);
        match op {
            "approve" => {
                let mut state = q.lock().unwrap();
                let paused = opts.paused;
                let auto = opts.auto;
                let job = request.job(&state, opts)?;
                if job.mode == "ytdlp" && !crate::ytdlp::valid_format(&job.ytdlp_format) {
                    return Err("Chọn chất lượng trong cửa sổ video / Choose quality in the video window".into());
                }
                state.change(|s| {
                    if !s.add(job, paused)? {
                        return Err("Đã có trong hàng đợi / Already in queue".into());
                    }
                    if let Some(value) = auto {
                        s.prefs.capture_auto_start = value
                    }
                    Ok(())
                })?;
            }
            "bypass" => {
                request.validate()?;
                bypass(root, source, true)?;
                let url: Vec<u16> = source.encode_utf16().chain([0]).collect();
                let open: Vec<u16> = "open".encode_utf16().chain([0]).collect();
                let code = unsafe {
                    windows_sys::Win32::UI::Shell::ShellExecuteW(
                        std::ptr::null_mut(),
                        open.as_ptr(),
                        url.as_ptr(),
                        std::ptr::null(),
                        std::ptr::null(),
                        1,
                    )
                } as isize;
                if code <= 32 {
                    bypass(root, source, false)?;
                    return Err(format!("Open browser: {code}"));
                }
            }
            "reject" => (),
            _ => return Err("Invalid operation".into()),
        }
        Ok(())
    })
}

pub fn enqueue(root: &Path, url: &str) -> Answer<()> {
    let request: Request =
        serde_json::from_value(serde_json::json!({"url":url,"capture":true})).map_err(err)?;
    request.validate()?;
    inbox(root, |pending| {
        if !pending.iter().any(|r| r.url == url) {
            if pending.len() >= 32 {
                return Err("Inbox full".into());
            }
            pending.push(request);
        }
        Ok(())
    })
    .map(|_| ())
}

pub fn watch(app: tauri::AppHandle, root: PathBuf, q: Shared) {
    std::thread::spawn(move || {
        let path = root.join("chrome-inbox.json");
        let mut seen = std::collections::HashSet::<String>::new();
        let mut stamp = None;
        loop {
            std::thread::sleep(Duration::from_millis(400));
            let Ok(modified) = fs::metadata(&path).and_then(|m| m.modified()) else {
                continue;
            };
            if stamp == Some(modified) {
                continue;
            }
            let Ok(requests) = read_list::<Request>(&path) else {
                continue;
            };
            stamp = Some(modified);
            seen.retain(|id| {
                if requests.iter().any(|r| r.id() == *id) {
                    // A popup the user closed must open again when the same link is sent again.
                    return app.get_webview_window(&format!("capture-{id}")).is_some();
                }
                if let Some(w) = app.get_webview_window(&format!("capture-{id}")) {
                    let _ = w.destroy();
                }
                false
            });
            let mut count = app
                .webview_windows()
                .keys()
                .filter(|k| k.starts_with("capture-"))
                .count();
            for r in requests {
                let id = r.id();
                if seen.contains(&id) || r.validate().is_err() {
                    continue;
                }
                let auto = q.lock().unwrap().prefs.capture_auto_start;
                if !r.site_video && (auto || crate::desktop::is_silent())
                    && decide(
                        &root,
                        &q,
                        "approve",
                        &r.url,
                        Options {
                            paused: Some(false),
                            ..Default::default()
                        },
                    )
                    .is_ok()
                {
                    let state = q.lock().unwrap();
                    if let Some(j) = state.jobs.first() {
                        crate::desktop::notify(&j.name, true)
                    }
                    continue;
                }
                if count >= 5 {
                    stamp = None;
                    break;
                }
                let url = tauri::WebviewUrl::App(format!("capture.html?id={id}").into());
                match tauri::WebviewWindowBuilder::new(&app, format!("capture-{id}"), url)
                    .title("S Download Manager")
                    .inner_size(570., 495.)
                    .center()
                    .always_on_top(true)
                    .focused(true)
                    .build()
                {
                    Ok(w) => {
                        // Closing the popup with the title-bar X counts as Cancel, so the link
                        // does not linger in the inbox. After a decision the entry is gone already.
                        let (root, q, url) = (root.clone(), q.clone(), r.url.clone());
                        w.on_window_event(move |e| {
                            if matches!(e, tauri::WindowEvent::Destroyed) {
                                let _ = decide(&root, &q, "reject", &url, Options::default());
                            }
                        });
                        seen.insert(id);
                        count += 1;
                        let _ = w.set_focus();
                    }
                    Err(_) => stamp = None,
                }
            }
        }
    });
}

pub(crate) fn video_headers(q: &Shared, id: &str, url: &str) -> Answer<String> {
    let request = lookup(q, id)?;
    if request.url != url {
        return Err("Request expired".into());
    }
    Ok(request.headers())
}

fn lookup(q: &Shared, id: &str) -> Answer<Request> {
    let path = q.lock().unwrap().path.with_file_name("chrome-inbox.json");
    let r = read_list::<Request>(&path)?
        .into_iter()
        .find(|r| r.id() == id)
        .ok_or("Request expired")?;
    r.validate()?;
    Ok(r)
}

#[tauri::command]
pub fn capture_info(
    q: tauri::State<Shared>,
    id: String,
    name: Option<String>,
    dir: Option<PathBuf>,
) -> Answer<serde_json::Value> {
    let r = lookup(&q, &id)?;
    let state = q.lock().unwrap();
    let mut job = r.job(
        &state,
        Options {
            name,
            dir,
            ..Default::default()
        },
    )?;
    if !job.dir.is_absolute() {
        return Err("Invalid folder".into());
    }
    let base = job.dir.clone();
    crate::organize::classify(&mut job, &state.dir);
    let suggestion = job.dir.clone();
    if !state.prefs.organize {
        job.dir = base
    }
    let duplicate = state
        .jobs
        .iter()
        .any(|j| j.dir == job.dir && j.name.eq_ignore_ascii_case(&job.name));
    let queues: Vec<_> = state.prefs.queues.iter().map(|l| l.name.clone()).collect();
    drop(state);
    Ok(
        serde_json::json!({"url":r.url,"site_video":r.site_video,"size":r.size,"mime":r.mime,"referrer":r.referrer,"suggested":!r.filename.is_empty(),
        "name":job.name,"suggestion":suggestion,"dir":job.dir,"mode":job.mode,"private":!job.headers.is_empty(),"queues":queues,
        "duplicate":duplicate||job.dir.join(&job.name).exists()}),
    )
}

#[tauri::command]
pub async fn probe(q: tauri::State<'_, Shared>, id: String) -> Answer<serde_json::Value> {
    let r = lookup(&q, &id)?;
    tauri::async_runtime::spawn_blocking(move || probe_request(r))
        .await
        .map_err(err)?
}

fn probe_request(r: Request) -> Answer<serde_json::Value> {
    let headers = r.headers();
    let mut cfg = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(8)));
    if !headers.is_empty() {
        cfg = cfg.max_redirects(0)
    }
    let agent: ureq::Agent = cfg.build().into();
    let send = |head: bool| {
        let mut req = if head {
            agent.head(&r.url)
        } else {
            agent.get(&r.url).header("Range", "bytes=0-0")
        };
        for line in headers.lines() {
            let (key, value) = line.split_once(':').ok_or("Invalid header")?;
            req = req.header(key, value.trim());
        }
        req.header("Accept-Encoding", "identity").call().map_err(err)
    };
    let res = match send(false) {
        Err(_) if r.size == 0 => send(true)?,
        result => result?,
    };
    if !res.status().is_success() {
        return Err("Probe failed".into());
    }
    let header = |key: &str| {
        res.headers()
            .get(key)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
    };
    let partial = res.status().as_u16() == 206;
    let size = if partial {
        header("content-range")
            .rsplit('/')
            .next()
            .unwrap_or_default()
    } else {
        header("content-length")
    };
    let name = header("content-disposition")
        .split(';')
        .filter_map(|p| p.trim().split_once('='))
        .find(|(k, _)| k.eq_ignore_ascii_case("filename"))
        .map(|(_, v)| v.trim_matches('"'))
        .filter(|n| valid_name(n));
    Ok(serde_json::json!({
        "size":size.parse::<u64>().ok(),
        "name":name,
        "resume":partial||header("accept-ranges").eq_ignore_ascii_case("bytes")
    }))
}

#[tauri::command]
pub fn native_bridge(
    q: tauri::State<Shared>,
    op: String,
    ytdlp_format: Option<String>,
    source: Option<String>,
    name: Option<String>,
    dir: Option<PathBuf>,
    mode: Option<String>,
    queue: Option<String>,
    paused: Option<bool>,
    auto: Option<bool>,
) -> Answer<Status> {
    let root = q.lock().unwrap().path.with_file_name("");
    let path = root.join("chrome-host.json");
    let current = registration()?;
    let registry = RegKey::predef(HKEY_CURRENT_USER);
    let pending = match op.as_str() {
        "install" => {
            if current.as_ref().is_some_and(|p| p != &path) {
                return Err("Another Chrome host owns this registration".into());
            }
            replace(&path, &manifest()?)?;
            register_all(&path)?;
            None
        }
        "uninstall" => {
            if current.as_ref() == Some(&path) {
                registry.delete_subkey(REGISTRY).map_err(err)?;
                for key in OTHER_REGISTRIES {
                    let _ = registry.delete_subkey(key);
                }
                if path.exists() {
                    fs::remove_file(&path).map_err(err)?;
                }
            }
            None
        }
        "approve" | "reject" | "bypass" => Some(decide(
            &root,
            &q,
            &op,
            &source.ok_or("Missing URL")?,
            Options {
                name,
                dir,
                mode,
                ytdlp_format,
                queue,
                paused,
                auto,
            },
        )?),
        "status" => None,
        _ => return Err("Invalid operation".into()),
    };
    let list = root.join("chrome-inbox.json");
    let requests = match pending {
        Some(items) => items,
        None => read_list(&list)?,
    };
    Ok(Status {
        installed: registration()? == Some(path.clone())
            && fs::read(path).ok() == Some(manifest()?),
        streams: requests
            .iter()
            .filter(|p| p.stream)
            .map(|p| p.url.clone())
            .collect(),
        pending: requests.into_iter().map(|p| p.url).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approve_capture() {
        let root = env::temp_dir().join(format!("capture-{}", getrandom::u64().unwrap()));
        fs::create_dir(&root).unwrap();
        let path = root.join("queue.json");
        let state = crate::queue::Queue::load(path.clone(), root.clone()).unwrap();
        let q = std::sync::Arc::new(std::sync::Mutex::new(state));
        let video: Request = serde_json::from_str(
            r#"{"url":"https://example.org/video.mpd","site_video":true,"headers":"Cookie: secret"}"#,
        ).unwrap();
        {
            let mut state = q.lock().unwrap().clone();
            let job = video.job(&state, Options {
                name: Some("demo.mp4".into()),
                ytdlp_format: Some("137+140".into()),
                ..Default::default()
            }).unwrap();
            assert!(state.add(job, Some(true)).unwrap());
            assert_eq!(state.jobs[0].mode, "ytdlp");
            let restored: Job = serde_json::from_value(serde_json::to_value(&state.jobs[0]).unwrap()).unwrap();
            assert_eq!(restored.ytdlp_format, "137+140");
        }
        let mut stream: Request = serde_json::from_str(
            r#"{"url":"https://example.org/a.mpd","stream":true,"stream_video_id":2,"stream_audio_id":0,"headers":"Cookie: secret"}"#,
        ).unwrap();
        let job = stream
            .job(
                &q.lock().unwrap(),
                Options {
                    mode: Some("adaptive".into()),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(job.mode, "stream");
        assert_eq!(
            (job.stream_video_id, job.stream_audio_id),
            (Some(2), Some(0))
        );
        stream.stream = false;
        assert!(stream.validate().is_err());
        stream.stream = true;
        stream.stream_audio_id = Some(512);
        assert!(stream.validate().is_err());
        let source = "https://example.org/a";
        fs::write(root.join("chrome-inbox.json"),r#"[{"url":"https://example.org/a","headers":"Cookie: secret","referrer":"https://example.org/"}]"#).unwrap();
        fs::write(root.join("a.zip"), b"existing").unwrap();
        decide(
            &root,
            &q,
            "approve",
            source,
            Options {
                name: Some("a.zip".into()),
                paused: Some(true),
                auto: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        let state = q.lock().unwrap();
        let job = &state.jobs[0];
        assert!(state.prefs.capture_auto_start && job.private_headers);
        assert_eq!(job.name, "a (1).zip");
        assert_eq!(job.status, "paused");
        assert_eq!(job.headers, "Cookie: secret\nReferer: https://example.org/");
        assert!(!fs::read_to_string(path).unwrap().contains("secret"));
        assert!(
            read_list::<Request>(&root.join("chrome-inbox.json"))
                .unwrap()
                .is_empty()
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn inbox_frames() {
        let dir = env::temp_dir().join(format!("native-{}", getrandom::u64().unwrap()));
        fs::create_dir(&dir).unwrap();
        let send = |s: &str| {
            let mut data = (s.len() as u32).to_le_bytes().to_vec();
            data.extend(s.as_bytes());
            receive(&*data, &dir, |_| Ok(()))
        };
        assert!(receive(&u32::MAX.to_le_bytes()[..], &dir, |_| Ok(())).is_err());
        assert!(send(r#"{"url":"file:///private"}"#).is_err());
        assert!(send(r#"{"url":"https://x:y@example.org/"}"#).is_err());
        assert!(send(r#"{"url":"https://example.org/","headers":"private"}"#).is_err());
        fs::write(
            dir.join("queue.json"),
            r#"{"prefs":{"capture_types":"zip,mp4","capture_min_size":5}}"#,
        )
        .unwrap();
        let ping = send(r#"{"ping":true}"#).unwrap();
        assert_eq!(ping.types, "zip,mp4");
        assert_eq!(ping.min_size, 5120);
        let url = "https://example.org/video";
        let message=serde_json::json!({"url":url,"capture":true,"stream":true,"filename":"v.mp4","size":22,"mime":"video/mp4","referrer":"https://example.org/","headers":"Cookie: a=b\r\nUser-Agent: Test\nReferer: https://x.org/"}).to_string();
        fs::write(
            dir.join("chrome-bypass.json"),
            serde_json::json!([{"url":url,"until":1}]).to_string(),
        )
        .unwrap();
        assert!(!bypass(&dir, url, false).unwrap());
        bypass(&dir, url, true).unwrap();
        assert!(send(&message).unwrap().bypass);
        assert!(!dir.join("chrome-inbox.json").exists());
        let frame = message.clone() + &" ".repeat(65536 - message.len());
        assert!(send(&format!("{frame} ")).is_err());
        assert!(!send(&frame).unwrap().bypass);
        for (field, value) in [
            ("url", "https://example.org/#frag"),
            ("filename", "../a"),
            ("filename", "a:b"),
            ("filename", &"x".repeat(256)),
            ("referrer", "file:///a"),
            ("referrer", "https://a/\nX: y"),
            ("mime", &"a".repeat(256)),
            ("headers", "Authorization: secret"),
            ("headers", "Cookie: abc\rX: b"),
            ("headers", "Cookie: a\tb"),
            ("headers", &format!("Cookie: {}", "x".repeat(32768))),
            ("other", "x"),
        ] {
            assert!(
                send(&serde_json::json!({"url":url,(field):value}).to_string()).is_err(),
                "{field}"
            );
        }
        for _ in 0..2 {
            send(r#"{"url":"https://example.org/video","stream":true}"#).unwrap();
        }
        let entries = inbox(&dir, |_| Ok(())).unwrap();
        assert_eq!(entries.len(), 1);
        assert!(entries[0].stream);
        std::thread::scope(|scope| {
            for i in 0..31 {
                let send = &send;
                scope.spawn(move || {
                    send(&format!(r#"{{"url":"https://example.org/{i}"}}"#)).unwrap()
                });
            }
        });
        assert!(send(r#"{"url":"https://example.org/full"}"#).is_err());
        assert_eq!(inbox(&dir, |_| Ok(())).unwrap().len(), 32);
        fs::remove_dir_all(dir).unwrap()
    }
}
