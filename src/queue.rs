use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use url::Url;
pub type Shared = Arc<Mutex<Queue>>;
pub type Answer<T> = Result<T, String>;
pub fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Block {
    pub start: u64,
    pub end: u64,
    pub received: u64,
    pub written: u64,
    pub stage: String,
}
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Job {
    pub adaptive: bool,
    pub blocks: Vec<Block>,
    pub split_note: String,
    pub ceiling: u8,
    #[serde(skip)]
    pub rate_ready: Option<Instant>,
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
    pub queue: String,
    pub priority: i8,
    pub position: u64,
    pub created_at: u64,
    pub started_at: u64,
    pub finished_at: u64,
    pub retry_at: u64,
    pub retries: u8,
    pub received: u64,
    pub written: u64,
    pub offset: u64,
    pub write_speed: u64,
    pub peak_speed: u64,
    pub io_written: u64,
    pub io_write_speed: u64,
    #[serde(skip)]
    pub(crate) sample: Option<(Instant, u64, u64)>,
    pub elapsed_ms: u64,
    pub connections: u32,
    pub stage: String,
    pub effective_limit: u32,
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
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
impl Job {
    fn sample_http(&mut self, now: Instant) {
        let Some((at, received, written)) = self.sample else {
            return;
        };
        let elapsed = now.duration_since(at).as_secs_f64();
        if elapsed >= 0.4 {
            self.speed = (self.received.saturating_sub(received) as f64 / elapsed) as u64;
            self.write_speed = (self.written.saturating_sub(written) as f64 / elapsed) as u64;
            self.peak_speed = self.peak_speed.max(self.speed);
            self.sample = Some((now, self.received, self.written));
        }
    }
    fn finish(
        &mut self,
        result: Result<(), crate::transfer::Failure>,
        prefs: &Preferences,
        now: u64,
    ) {
        use crate::transfer::Failure;
        match result {
            Ok(()) => {
                self.status = "done".into();
                self.total = self.bytes;
                self.message.clear();
                self.finished_at = now;
            }
            Err(_) if self.status == "stopping" => self.status = "paused".into(),
            Err(Failure::Retry(e)) if self.status == "running" && self.retries < prefs.retries => {
                let delay = (prefs.retry_delay << self.retries).min(3600);
                self.retries += 1;
                self.status = "queued".into();
                self.retry_at = now + u64::from(delay) * 1000;
                self.message = e;
            }
            Err(Failure::Retry(e) | Failure::Stop(e)) => {
                self.status = "error".into();
                self.message = e;
                self.finished_at = now;
            }
        }
        self.idle();
    }
    pub fn validate_queue(&self, prefs: &Preferences) -> Answer<()> {
        if !(-1..=1).contains(&self.priority)
            || (!self.queue.is_empty() && !prefs.queues.iter().any(|p| p.name == self.queue))
        {
            return Err("Invalid queue or priority".into());
        }
        Ok(())
    }
    fn active(&self) -> bool {
        matches!(self.status.as_str(), "running" | "stopping" | "finishing")
    }
    fn reserved(&self) -> bool {
        matches!(
            self.mode.as_str(),
            "multi" | "torrent" | "metadata" | "ftp" | "remote"
        )
    }
    fn idle(&mut self) {
        self.sample = None;
        self.speed = 0;
        self.write_speed = 0;
        self.io_write_speed = 0;
        self.connections = 0;
        self.stage = if self.status == "queued" && self.retry_at > now_ms() {
            "retry".into()
        } else {
            self.status.clone()
        };
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Lane {
    pub name: String,
    pub parallel: usize,
    pub days: u8,
    pub start: String,
    pub end: String,
}
fn minute(value: &str) -> Option<u16> {
    let (hh, mm) = value.split_once(':')?;
    if hh.len() != 2 || mm.len() != 2 || !hh.bytes().chain(mm.bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }
    let h = hh.parse::<u16>().ok()?;
    let m = mm.parse::<u16>().ok()?;
    (h < 24 && m < 60).then_some(h * 60 + m)
}
impl Lane {
    fn allows(&self, day: u16, time: u16) -> bool {
        if self.days == 0 {
            return true;
        }
        let start = minute(&self.start).unwrap();
        let end = minute(&self.end).unwrap();
        let selected = |d: u16| self.days & (1 << d) != 0;
        if start < end {
            selected(day) && (start..end).contains(&time)
        } else if start == end {
            selected(day)
        } else {
            // After midnight this window belongs to yesterday.
            (time >= start && selected(day)) || (time < end && selected((day + 6) % 7))
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub checksums: BTreeMap<String, crate::post::Checksum>,
    pub clipboard_watch: bool,
    pub silent: bool,
    pub notify_errors: bool,
    pub auto_extract: bool,
    pub extract_delete: bool,
    #[serde(deserialize_with = "crate::credentials::passwords")]
    pub extract_passwords: Vec<String>,
    pub categories: Vec<crate::organize::Category>,
    pub connections: u8,
    pub resume: bool,
    pub paused: bool,
    pub limit: u32,
    pub mode: String,
    pub dedupe: bool,
    pub per_host: usize,
    pub retries: u8,
    pub retry_delay: u32,
    pub global_limit: u32,
    pub queues: Vec<Lane>,
    pub organize: bool,
    pub capture_min_size: u64,
    pub capture_auto_start: bool,
    pub capture_types: String,
    pub open_types: String,
    pub auto_open: bool,
    pub shutdown: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            checksums: BTreeMap::new(),
            clipboard_watch: false,
            silent: false,
            notify_errors: true,
            auto_extract: false,
            extract_delete: false,
            extract_passwords: vec![],
            categories: crate::organize::defaults(),
            connections: 8,
            resume: false,
            paused: false,
            limit: 0,
            mode: "auto".into(),
            dedupe: false,
            per_host: 0,
            retries: 2,
            retry_delay: 5,
            global_limit: 0,
            queues: vec![],
            organize: false,
            capture_min_size: 0,
            capture_auto_start: false,
            capture_types: String::new(),
            open_types: "pdf,mp3,mp4".into(),
            auto_open: false,
            shutdown: false,
        }
    }
}
impl Preferences {
    fn should_open(&self, j: &Job) -> bool {
        self.auto_open
            && !matches!(
                j.mode.as_str(),
                "upload" | "torrent" | "metadata" | "remote"
            )
            && self.open_types.split(',').any(|ext| {
                !ext.is_empty()
                    && j.name
                        .to_ascii_lowercase()
                        .ends_with(&format!(".{}", ext.to_ascii_lowercase()))
            })
    }

    pub fn validate(&self) -> Answer<()> {
        for list in [&self.capture_types, &self.open_types] {
            if list.len() > 2048
                || (!list.is_empty()
                    && list.split(',').any(|x| {
                        x.is_empty()
                            || !x
                                .bytes()
                                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
                    }))
            {
                return Err("Invalid file extensions".into());
            }
        }
        if self.auto_open && self.open_types.is_empty() {
            return Err("Select file extensions for auto-open".into());
        }
        if !(1..=16).contains(&self.connections)
            || self.per_host > 128
            || self.retries > 10
            || !(1..=3600).contains(&self.retry_delay)
            || self.queues.len() > 64
            || !matches!(self.mode.as_str(), "auto" | "http" | "adaptive" | "multi")
        {
            return Err("Invalid download settings".into());
        }
        let mut seen = HashSet::new();
        for lane in &self.queues {
            if lane.parallel > 128
                || lane.days > 127
                || minute(&lane.start).is_none()
                || minute(&lane.end).is_none()
                || lane.name.trim() != lane.name
                || lane.name.chars().count() > 64
                || lane.name.chars().any(char::is_control)
                || !seen.insert(lane.name.to_lowercase())
            {
                return Err("Invalid or duplicate queue".into());
            }
        }
        Ok(())
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Traffic {
    pub http: u64,
    pub external: u64,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Queue {
    #[serde(default)]
    pub traffic: BTreeMap<u32, Traffic>,
    pub jobs: Vec<Job>,
    pub dir: PathBuf,
    #[serde(default)]
    pub prefs: Preferences,
    pub parallel: usize,
    pub next: u64,
    #[serde(skip)]
    pub path: PathBuf,
    #[serde(default)]
    pub warning: String,
    #[serde(skip)]
    pub http_ready: Option<Instant>,
    #[serde(skip_deserializing)]
    pub shutdown_at: u64,
}
impl Queue {
    fn finished_queue(&self) -> bool {
        self.prefs.shutdown && !self.jobs.is_empty() && self.jobs.iter().all(|j| j.status == "done")
    }

    pub fn record_traffic(&mut self, http: bool, delta: u64) {
        if delta == 0 {
            return;
        }
        let mut local = windows_sys::Win32::Foundation::SYSTEMTIME::default();
        unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut local) };
        let key =
            u32::from(local.wYear) * 10000 + u32::from(local.wMonth) * 100 + u32::from(local.wDay);
        let day = self.traffic.entry(key).or_default();
        let value = if http {
            &mut day.http
        } else {
            &mut day.external
        };
        *value = value.saturating_add(delta);
        while self.traffic.len() > 7 {
            self.traffic.pop_first();
        }
    }
    pub fn load(path: PathBuf, dir: PathBuf) -> Answer<Self> {
        let mut q = if path.exists() {
            serde_json::from_slice::<Self>(&fs::read(&path).map_err(err)?).map_err(err)?
        } else {
            Self {
                jobs: vec![],
                traffic: BTreeMap::new(),
                dir,
                parallel: 3,
                prefs: Preferences::default(),
                next: 1,
                path: path.clone(),
                warning: String::new(),
                http_ready: None,
                shutdown_at: 0,
            }
        };
        q.path = path;
        q.prefs.shutdown = false;
        q.prefs.validate()?;
        for j in &mut q.jobs {
            if !j.headers.is_empty() {
                j.headers.clear();
                j.private_headers = true;
            }
            match j.status.as_str() {
                "running" | "queued"
                    if q.prefs.resume && !j.private_headers && j.mode != "upload" =>
                {
                    j.status = "queued".into()
                }
                "running" | "queued" | "stopping" | "finishing" => j.status = "paused".into(),
                _ => (),
            }
            if j.position == 0 {
                j.position = j.id;
            }
            if j.status == "paused" {
                j.retry_at = 0;
            }
            j.idle();
        }
        Ok(q)
    }
    pub fn validate_prefs(&self, prefs: &Preferences) -> Answer<()> {
        prefs.validate()?;
        for job in &self.jobs {
            if job.status != "done" && job.validate_queue(prefs).is_err() {
                return Err("Move unfinished jobs before deleting their queue".into());
            }
            if self.prefs.global_limit != prefs.global_limit && job.active() && job.reserved() {
                return Err("Pause external downloads before changing the aggregate limit".into());
            }
        }
        Ok(())
    }
    pub fn reorder(&mut self, ids: &[u64]) -> Answer<()> {
        let map: HashMap<_, _> = self
            .jobs
            .iter()
            .enumerate()
            .map(|(i, j)| (j.id, i))
            .collect();
        let mut positions = Vec::with_capacity(ids.len());
        let mut seen = HashSet::new();
        let mut group = None;
        for id in ids {
            if !seen.insert(*id) {
                return Err("Duplicate task ID".into());
            }
            let job = &self.jobs[*map.get(id).ok_or("Task not found")?];
            let key = (&job.queue, job.priority);
            if !matches!(job.status.as_str(), "queued" | "paused")
                || group.is_some_and(|k| k != key)
            {
                return Err("Reorder waiting tasks in the same queue and priority".into());
            }
            group = Some(key);
            positions.push(job.position);
        }
        positions.sort_unstable();
        for (id, position) in ids.iter().zip(positions) {
            self.jobs[map[id]].position = position;
        }
        Ok(())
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
    pub fn add_batch(&mut self, jobs: Vec<Job>) -> Answer<usize> {
        if jobs.is_empty() {
            return Err("No jobs".into());
        }
        let mut skipped = 0;
        self.change(|s| {
            let count = jobs.len();
            for mut j in jobs {
                j.source = decode(j.source.trim())?;
                if !s.add(j, None)? {
                    skipped += 1;
                }
            }
            if skipped == count {
                return Err("Đã có trong hàng đợi / Already in queue".into());
            }
            Ok(())
        })?;
        Ok(skipped)
    }
    pub(crate) fn add(&mut self, mut j: Job, paused: Option<bool>) -> Answer<bool> {
        j.validate_queue(&self.prefs)?;
        j.token = format!("{:016x}", getrandom::u64().map_err(err)?);
        j.private_headers = !j.headers.is_empty();
        if !j.dir.is_absolute() {
            return Err("Chọn thư mục tuyệt đối".into());
        }
        let mut name = String::new();
        if j.mode == "remote" || j.mode == "upload" {
            crate::transfer::remote(&j.source)?;
            name = j.source.clone();
            if j.mode == "remote" {
                j.limit = self.prefs.limit;
            }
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
            j.adaptive = matches!(j.mode.as_str(), "auto" | "adaptive" | "");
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
                "http" | "https" if matches!(j.mode.as_str(), "http" | "adaptive") => "http",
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
        crate::credentials::apply(&mut j);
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
        if self.prefs.organize {
            crate::organize::classify(&mut j, &self.dir);
        }
        if self.prefs.dedupe
            && !matches!(j.mode.as_str(), "upload" | "remote")
            && self.jobs.iter().any(|old| {
                old.dir == j.dir
                    && old.source == j.source
                    && !matches!(old.mode.as_str(), "upload" | "remote")
                    && (old.active() || matches!(old.status.as_str(), "queued" | "paused"))
            })
        {
            return Ok(false);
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
        j.position = j.id;
        j.created_at = now_ms();
        j.started_at = 0;
        j.finished_at = 0;
        j.retry_at = 0;
        j.retries = 0;
        j.peak_speed = 0;
        j.elapsed_ms = 0;
        j.effective_limit = 0;
        j.received = 0;
        j.written = 0;
        j.io_written = 0;
        j.offset = 0;
        self.next += 1;
        j.status = if paused.unwrap_or(self.prefs.paused) && j.mode != "upload" {
            "paused"
        } else {
            "queued"
        }
        .into();
        j.bytes = 0;
        j.total = 0;
        j.idle();
        j.validator.clear();
        j.message.clear();
        self.jobs.insert(0, j);
        Ok(true)
    }
    pub fn http_budget(&self) -> u32 {
        let cap = self.prefs.global_limit;
        if cap == 0 {
            return 0;
        }
        self.jobs
            .iter()
            .filter(|j| j.active() && j.reserved())
            .fold(cap, |remaining, j| {
                remaining.saturating_sub(j.effective_limit)
            })
    }
    pub fn next_job(&mut self) -> Option<&mut Job> {
        let mut local = windows_sys::Win32::Foundation::SYSTEMTIME::default();
        unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut local) };
        self.select_job(local.wDayOfWeek, local.wHour * 60 + local.wMinute, now_ms())
    }
    fn select_job(&mut self, day: u16, minute: u16, now: u64) -> Option<&mut Job> {
        let mut active = 0;
        let mut hosts = HashMap::new();
        let mut lanes = HashMap::new();
        let mut has_http = false;
        let available = self.http_budget();
        let global = self.prefs.global_limit;
        // An external helper's rate cannot be changed after launch. Reserve one
        // parallel slot for it while HTTP workers share all unreserved bandwidth.
        let slots = if self.parallel > 128 {
            4
        } else {
            self.parallel.max(1) as u32
        };
        let slice = (global / slots).max(1);
        let cap = self.prefs.per_host;
        let host = |job: &Job| {
            let url = Url::parse(&job.source).ok()?;
            if !matches!(url.scheme(), "http" | "https") {
                return None;
            }
            url.host_str().map(str::to_owned)
        };
        for job in &self.jobs {
            if job.active() {
                active += 1;
                if active >= self.parallel {
                    return None;
                }
                if cap > 0
                    && let Some(key) = host(job)
                {
                    *hosts.entry(key).or_insert(0) += 1;
                }
                *lanes.entry(job.queue.as_str()).or_insert(0usize) += 1;
                has_http |= job.mode == "http";
            }
        }
        let eligible = |j: &Job| {
            if j.status != "queued" || j.retry_at > now {
                return false;
            }
            if global > 0
                && ((j.mode == "http" && available == 0)
                    || (j.reserved() && available <= u32::from(has_http)))
            {
                return false;
            }
            if let Some(lane) = self.prefs.queues.iter().find(|p| p.name == j.queue) {
                if !lane.allows(day, minute)
                    || (lane.parallel > 0
                        && lanes.get(j.queue.as_str()).copied().unwrap_or(0) >= lane.parallel)
                {
                    return false;
                }
            }
            hosts.is_empty()
                || host(j).is_none_or(|key| hosts.get(&key).copied().unwrap_or(0) < cap)
        };
        let index = self
            .jobs
            .iter()
            .enumerate()
            .filter(|(_, j)| eligible(j))
            .min_by_key(|(_, j)| (std::cmp::Reverse(j.priority), j.position))?
            .0;
        let j = &mut self.jobs[index];
        j.effective_limit = if j.mode == "stream" {
            0
        } else if j.reserved() && global > 0 {
            let share = slice.min(available - u32::from(has_http));
            if j.limit == 0 {
                share
            } else {
                share.min(j.limit)
            }
        } else {
            j.limit
        };
        Some(j)
    }
    pub fn action(&mut self, id: u64, op: &str) -> Answer<()> {
        let i = self
            .jobs
            .iter()
            .position(|j| j.id == id)
            .ok_or("Không tìm thấy tác vụ")?;
        let j = &mut self.jobs[i];
        match (op, j.status.as_str()) {
            ("pause", "queued") => {
                j.status = "paused".into();
                j.retry_at = 0;
                j.idle();
            }
            ("pause", "running") => j.status = "stopping".into(),
            ("finish", "running") if j.mode == "stream" => j.status = "finishing".into(),
            ("pause", "finishing") => j.status = "stopping".into(),
            ("resume", "paused" | "error") => {
                crate::credentials::apply(j);
                if j.private_headers && j.headers.is_empty() {
                    return Err("Nhập lại HTTP headers / Re-enter HTTP headers".into());
                }
                j.message.clear();
                j.status = "queued".into();
                j.retry_at = 0;
                j.retries = 0;
                j.finished_at = 0;
                j.idle();
            }
            ("remove", "paused" | "error" | "done" | "queued") => {
                self.jobs.remove(i);
            }
            _ => return Err("Trạng thái đã thay đổi".into()),
        }
        Ok(())
    }
}
pub(crate) fn clean(s: &str) -> String {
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
                if state.shutdown_at != 0 {
                    if !state.finished_queue() {
                        state.shutdown_at = 0
                    } else if now_ms() >= state.shutdown_at {
                        state.shutdown_at = 0;
                        state.prefs.shutdown = false;
                        if let Err(e) = crate::desktop::shutdown() {
                            state.warning = e
                        }
                    }
                }
                let now = Instant::now();
                for job in &mut state.jobs {
                    job.sample_http(now);
                }
                let Some(j) = state.next_job() else {
                    continue;
                };
                j.status = "running".into();
                j.started_at = now_ms();
                j.retry_at = 0;
                j.blocks.clear();
                j.rate_ready = None;
                j.split_note.clear();
                j.stage = "connecting".into();
                j.received = 0;
                j.written = 0;
                j.io_written = 0;
                j.offset = 0;
                if j.mode == "http" {
                    j.sample = Some((now, 0, 0));
                }
                j.clone()
            };
            let state = q.clone();
            thread::spawn(move || {
                let start = Instant::now();
                let result = crate::transfer::run(&state, &job);
                let completed = result.is_ok();
                let mut s = state.lock().unwrap();
                let Queue { jobs, prefs, .. } = &mut *s;
                if let Some(j) = jobs.iter_mut().find(|j| j.id == job.id) {
                    j.elapsed_ms = job
                        .elapsed_ms
                        .saturating_add(start.elapsed().as_millis() as u64);
                    j.finish(result, prefs, now_ms());
                    crate::post::after_complete(&state, j, prefs);
                }
                if let Err(e) = s.save() {
                    s.warning = e
                }
                if completed {
                    let open = s.prefs.should_open(&job);
                    let shutdown = s.finished_queue();
                    if shutdown {
                        s.shutdown_at = now_ms() + 60_000;
                    }
                    drop(s);
                    crate::desktop::completed(&job.name);
                    if shutdown {
                        crate::desktop::show_countdown();
                    }
                    if open && let Err(e) = crate::desktop::open_download(&job.dir.join(&job.name))
                    {
                        state.lock().unwrap().warning = e;
                    }
                }
            });
        }
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn completion_actions_are_opt_in() {
        let job = Job {
            name: "movie.MP4".into(),
            mode: "http".into(),
            status: "done".into(),
            ..Default::default()
        };
        let mut prefs = Preferences::default();
        assert!(!prefs.should_open(&job));
        prefs.auto_open = true;
        assert!(prefs.should_open(&job));
        assert!(!prefs.should_open(&Job {
            name: "movie.MP4.exe".into(),
            ..job.clone()
        }));
        assert!(!prefs.should_open(&Job {
            mode: "upload".into(),
            ..job
        }));
        prefs.open_types.clear();
        assert!(prefs.validate().is_err());
    }
    #[test]
    fn shutdown_requires_success_and_does_not_rearm_on_restart() {
        let path = std::env::temp_dir().join(format!("sdm-{}.json", getrandom::u64().unwrap()));
        let mut queue = Queue::load(path.clone(), std::env::temp_dir()).unwrap();
        queue.prefs.shutdown = true;
        assert!(!queue.finished_queue());
        queue.jobs.push(Job {
            status: "done".into(),
            ..Default::default()
        });
        assert!(queue.finished_queue());
        queue.jobs.push(Job::default());
        for status in [
            "paused",
            "error",
            "running",
            "queued",
            "stopping",
            "finishing",
        ] {
            queue.jobs[1].status = status.into();
            assert!(!queue.finished_queue());
        }
        queue.jobs.pop();
        queue.shutdown_at = 1;
        queue.save().unwrap();
        let loaded = Queue::load(path.clone(), std::env::temp_dir()).unwrap();
        assert!(!loaded.finished_queue());
        assert_eq!(loaded.shutdown_at, 0);
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn weekly_windows() {
        let mut lane = Lane {
            name: "".into(),
            parallel: 0,
            days: 64,
            start: "23:00".into(),
            end: "01:00".into(),
        };
        assert!(lane.allows(6, 23 * 60));
        assert!(lane.allows(0, 30));
        assert!(!lane.allows(0, 60));
        assert!(!lane.allows(6, 30));
        lane.start = "00:00".into();
        assert!(lane.allows(6, 0));
        assert!(!lane.allows(6, 60));
        lane.end = lane.start.clone();
        assert!(lane.allows(6, 1439));
        assert!(!lane.allows(0, 1439));
        lane.days = 0;
        assert!(lane.allows(0, 30));
        for bad in ["24:00", "12:60", "00:0", "+1:05", "9:20", "1a:00"] {
            assert!(minute(bad).is_none());
        }
    }
    #[test]
    fn retries_and_telemetry() {
        use crate::transfer::Failure;
        let prefs = Preferences::default();
        let now = now_ms();
        let mut j = Job {
            status: "running".into(),
            received: 128,
            written: 64,
            ..Job::default()
        };
        let t = Instant::now();
        j.sample = Some((t, 0, 0));
        j.sample_http(t + Duration::from_secs(1));
        assert_eq!((j.speed, j.write_speed, j.peak_speed), (128, 64, 128));
        j.sample_http(t + Duration::from_secs(2));
        assert_eq!((j.speed, j.write_speed, j.peak_speed), (0, 0, 128));
        for seconds in [5, 10] {
            j.status = "running".into();
            j.finish(Err(Failure::Retry("timeout".into())), &prefs, now);
            assert_eq!(j.retry_at, now + seconds * 1000);
            assert_eq!(j.status, "queued");
        }
        j.status = "running".into();
        j.finish(Err(Failure::Retry("timeout".into())), &prefs, now);
        assert_eq!(j.status, "error");
        j.status = "stopping".into();
        j.retries = 0;
        j.finish(Err(Failure::Retry("timeout".into())), &prefs, now);
        assert_eq!(j.status, "paused");
        j.status = "running".into();
        j.finish(Err(Failure::Stop("denied".into())), &prefs, now);
        assert_eq!(j.status, "error");
    }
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
