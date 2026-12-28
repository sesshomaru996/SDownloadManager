use crate::{
    queue::{Answer, Job, Shared, err},
    transfer::{guard, update},
};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU8, Ordering::SeqCst};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use tauri::Emitter;

fn on_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .filter(|p| p.is_absolute())
        .map(|p| p.join(name))
        .find(|p| p.is_file())
}

pub(crate) static QUEUE: std::sync::OnceLock<Shared> = std::sync::OnceLock::new();

fn locate(dir: &Path, custom: &Path, name: &str) -> Option<(PathBuf, &'static str)> {
    if custom.is_absolute()
        && custom
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        && custom.is_file()
    {
        return Some((custom.into(), "prefs"));
    }
    let installed = dir.join(name);
    if installed.is_file() {
        return Some((installed, "tools"));
    }
    if name == "ffmpeg.exe"
        && let Ok(exe) = std::env::current_exe()
    {
        let bundled = exe.with_file_name(name);
        if bundled.is_file() {
            return Some((bundled, "tools"));
        }
    }
    on_path(name).map(|p| (p, "path"))
}

fn paths(q: &Shared) -> (PathBuf, PathBuf, PathBuf) {
    let s = q.lock().unwrap();
    (
        s.path.with_file_name("tools"),
        s.prefs.ytdlp_path.clone(),
        s.prefs.ffmpeg_path.clone(),
    )
}

pub(crate) fn ffmpeg() -> Option<PathBuf> {
    let (dir, _, custom) = match QUEUE.get() {
        Some(q) => paths(q),
        None => (
            crate::queue::data_root().ok()?.join("tools"),
            PathBuf::new(),
            PathBuf::new(),
        ),
    };
    locate(&dir, &custom, "ffmpeg.exe").map(|(p, _)| p)
}

fn status(dir: &Path, yt: &Path, ff: &Path) -> Value {
    let info = |custom: &Path, name: &str, arg: &str| {
        locate(dir, custom, name).map(|(path, source)| {
            let mut cmd = Command::new(&path);
            cmd.creation_flags(0x08000000).arg(arg);
            let output = execute(cmd, None, 5).ok();
            let version = output.as_deref().and_then(|s| s.lines().next());
            json!({"path":path,"source":source,"version":version})
        })
    };
    json!({
        "ytdlp": info(yt, "yt-dlp.exe", "--version"),
        "ffmpeg": info(ff, "ffmpeg.exe", "-version"),
        "node": on_path("node.exe").is_some(),
        "deno": on_path("deno.exe").is_some()
    })
}

#[tauri::command]
pub async fn tool_status(q: tauri::State<'_, Shared>) -> Answer<Value> {
    let (dir, yt, ff) = paths(&q);
    tauri::async_runtime::spawn_blocking(move || status(&dir, &yt, &ff))
        .await
        .map_err(err)
}

fn command(q: &Shared, headers: &str) -> Answer<Command> {
    let (dir, yt, ff) = paths(q);
    let (exe, _) = locate(&dir, &yt, "yt-dlp.exe").ok_or("YTDLP_MISSING")?;
    let mut cmd = Command::new(exe);
    cmd.creation_flags(0x08000000).args([
        "--ignore-config",
        "--no-playlist",
        "--no-color",
        "--encoding",
        "utf-8",
    ]);
    if on_path("deno.exe").is_none() && on_path("node.exe").is_some() {
        cmd.args(["--js-runtimes", "node"]);
    }
    if let Some((path, _)) = locate(&dir, &ff, "ffmpeg.exe") {
        cmd.arg("--ffmpeg-location").arg(path);
    }
    for line in headers.lines() {
        let (key, _) = line.split_once(':').ok_or("Invalid header")?;
        if line.contains(char::is_control)
            || !matches!(
                key.to_ascii_lowercase().as_str(),
                "cookie" | "user-agent" | "referer"
            )
        {
            return Err("Invalid video header".into());
        }
        cmd.args(["--add-header", line]);
    }
    Ok(cmd)
}

fn execute(mut cmd: Command, job: Option<(&Shared, u64)>, timeout: u64) -> Answer<String> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(err)?;
    let tree = guard(&child).map_err(|e| {
        let _ = child.kill();
        let _ = child.wait();
        err(e)
    })?;
    let start = Instant::now();
    let mut out = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let errors = thread::spawn(move || BufReader::new(stderr).lines().map_while(Result::ok).last());
    let shared = job.map(|(q, id)| (q.clone(), id));
    let reader = thread::spawn(move || -> Answer<String> {
        let mut data = String::new();
        if let Some((q, id)) = shared {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                let Some(fields) = line.strip_prefix("sdm:") else {
                    continue;
                };
                let mut values = fields
                    .split(':')
                    .map(|s| s.parse::<f64>().unwrap_or_default() as u64);
                let _ = update(&q, id, |j| {
                    j.stage = "downloading".into();
                    j.bytes = values.next().unwrap_or_default();
                    j.total = values
                        .next()
                        .unwrap_or_default()
                        .max(values.next().unwrap_or_default());
                    j.speed = values.next().unwrap_or_default();
                    j.peak_speed = j.peak_speed.max(j.speed);
                });
            }
        } else {
            out.read_to_string(&mut data).map_err(err)?;
        }
        Ok(data)
    });
    let status = loop {
        if let Some(status) = child.try_wait().map_err(err)? {
            break status;
        }
        if let Some((q, id)) = job {
            update(q, id, |_| {})?;
        } else if start.elapsed() >= Duration::from_secs(timeout) {
            return Err(format!("yt-dlp: Hết thời gian / Timed out ({timeout}s)"));
        }
        thread::sleep(Duration::from_millis(150));
    };
    drop(tree);
    if !status.success() {
        let message = errors
            .join()
            .ok()
            .flatten()
            .unwrap_or_else(|| status.to_string());
        return Err(format!(
            "yt-dlp: {}",
            message.chars().take(350).collect::<String>()
        ));
    }
    reader.join().map_err(|_| "yt-dlp output")?
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
}

pub(crate) fn valid_format(format: &str) -> bool {
    format.split('+').count() <= 2 && format.split('+').all(valid_id)
}

fn compact(data: &str) -> Answer<Value> {
    let info: Value = serde_json::from_str(data).map_err(err)?;
    let entries = info["formats"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(std::slice::from_ref(&info));
    let formats: Vec<_> = entries.iter().filter_map(|f| {
            let id = f["format_id"].as_str()?;
            let ext = f["ext"].as_str()?;
            let audio_only = matches!(ext, "m4a" | "mp3" | "aac" | "opus" | "ogg" | "flac" | "wav");
            let container = matches!(ext, "mp4" | "webm" | "mkv" | "mov" | "flv" | "ts" | "m4v" | "avi");
            if !valid_id(id) || f["has_drm"] == true || !(container || audio_only) {
                return None;
            }
            let video = f["vcodec"] != "none" && !audio_only;
            let audio = f["acodec"] != "none";
            (video || audio).then(|| json!({
                "id":id,"ext":ext,"height":f["height"],"width":f["width"],"resolution":f["resolution"],
                "fps":f["fps"],"vcodec":f["vcodec"],"acodec":f["acodec"],"has_video":video,"has_audio":audio,
                "size":f["filesize"].as_u64().or_else(|| f["filesize_approx"].as_u64()),"tbr":f["tbr"]
            }))
        }).collect();
    if formats.is_empty() {
        return Err("Không có định dạng phù hợp / No usable formats".into());
    }
    Ok(
        json!({"title":info["title"],"thumbnail":info["thumbnail"],"duration":info["duration"],"formats":formats,"ffmpeg":ffmpeg().is_some()}),
    )
}

#[tauri::command]
pub async fn probe_video(
    q: tauri::State<'_, Shared>,
    url: String,
    id: Option<String>,
    headers: Option<String>,
) -> Answer<Value> {
    if !matches!(
        url::Url::parse(&url).map_err(err)?.scheme(),
        "http" | "https"
    ) {
        return Err("Invalid URL".into());
    }
    let headers = match id {
        Some(id) => crate::native::video_headers(&q, &id, &url)?,
        None => headers.unwrap_or_default(),
    };
    let mut cmd = command(&q, &headers)?;
    cmd.args(["-J", "--", &url]);
    tauri::async_runtime::spawn_blocking(move || compact(&execute(cmd, None, 60)?))
        .await
        .map_err(err)?
}

fn download_args(cmd: &mut Command, j: &Job, dir: &Path) -> Answer<()> {
    let format = &j.ytdlp_format;
    if !valid_format(format) {
        return Err("Invalid video format".into());
    }
    let container = if j.name.to_ascii_lowercase().ends_with(".mp4") {
        "mp4"
    } else {
        "mkv"
    };
    const PROGRESS: &str = concat!(
        "download:sdm:%(progress.downloaded_bytes)s:%(progress.total_bytes)s:",
        "%(progress.total_bytes_estimate)s:%(progress.speed)s"
    );
    cmd.args([
        "-f",
        format,
        "--merge-output-format",
        container,
        "--newline",
        "--progress",
        "--progress-template",
        PROGRESS,
        "-P",
    ])
    .arg(dir)
    .args(["-o", "media.%(ext)s", "--", &j.source]);
    Ok(())
}

pub fn download(q: &Shared, j: &Job, part: &Path) -> Answer<()> {
    if part.is_file() {
        return Ok(());
    }
    let dir = part.with_extension("ytdlp");
    if dir.is_symlink() {
        return Err("Invalid temporary folder".into());
    }
    let mut cmd = command(q, &j.headers)?;
    download_args(&mut cmd, j, &dir)?;
    execute(cmd, Some((q, j.id)), 0)?;
    let file = dir.join("media").with_extension(
        Path::new(&j.name)
            .extension()
            .ok_or("Missing video extension")?,
    );
    if file.is_symlink() || !file.is_file() {
        return Err("yt-dlp: Unexpected output format".into());
    }
    let size = file.metadata().map_err(err)?.len();
    if size == 0 {
        return Err("Empty video".into());
    }
    fs::rename(file, part).map_err(err)?;
    let _ = fs::remove_dir(dir);
    update(q, j.id, |job| {
        job.bytes = size;
        job.total = size;
    })
}

#[test]
fn formats_and_download_arguments() {
    let data = compact(r#"{"title":"demo","formats":[{"format_id":"sb","ext":"mhtml"},{"format_id":"137","ext":"mp4","acodec":"none","height":1080,"filesize_approx":300},{"format_id":"140","ext":"m4a","vcodec":"none"},{"format_id":"18","ext":"mp4","vcodec":"avc1","acodec":"mp4a"}]}"#).unwrap();
    let f = data["formats"].as_array().unwrap();
    assert_eq!(f.len(), 3);
    assert_eq!(f[0]["size"], 300);
    assert_eq!(f[0]["has_audio"], false);
    assert_eq!(f[1]["has_video"], false);
    assert_eq!(f[2]["has_audio"], true);
    let mut cmd = Command::new("mock.exe");
    let mut job = Job {
        ytdlp_format: "137+140".into(),
        name: "demo.mp4".into(),
        ..Default::default()
    };
    download_args(&mut cmd, &job, Path::new("out")).unwrap();
    assert_eq!(
        cmd.get_args().take(4).collect::<Vec<_>>(),
        ["-f", "137+140", "--merge-output-format", "mp4"]
    );
    assert!(valid_format("18"));
    assert!(!valid_format(""));
    assert!(!valid_format("18/other"));
    job.ytdlp_format = "a+b+c".into();
    assert!(download_args(&mut cmd, &job, Path::new("out")).is_err());
}
// 0 idle, 1 downloading, 2 cancellation requested
static YT: AtomicU8 = AtomicU8::new(0);
static FF: AtomicU8 = AtomicU8::new(0);

#[tauri::command]
pub fn cancel_tool(tool: String) {
    let state = match tool.as_str() {
        "ffmpeg" => &FF,
        "ytdlp" => &YT,
        _ => return,
    };
    let _ = state.compare_exchange(1, 2, SeqCst, SeqCst);
}

fn check_cancel(state: &AtomicU8) -> Answer<()> {
    if state.load(SeqCst) == 2 {
        return Err("Cancelled".into());
    }
    Ok(())
}

fn validate_exe(path: &Path, minimum: u64) -> Answer<()> {
    let mut file = fs::File::open(path).map_err(err)?;
    let mut magic = [0; 2];
    file.read_exact(&mut magic).map_err(err)?;
    if magic != *b"MZ" || file.metadata().map_err(err)?.len() < minimum {
        return Err("Invalid executable".into());
    }
    Ok(())
}

fn zip_command(dir: &Path, script: &str) -> Answer<std::process::Child> {
    Command::new(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe")
        .creation_flags(0x08000000)
        .current_dir(dir)
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .stdin(Stdio::null())
        .spawn()
        .map_err(err)
}

fn extract_ffmpeg(dir: &Path, state: &AtomicU8) -> Answer<()> {
    let mut child = zip_command(
        dir,
        r#"
        $ErrorActionPreference = 'Stop'
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $zip = [IO.Compression.ZipFile]::OpenRead('ffmpeg.zip.part')
        try {
            foreach ($name in 'ffmpeg.exe','ffprobe.exe') {
                $entries = @($zip.Entries | Where-Object {
                    $_.FullName -cmatch ('^(?!\.{1,2}/)([^/\\:]+/)?bin/' + [regex]::Escape($name) + '$')
                })
                if ($entries.Count -ne 1 -or $entries[0].Length -gt 512MB) { throw 'Invalid FFmpeg archive' }
                [IO.Compression.ZipFileExtensions]::ExtractToFile($entries[0], $name + '.part')
            }
        } finally { $zip.Dispose() }
    "#,
    )?;
    let _tree = guard(&child).map_err(|e| {
        let _ = child.kill();
        err(e)
    })?;
    loop {
        if let Err(e) = check_cancel(state) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
        if let Some(exit) = child.try_wait().map_err(err)? {
            if !exit.success() {
                return Err("Invalid FFmpeg archive".into());
            }
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    let ff = dir.join("ffmpeg.exe.part");
    let probe = dir.join("ffprobe.exe.part");
    validate_exe(&ff, 2)?;
    validate_exe(&probe, 2)?;
    check_cancel(state)?;
    fs::rename(probe, dir.join("ffprobe.exe")).map_err(err)?;
    fs::rename(ff, dir.join("ffmpeg.exe")).map_err(err)
}

fn install(
    dir: PathBuf,
    app: tauri::AppHandle,
    progress: Option<tauri::ipc::Channel<u64>>,
) -> Answer<()> {
    let (tool, state, url, parts): (_, _, _, &[&str]) = if progress.is_some() {
        (
            "ytdlp",
            &YT,
            "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe",
            &["yt-dlp.exe.part"],
        )
    } else {
        (
            "ffmpeg",
            &FF,
            "https://github.com/yt-dlp/FFmpeg-Builds/releases/latest/download/ffmpeg-master-latest-win64-gpl.zip",
            &["ffmpeg.zip.part", "ffmpeg.exe.part", "ffprobe.exe.part"],
        )
    };
    state
        .compare_exchange(0, 1, SeqCst, SeqCst)
        .map_err(|_| "Already installing")?;
    let result = (|| {
        fs::create_dir_all(&dir).map_err(err)?;
        for name in parts {
            let _ = fs::remove_file(dir.join(name));
        }
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .https_only(true)
            .timeout_global(Some(Duration::from_secs(900)))
            .timeout_recv_response(Some(Duration::from_secs(15)))
            .build()
            .into();
        let mut response = agent.get(url).call().map_err(err)?;
        let total = response
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
            .ok_or("Unknown download size")?;
        let tmp = dir.join(parts[0]);
        let mut file = fs::File::create_new(&tmp).map_err(err)?;
        let mut reader = response.body_mut().as_reader();
        let mut buf = [0; 65536];
        let mut done = 0u64;
        let mut last = 0;
        loop {
            check_cancel(state)?;
            let n = reader.read(&mut buf).map_err(err)?;
            if n == 0 {
                break;
            }
            file.write_all(&buf[..n]).map_err(err)?;
            done += n as u64;
            let percent = done * 100 / total.max(1);
            if percent != last {
                let _ = app.emit(
                    "tool-progress",
                    json!({"tool":tool,"done":done,"total":total}),
                );
                if let Some(channel) = &progress {
                    let _ = channel.send(percent);
                }
                last = percent;
            }
        }
        if done != total {
            return Err("Incomplete download".into());
        }
        file.sync_all().map_err(err)?;
        drop(file);
        check_cancel(state)?;
        if progress.is_some() {
            validate_exe(&tmp, 5 * 1024 * 1024)?;
            fs::rename(tmp, dir.join("yt-dlp.exe")).map_err(err)
        } else {
            extract_ffmpeg(&dir, state)
        }
    })();
    for name in parts {
        let _ = fs::remove_file(dir.join(name));
    }
    state.store(0, SeqCst);
    result
}

#[tauri::command]
pub async fn install_ytdlp(
    q: tauri::State<'_, Shared>,
    app: tauri::AppHandle,
    progress: tauri::ipc::Channel<u64>,
) -> Answer<()> {
    let dir = paths(&q).0;
    tauri::async_runtime::spawn_blocking(move || install(dir, app, Some(progress)))
        .await
        .map_err(err)?
}

#[tauri::command]
pub async fn install_ffmpeg(q: tauri::State<'_, Shared>, app: tauri::AppHandle) -> Answer<()> {
    let dir = paths(&q).0;
    tauri::async_runtime::spawn_blocking(move || install(dir, app, None))
        .await
        .map_err(err)?
}

#[test]
fn offline_tools() {
    let root = std::env::temp_dir().join(format!("sdm-tools-{}", getrandom::u64().unwrap()));
    let dir = root.join("tools");
    fs::create_dir_all(&dir).unwrap();
    assert!(
        zip_command(
            &dir,
            r#"
        $ErrorActionPreference = 'Stop'
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $zip = [IO.Compression.ZipFile]::Open('ffmpeg.zip.part','Create')
        foreach ($name in 'bin/ffmpeg.exe','release/bin/ffprobe.exe','../evil.exe','../bin/ffmpeg.exe','bin/other.exe') {
            $stream = $zip.CreateEntry($name).Open()
            $stream.WriteByte(77); $stream.WriteByte(90); $stream.Dispose()
        }
        $zip.Dispose()
    "#
        )
        .unwrap()
        .wait()
        .unwrap()
        .success()
    );
    let state = AtomicU8::new(1);
    extract_ffmpeg(&dir, &state).unwrap();
    assert!(!root.join("evil.exe").exists() && !dir.join("other.exe").exists());
    assert_eq!(fs::read(dir.join("ffprobe.exe")).unwrap(), b"MZ");
    let yt = dir.join("yt-dlp.exe");
    fs::write(&yt, b"MZ").unwrap();
    let minimum = 5 * 1024 * 1024;
    assert!(validate_exe(&yt, minimum).is_err());
    fs::File::options()
        .write(true)
        .open(&yt)
        .unwrap()
        .set_len(minimum)
        .unwrap();
    validate_exe(&yt, minimum).unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(&yt)
        .unwrap()
        .write_all(b"XX")
        .unwrap();
    assert!(validate_exe(&yt, minimum).is_err());
    let info = status(&dir, Path::new(""), Path::new(""));
    assert_eq!(info["ffmpeg"]["source"], "tools");
    assert_eq!(info["ytdlp"]["path"], json!(yt));
    assert_eq!(locate(&dir, &yt, "yt-dlp.exe").unwrap().1, "prefs");
    state.store(2, SeqCst);
    assert!(check_cancel(&state).is_err());
    fs::remove_dir_all(root).unwrap();
}
