use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};
use url::Url;
pub type Shared = Arc<Mutex<Queue>>;
pub type Answer<T> = Result<T, String>;
pub fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Job {
    pub token: String,
    pub proxy_mode: String,
    pub private_headers: bool,
    pub id: u64,
    pub source: String,
    pub name: String,
    pub dir: PathBuf,
    pub category: String,
    pub mode: String,
    pub status: String,
    pub message: String,
    pub bytes: u64,
    pub total: u64,
    pub speed: u64,
    pub limit: u32,
    pub upload: u32,
    pub seed: u32,
    pub proxy: String,
    pub trackers: String,
    pub validator: String,
    pub mirrors: Vec<String>,
    #[serde(skip_serializing)]
    pub headers: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Queue {
    pub jobs: Vec<Job>,
    pub dir: PathBuf,
    pub parallel: usize,
    pub next: u64,
    #[serde(skip)]
    pub path: PathBuf,
    #[serde(default)]
    pub warning: String,
}
impl Queue {
    pub fn load(path: PathBuf, dir: PathBuf) -> Answer<Self> {
        let mut q = if path.exists() {
            serde_json::from_slice::<Self>(&fs::read(&path).map_err(err)?).map_err(err)?
        } else {
            Self {
                jobs: vec![],
                dir,
                parallel: 3,
                next: 1,
                path: path.clone(),
                warning: String::new(),
            }
        };
        q.path = path;
        for j in &mut q.jobs {
            if matches!(
                j.status.as_str(),
                "running" | "queued" | "stopping" | "finishing"
            ) {
                j.status = "paused".into()
            }
            j.speed = 0;
        }
        Ok(q)
    }
    pub fn save(&self) -> Answer<()> {
        let tmp = self.path.with_extension("tmp");
        fs::write(&tmp, serde_json::to_vec(self).map_err(err)?).map_err(err)?;
        fs::rename(tmp, &self.path).map_err(err)
    }
    pub fn change(&mut self, f: impl FnOnce(&mut Self) -> Answer<()>) -> Answer<()> {
        let before = self.clone();
        self.warning.clear();
        if let Err(e) = f(self).and_then(|_| self.save()) {
            *self = before;
            return Err(e);
        }
        Ok(())
    }
    pub fn add(&mut self, mut j: Job) -> Answer<()> {
        j.token = format!("{:016x}", getrandom::u64().map_err(err)?);
        j.private_headers = !j.headers.is_empty();
        j.source = decode(j.source.trim())?;
        if !j.dir.is_absolute() {
            return Err("Chọn thư mục tuyệt đối".into());
        }
        let mut name = String::new();
        if j.mode == "remote" || j.mode == "upload" {
            crate::transfer::remote(&j.source)?;
            name = j.source.clone();
        } else if j.source.to_lowercase().ends_with(".torrent") && Path::new(&j.source).is_file() {
            j.mode = "torrent".into();
            name = Path::new(&j.source)
                .file_stem()
                .unwrap()
                .to_string_lossy()
                .into();
        } else {
            let u = Url::parse(&j.source).map_err(err)?;
            let path = u.path().to_lowercase();
            if let Some(s) = u.path_segments().and_then(|mut p| p.next_back()) {
                name = s.into()
            }
            j.mode = match u.scheme() {
                "magnet" => {
                    name = u
                        .query_pairs()
                        .find(|p| p.0 == "dn")
                        .map(|p| p.1.into_owned())
                        .unwrap_or(format!("Torrent {}", self.next));
                    if j.mode == "metadata" {
                        "metadata"
                    } else {
                        "torrent"
                    }
                }
                "ftp" | "ftps" => "ftp",
                "http" | "https" if j.mode == "http" => "http",
                "http" | "https" if j.mode == "multi" => "multi",
                "http" | "https"
                    if j.mode == "stream" || path.ends_with(".m3u8") || path.ends_with(".mpd") =>
                {
                    "stream"
                }
                "http" | "https" if path.ends_with(".torrent") || j.mode == "torrent" => "torrent",
                "http" | "https" => "http",
                _ => return Err("Giao thức không được hỗ trợ".into()),
            }
            .into();
        }
        if j.private_headers && j.mode != "http" {
            return Err("Custom headers: HTTP only".into());
        }
        if j.name.trim().is_empty() {
            j.name = name;
            if j.mode == "stream" {
                j.name.push_str(".mp4")
            }
        }
        j.name = clean(&j.name);
        if j.name.to_lowercase().starts_with(".fluxdown-") {
            return Err("Reserved filename".into());
        }
        if j.mode != "upload" {
            let base = PathBuf::from(&j.name);
            let mut n = 1;
            while j.dir.join(&j.name).exists()
                || self
                    .jobs
                    .iter()
                    .any(|x| x.dir == j.dir && x.name.eq_ignore_ascii_case(&j.name))
            {
                j.name = format!(
                    "{} ({n}){}",
                    base.file_stem().unwrap().to_string_lossy(),
                    base.extension()
                        .map(|s| format!(".{}", s.to_string_lossy()))
                        .unwrap_or_default()
                );
                n += 1;
            }
        }
        j.id = self.next;
        self.next += 1;
        j.status = "queued".into();
        j.bytes = 0;
        j.total = 0;
        j.speed = 0;
        j.validator.clear();
        j.message.clear();
        self.jobs.insert(0, j);
        Ok(())
    }
    pub fn action(&mut self, id: u64, op: &str) -> Answer<()> {
        let i = self
            .jobs
            .iter()
            .position(|j| j.id == id)
            .ok_or("Không tìm thấy tác vụ")?;
        let j = &mut self.jobs[i];
        match (op, j.status.as_str()) {
            ("pause", "queued") => j.status = "paused".into(),
            ("pause", "running") => j.status = "stopping".into(),
            ("finish", "running") if j.mode == "stream" => j.status = "finishing".into(),
            ("pause", "finishing") => j.status = "stopping".into(),
            ("resume", "paused" | "error") => {
                if j.private_headers && j.headers.is_empty() {
                    return Err("Nhập lại HTTP headers / Re-enter HTTP headers".into());
                }
                j.message.clear();
                j.status = "queued".into()
            }
            ("remove", "paused" | "error" | "done" | "queued") => {
                self.jobs.remove(i);
            }
            _ => return Err("Trạng thái đã thay đổi".into()),
        }
        Ok(())
    }
}
fn clean(s: &str) -> String {
    let mut s = s
        .replace(|c: char| c.is_control() || "<>:\"/\\|?*".contains(c), "_")
        .trim_matches([' ', '.'])
        .to_owned();
    if s.is_empty() {
        return "download.bin".into();
    }
    let stem = s.split('.').next().unwrap().trim().to_uppercase();
    if matches!(stem.as_str(), "CON" | "AUX" | "PRN" | "NUL")
        || stem.starts_with("COM")
        || stem.starts_with("LPT")
    {
        s.insert(0, '_')
    }
    s
}
fn decode(s: &str) -> Answer<String> {
    if let Some(payload) = s
        .strip_prefix("fileu:0")
        .or_else(|| s.strip_prefix("filec:0"))
    {
        let value: serde_json::Value =
            serde_json::from_slice(&STANDARD.decode(payload).map_err(err)?).map_err(err)?;
        return Ok(value["uri"].as_str().ok_or("Missing uri")?.into());
    }
    if s.len() == 40 && s.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Ok(format!("magnet:?xt=urn:btih:{s}"));
    }
    if let Some((protocol, body)) = s.split_once("://") {
        let tag = match protocol.to_lowercase().as_str() {
            "thunder" => ("AA", "ZZ"),
            "flashget" => ("[FLASHGET]", "[FLASHGET]"),
            "qqdl" => ("", ""),
            _ => return Ok(s.into()),
        };
        let raw = String::from_utf8(
            STANDARD
                .decode(body.split('&').next().unwrap())
                .map_err(err)?,
        )
        .map_err(err)?;
        return Ok(raw.trim_start_matches(tag.0).trim_end_matches(tag.1).into());
    }
    Ok(s.into())
}
pub fn schedule(q: Shared) {
    thread::spawn(move || {
        loop {
            thread::sleep(Duration::from_millis(180));
            let job = {
                let mut state = q.lock().unwrap();
                if state
                    .jobs
                    .iter()
                    .filter(|j| matches!(j.status.as_str(), "running" | "stopping" | "finishing"))
                    .count()
                    >= state.parallel
                {
                    continue;
                }
                let Some(j) = state.jobs.iter_mut().rev().find(|j| j.status == "queued") else {
                    continue;
                };
                j.status = "running".into();
                j.clone()
            };
            let state = q.clone();
            thread::spawn(move || {
                let result = crate::transfer::run(&state, &job);
                let mut s = state.lock().unwrap();
                if let Some(j) = s.jobs.iter_mut().find(|j| j.id == job.id) {
                    j.speed = 0;
                    match result {
                        Ok(()) => {
                            j.status = "done".into();
                            j.total = j.bytes
                        }
                        Err(_) if j.status == "stopping" => j.status = "paused".into(),
                        Err(e) => {
                            j.status = "error".into();
                            j.message = e
                        }
                    }
                }
                if let Err(e) = s.save() {
                    s.warning = e
                }
            });
        }
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paths_and_links() {
        assert_eq!(clean("../aux.txt"), "_aux.txt");
        assert_eq!(clean("NUL"), "_NUL");
        assert_eq!(
            decode(&format!(
                "thunder://{}",
                STANDARD.encode("AAhttps://example.comZZ")
            ))
            .unwrap(),
            "https://example.com"
        );
        assert!(decode(&"1".repeat(40)).unwrap().starts_with("magnet:"))
    }
}
