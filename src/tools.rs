use crate::{queue::*, transfer::*};
use sha1::{Digest, Sha1};
use sha2::Sha256;
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::PathBuf,
};
#[tauri::command]
pub async fn inspect(op: String, input: String, pattern: String) -> Answer<String> {
    tauri::async_runtime::spawn_blocking(move || {
        if op == "regex" {
            let re = regex::Regex::new(&pattern).map_err(err)?;
            return Ok(re
                .find_iter(&input)
                .take(1000)
                .map(|m| format!("{}: {}", m.start(), m.as_str()))
                .collect::<Vec<_>>()
                .join("\n"));
        }
        let url = url::Url::parse(&pattern).map_err(err)?;
        if op != "probe" || !matches!(url.scheme(), "http" | "https") {
            return Err("HTTP(S) only".into());
        }
        let mut results = vec![];
        for proxy in input.lines().map(str::trim).filter(|s| !s.is_empty()) {
            let p = if proxy.contains("://") {
                proxy.to_string()
            } else {
                format!("http://{proxy}")
            };
            let started = std::time::Instant::now();
            let status = ureq::Proxy::new(&p).and_then(|v| {
                let a: ureq::Agent = ureq::Agent::config_builder()
                    .proxy(Some(v))
                    .timeout_global(Some(std::time::Duration::from_secs(5)))
                    .build()
                    .into();
                a.head(url.as_str()).call().map(|r| r.status())
            });
            results.push(format!(
                "{proxy}: {} ({} ms)",
                status.map(|s| s.to_string()).unwrap_or_else(err),
                started.elapsed().as_millis()
            ))
        }
        Ok(results.join("\n"))
    })
    .await
    .map_err(err)?
}
fn bstr(out: &mut Vec<u8>, s: &[u8]) {
    out.extend(format!("{}:", s.len()).as_bytes());
    out.extend(s)
}
fn torrent(path: &PathBuf) -> Answer<Vec<u8>> {
    let mut file = File::open(path).map_err(err)?;
    let size = file.metadata().map_err(err)?.len();
    let mut out = format!("d4:infod6:lengthi{size}e4:name").into_bytes();
    bstr(
        &mut out,
        path.file_name().ok_or("File")?.to_string_lossy().as_bytes(),
    );
    out.extend(b"12:piece lengthi1048576e6:pieces");
    let mut hashes = vec![];
    let mut buf = vec![0; 1048576];
    let mut left = size;
    while left > 0 {
        let n = left.min(buf.len() as u64) as usize;
        file.read_exact(&mut buf[..n]).map_err(err)?;
        hashes.extend(Sha1::digest(&buf[..n]));
        left -= n as u64
    }
    bstr(&mut out, &hashes);
    out.extend(b"ee");
    Ok(out)
}
fn take<'a>(data: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (a, b) = data.split_at_checked(n)?;
    *data = b;
    Some(a)
}
fn item<'a>(data: &mut &'a [u8], depth: u8) -> Option<&'a [u8]> {
    if depth > 64 {
        return None;
    }
    let s = *data;
    match *s.first()? {
        b'd' | b'l' => {
            take(data, 1)?;
            while *data.first()? != b'e' {
                item(data, depth + 1)?;
            }
            take(data, 1)?;
        }
        b'i' => {
            take(data, s.iter().position(|x| *x == b'e')? + 1)?;
        }
        _ => {
            let i = s.iter().position(|x| *x == b':')?;
            let n = std::str::from_utf8(take(data, i)?).ok()?.parse().ok()?;
            take(data, 1)?;
            take(data, n)?;
        }
    }
    Some(&s[..s.len() - data.len()])
}
fn magnet(mut data: &[u8]) -> Option<String> {
    if take(&mut data, 1)? != b"d" {
        return None;
    }
    while *data.first()? != b'e' {
        let k = item(&mut data, 0)?;
        let v = item(&mut data, 0)?;
        if k == b"4:info" && v.starts_with(b"d") {
            return Some(format!(
                "magnet:?xt=urn:btih:{}",
                hex::encode(Sha1::digest(v))
            ));
        }
    }
    None
}
#[tauri::command]
pub fn open_extension() -> Answer<()> {
    let exe = std::env::current_exe().map_err(err)?;
    let mut dir = exe.with_file_name("extension");
    if !dir.join("manifest.json").is_file() {
        // Cargo builds run under target/{debug,release}.
        dir = exe.with_file_name("../../extension");
        if !dir.join("manifest.json").is_file() {
            return Err("Missing extension/manifest.json".into());
        }
    }
    std::process::Command::new("explorer.exe")
        .arg(dir)
        .spawn()
        .map_err(err)?;
    Ok(())
}
#[tauri::command]
pub async fn pick(kind: String) -> Answer<Vec<PathBuf>> {
    let dialog = rfd::AsyncFileDialog::new();
    let files = match kind.as_str() {
        "folder" => dialog.pick_folder().await.map(|f| vec![f]),
        "save" => dialog.save_file().await.map(|f| vec![f]),
        _ => dialog.pick_files().await,
    };
    Ok(files
        .unwrap_or_default()
        .iter()
        .map(|f| f.path().to_owned())
        .collect())
}
#[tauri::command]
pub async fn tool(op: String, files: Vec<PathBuf>, out: PathBuf, input: String) -> Answer<String> {
    tauri::async_runtime::spawn_blocking(move || {
        if op == "list" || op == "remotes" {
            let mut cmd = command("rclone");
            if op == "list" {
                remote(&input)?;
                cmd.args(["lsjson", "--max-depth", "1", &input]);
            } else {
                cmd.arg("listremotes");
            }
            let result = cmd.output().map_err(err)?;
            return if result.status.success() {
                String::from_utf8(result.stdout).map_err(err)
            } else {
                Err(String::from_utf8_lossy(&result.stderr).into_owned())
            };
        }
        if op == "head" {
            let u = url::Url::parse(&input).map_err(err)?;
            if !matches!(u.scheme(), "http" | "https") {
                return Err("HTTP(S) only".into());
            }
            let r = ureq::head(u.as_str())
                .config()
                .timeout_global(Some(std::time::Duration::from_secs(15)))
                .http_status_as_error(false)
                .build()
                .call()
                .map_err(err)?;
            return Ok(format!("{}\n{:#?}", r.status(), r.headers()));
        }
        let path = files.first().ok_or("Chưa chọn tệp")?;
        match op.as_str() {
            "hash" => {
                let mut f = File::open(path).map_err(err)?;
                let mut h = Sha256::new();
                let mut a = Sha1::new();
                let mut buf = [0; 65536];
                loop {
                    let n = f.read(&mut buf).map_err(err)?;
                    if n == 0 {
                        break;
                    }
                    h.update(&buf[..n]);
                    a.update(&buf[..n])
                }
                Ok(format!(
                    "SHA-256: {:x}\nSHA-1: {:x}",
                    h.finalize(),
                    a.finalize()
                ))
            }
            "magnet" => {
                if fs::metadata(path).map_err(err)?.len() > 64 << 20 {
                    return Err("Max 64 MiB".into());
                }
                magnet(&fs::read(path).map_err(err)?).ok_or("Invalid torrent".into())
            }
            "torrent" => {
                let bytes = torrent(path)?;
                File::create_new(&out)
                    .map_err(err)?
                    .write_all(&bytes)
                    .map_err(err)?;
                Ok(out.display().to_string())
            }
            "merge" => {
                let mut dest = File::create_new(&out).map_err(err)?;
                for p in &files {
                    io::copy(&mut File::open(p).map_err(err)?, &mut dest).map_err(err)?;
                }
                Ok(out.display().to_string())
            }
            "remux" | "mux" | "transcode" => {
                let mut cmd = command("ffmpeg");
                cmd.args([
                    "-nostdin",
                    "-n",
                    "-fflags",
                    "+genpts",
                    "-protocol_whitelist",
                    "file",
                    "-i",
                ])
                .arg(path);
                if op == "mux" {
                    cmd.args(["-protocol_whitelist", "file", "-i"])
                        .arg(files.get(1).ok_or("Video + audio")?)
                        .args(["-map", "0:v", "-map", "1:a"]);
                }
                if op == "transcode" {
                    cmd.args(["-c:v", "libx264", "-c:a", "aac"]);
                } else {
                    cmd.args(["-c", "copy"]);
                }
                if !cmd.arg(&out).status().map_err(err)?.success() {
                    return Err("FFmpeg: kiểm tra định dạng và tên tệp đích mới".into());
                }
                Ok(out.display().to_string())
            }
            _ => Err("Unknown operation".into()),
        }
    })
    .await
    .map_err(err)?
}
#[test]
fn torrent_round_trip() {
    let p = PathBuf::from("Cargo.toml");
    let bytes = torrent(&p).unwrap();
    assert_eq!(
        magnet(&bytes).unwrap(),
        format!(
            "magnet:?xt=urn:btih:{:x}",
            Sha1::digest(&bytes[7..bytes.len() - 1])
        )
    );
    assert!(magnet(b"d4:infod3:").is_none())
}
