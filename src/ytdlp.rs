use crate::{
    queue::{Answer, Job, Shared, err},
    transfer::{guard, update},
};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

fn on_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .filter(|p| p.is_absolute())
        .map(|p| p.join(name))
        .find(|p| p.is_file())
}

fn ffmpeg() -> Option<PathBuf> {
    let cmd = crate::transfer::command("ffmpeg");
    let path = Path::new(cmd.get_program());
    if path.is_absolute() {
        Some(path.into())
    } else {
        on_path("ffmpeg.exe")
    }
}

fn command(q: &Shared, headers: &str) -> Answer<Command> {
    let paths = {
        let state = q.lock().unwrap();
        [
            state.prefs.ytdlp_path.clone(),
            state.path.with_file_name("tools").join("yt-dlp.exe"),
        ]
    };
    let exe = paths
        .into_iter()
        .find(|p| p.is_absolute() && p.is_file())
        .or_else(|| on_path("yt-dlp.exe"))
        .ok_or("YTDLP_MISSING")?;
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
    if let Some(path) = ffmpeg() {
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

fn execute(mut cmd: Command, job: Option<(&Shared, u64)>) -> Answer<String> {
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
        } else if start.elapsed() >= Duration::from_secs(60) {
            return Err("yt-dlp: Hết thời gian / Timed out (60s)".into());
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
    tauri::async_runtime::spawn_blocking(move || compact(&execute(cmd, None)?))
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
    execute(cmd, Some((q, j.id)))?;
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

#[tauri::command]
pub async fn install_ytdlp(
    q: tauri::State<'_, Shared>,
    progress: tauri::ipc::Channel<u64>,
) -> Answer<()> {
    let dir = q.lock().unwrap().path.with_file_name("tools");
    tauri::async_runtime::spawn_blocking(move || {
        fs::create_dir_all(&dir).map_err(err)?;
        let dest = dir.join("yt-dlp.exe");
        if dest.exists() {
            return Ok(());
        }
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .https_only(true)
            .timeout_global(Some(Duration::from_secs(300)))
            .build()
            .into();
        let mut response = agent
            .get("https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe")
            .call()
            .map_err(err)?;
        let total = response
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
            .ok_or("Unknown download size")?;
        let tmp = dir.join(format!("yt-dlp-{}.tmp", getrandom::u64().map_err(err)?));
        let mut file = fs::File::create_new(&tmp).map_err(err)?;
        let result = (move || -> Answer<()> {
            let mut reader = response.body_mut().as_reader();
            let mut buf = [0; 65536];
            let mut magic = [0; 2];
            reader.read_exact(&mut magic).map_err(err)?;
            if magic != *b"MZ" {
                return Err("Invalid executable".into());
            }
            file.write_all(&magic).map_err(err)?;
            let mut done = 2;
            let mut last = 0;
            loop {
                let n = reader.read(&mut buf).map_err(err)?;
                if n == 0 {
                    break;
                }
                file.write_all(&buf[..n]).map_err(err)?;
                done += n as u64;
                let percent = done * 100 / total.max(1);
                if percent != last {
                    progress.send(percent).map_err(err)?;
                    last = percent;
                }
            }
            if done != total || done < 2 {
                return Err("Incomplete download".into());
            }
            file.sync_all().map_err(err)
        })()
        .and_then(|_| fs::rename(&tmp, dest).map_err(err));
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    })
    .await
    .map_err(err)?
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
