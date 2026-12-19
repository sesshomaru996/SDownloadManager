use crate::{
    queue::*,
    transfer::{self, Failure},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    net::TcpListener,
    os::windows::io::OwnedHandle,
    path::Path,
    process::{Child, Stdio},
    sync::Mutex,
    thread,
    time::Duration,
};

static DAEMON: Mutex<Option<Daemon>> = Mutex::new(None);

struct Rpc {
    agent: ureq::Agent,
    url: String,
    token: String,
}
impl Rpc {
    fn new(port: u16, secret: &str) -> Self {
        Self {
            agent: ureq::Agent::config_builder()
                .proxy(None)
                .max_redirects(0)
                .http_status_as_error(false)
                .timeout_global(Some(Duration::from_secs(3)))
                .build()
                .into(),
            url: format!("http://127.0.0.1:{port}/jsonrpc"),
            token: format!("token:{secret}"),
        }
    }
    fn call(&self, method: &str, mut params: Value) -> Answer<Value> {
        params.as_array_mut().unwrap().insert(0, json!(self.token));
        let body =
            json!({"jsonrpc":"2.0","id":1,"method":format!("aria2.{method}"),"params":params});
        let mut response = self
            .agent
            .post(&self.url)
            .header("Content-Type", "application/json")
            .send(body.to_string())
            .map_err(|e| format!("aria2 RPC {method}: {e}"))?;
        let bytes = response
            .body_mut()
            .with_config()
            .limit(32 << 20)
            .read_to_vec()
            .map_err(err)?;
        let mut v: Value = serde_json::from_slice(&bytes).map_err(|e| format!("aria2 RPC: {e}"))?;
        if v["id"] != 1 || v["result"].is_null() {
            return Err(format!(
                "aria2 RPC {method}: {}",
                v["error"]["message"].as_str().unwrap_or("invalid response")
            ));
        }
        Ok(v["result"].take())
    }
}
struct Daemon {
    child: Child,
    _guard: OwnedHandle,
    rpc: Rpc,
    limit: Option<u32>,
    gids: HashMap<u64, String>,
}
impl Daemon {
    fn start() -> Answer<Self> {
        let port = TcpListener::bind("127.0.0.1:0")
            .map_err(err)?
            .local_addr()
            .map_err(err)?
            .port();
        let mut key = [0u8; 32];
        getrandom::fill(&mut key).map_err(err)?;
        let secret = hex::encode(key);
        let mut child = transfer::command("aria2c")
            .args([
                "--no-conf",
                "--enable-rpc",
                "--rpc-listen-all=false",
                "--disable-ipv6=true",
                "--rpc-save-upload-metadata=false",
                "--rpc-max-request-size=32M",
                "--max-concurrent-downloads=128",
                "--file-allocation=none",
                "--allow-overwrite=false",
                "--auto-file-renaming=false",
                "--continue=true",
                "--max-tries=1",
            ])
            .arg(format!("--rpc-listen-port={port}"))
            .arg(format!("--rpc-secret={secret}"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("aria2c: {e}"))?;
        let guard = transfer::guard(&child).map_err(|e| {
            let _ = child.kill();
            let _ = child.wait();
            err(e)
        })?;
        let rpc = Rpc::new(port, &secret);
        for _ in 0..40 {
            if let Some(status) = child.try_wait().map_err(err)? {
                return Err(format!("aria2c: {status}"));
            }
            if rpc.call("getGlobalStat", json!([])).is_ok() {
                return Ok(Self {
                    child,
                    _guard: guard,
                    rpc,
                    limit: None,
                    gids: HashMap::new(),
                });
            }
            thread::sleep(Duration::from_millis(50));
        }
        Err("aria2c RPC startup failed".into())
    }
    fn limits(&mut self, k: u32) -> Answer<()> {
        if self.limit != Some(k) {
            let rate = format!("{k}K");
            self.rpc.call(
                "changeGlobalOption",
                json!([{"max-overall-download-limit":rate,"max-overall-upload-limit":rate}]),
            )?;
            self.limit = Some(k);
        }
        Ok(())
    }
    fn remove(&mut self, gid: &str) {
        // Don't release the queue slot while aria2 may still be writing the part.
        let _ = self.rpc.call("remove", json!([gid]));
        for attempt in 0..20 {
            match self.rpc.call("tellStatus", json!([gid, ["status"]])) {
                Ok(v) if matches!(v["status"].as_str(), Some("removed" | "error" | "complete")) => {
                    let _ = self.rpc.call("removeDownloadResult", json!([gid]));
                    return;
                }
                Err(_) if self.rpc.call("getGlobalStat", json!([])).is_ok() => return,
                Err(_) => break,
                _ => {}
            }
            if attempt == 5 {
                let _ = self.rpc.call("forceRemove", json!([gid]));
            }
            thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
    fn add(&self, j: &Job, part: &Path, connections: u8, local: Option<String>) -> Answer<String> {
        let multi = j.mode == "multi";
        let mut opts = json!({"dir":if multi{j.dir.as_path()}else{part},"pause":"true","max-download-limit":format!("{}K",j.limit)});
        if !j.proxy.is_empty() {
            opts["all-proxy"] = json!(j.proxy)
        }
        if !j.headers.is_empty() {
            opts["header"] = json!(j.headers.lines().collect::<Vec<_>>())
        }
        let mut urls = vec![&j.source];
        if multi {
            opts["out"] = json!(
                part.file_name()
                    .and_then(|n| n.to_str())
                    .ok_or("Invalid output")?
            );
            opts["follow-torrent"] = json!("false");
            opts["follow-metalink"] = json!("false");
            opts["split"] = json!(connections.to_string());
            opts["max-connection-per-server"] = json!(connections.to_string());
            opts["min-split-size"] = json!("1M");
            for m in &j.mirrors {
                if !matches!(url::Url::parse(m).map_err(err)?.scheme(), "http" | "https") {
                    return Err("Invalid HTTP mirror".into());
                }
                urls.push(m);
            }
        } else {
            opts["bt-save-metadata"] = json!("true");
            opts["follow-torrent"] = json!("true");
            opts["seed-time"] = json!(j.seed.to_string());
            opts["max-upload-limit"] = json!(format!("{}K", j.upload));
            if !j.trackers.is_empty() {
                opts["bt-tracker"] = json!(j.trackers)
            }
            if j.mode == "metadata" {
                opts["bt-metadata-only"] = json!("true")
            }
            if !j.files_selected.is_empty() {
                opts["select-file"] = json!(selection(&j.files_selected))
            }
        }
        let result = if let Some(data) = local {
            self.rpc.call("addTorrent", json!([data, [], opts]))?
        } else {
            self.rpc.call("addUri", json!([urls, opts]))?
        };
        result
            .as_str()
            .map(String::from)
            .ok_or("aria2 RPC: missing GID".into())
    }
}

fn daemon(slot: &mut Option<Daemon>) -> Answer<&mut Daemon> {
    if let Some(d) = slot
        && d.child.try_wait().map_err(err)?.is_some()
    {
        *slot = None
    }
    if slot.is_none() {
        *slot = Some(Daemon::start()?)
    }
    Ok(slot.as_mut().unwrap())
}
fn torrent_data(path: &Path) -> Answer<String> {
    if fs::metadata(path).map_err(err)?.len() > 23 << 20 {
        return Err("Torrent exceeds RPC size limit".into());
    }
    Ok(STANDARD.encode(fs::read(path).map_err(err)?))
}
fn selection(indexes: &[u32]) -> String {
    let mut ids = indexes.to_vec();
    ids.sort_unstable();
    ids.dedup();
    let mut iter = ids.into_iter().peekable();
    let mut ranges = Vec::new();
    while let Some(start) = iter.next() {
        let mut end = start;
        while iter.peek().is_some_and(|n| end.checked_add(1) == Some(*n)) {
            end = iter.next().unwrap()
        }
        ranges.push(if start == end {
            start.to_string()
        } else {
            format!("{start}-{end}")
        });
    }
    ranges.join(",")
}
fn number(v: &Value) -> Answer<u64> {
    v.as_str()
        .and_then(|s| s.parse().ok())
        .ok_or("aria2 RPC: invalid metric".into())
}
fn progress(v: &Value, j: &mut Job) -> Answer<()> {
    j.bytes = number(&v["completedLength"])?;
    j.total = number(&v["totalLength"])?;
    if v["status"] == "complete" {
        j.connections = 0;
        j.speed = 0;
    } else {
        j.connections = number(&v["connections"])?.try_into().map_err(err)?;
        j.speed = number(&v["downloadSpeed"])?;
    }
    j.peak_speed = j.peak_speed.max(j.speed);
    j.stage = "downloading".into();
    Ok(())
}

pub fn run(q: &Shared, j: &Job, part: &Path) -> Result<(), Failure> {
    let local = if j.mode == "torrent" && Path::new(&j.source).is_absolute() {
        Some(torrent_data(Path::new(&j.source))?)
    } else {
        None
    };
    let mut restarts = 0;
    loop {
        let mut gid;
        {
            let mut slot = DAEMON.lock().unwrap();
            let d = daemon(&mut slot)?;
            let (limit, connections, current) = {
                let s = q.lock().unwrap();
                (
                    s.engine_budget(true),
                    s.prefs.connections,
                    s.jobs
                        .iter()
                        .find(|x| x.id == j.id)
                        .ok_or("Removed")?
                        .clone(),
                )
            };
            d.limits(limit)?;
            gid = d.add(&current, part, connections, local.clone())?;
            if let Err(e) = d.rpc.call("unpause", json!([gid])) {
                d.remove(&gid);
                return Err(e.into());
            }
            d.gids.insert(j.id, gid.clone());
        }
        let mut errors = 0;
        loop {
            thread::sleep(Duration::from_millis(250));
            let mut slot = DAEMON.lock().unwrap();
            let Some(d) = slot.as_mut().filter(|d| d.gids.get(&j.id) == Some(&gid)) else {
                break;
            };
            if d.child.try_wait().map_err(err)?.is_some() {
                break;
            }
            // Poll the live schedule and configure changes without doing RPC under the queue lock.
            let limit = q.lock().unwrap().engine_budget(true);
            let result = d.limits(limit).and_then(|_| {
                d.rpc.call(
                    "tellStatus",
                    json!([
                        gid,
                        [
                            "status",
                            "followedBy",
                            "completedLength",
                            "totalLength",
                            "connections",
                            "downloadSpeed",
                            "errorCode",
                            "errorMessage"
                        ]
                    ]),
                )
            });
            let v = match result {
                Ok(v) => {
                    errors = 0;
                    v
                }
                Err(e) => {
                    errors += 1;
                    if errors < 3 {
                        continue;
                    }
                    d.remove(&gid);
                    d.gids.remove(&j.id);
                    return Err(e.into());
                }
            };
            if let Some(next) = v["followedBy"][0].as_str() {
                let _ = d.rpc.call("removeDownloadResult", json!([gid]));
                gid = next.into();
                d.gids.insert(j.id, gid.clone());
                continue;
            }
            let mut metrics = Ok(());
            if let Err(e) = transfer::update(q, j.id, |item| metrics = progress(&v, item)) {
                let _ = d.rpc.call("pause", json!([gid]));
                d.remove(&gid);
                d.gids.remove(&j.id);
                return Err(e.into());
            }
            let result = match v["status"].as_str() {
                Some("active" | "waiting" | "paused") if metrics.is_ok() => continue,
                Some("complete") => metrics.map_err(Failure::Stop),
                Some("error") => {
                    let msg = format!(
                        "aria2c {}: {}",
                        v["errorCode"],
                        v["errorMessage"].as_str().unwrap_or_default()
                    );
                    Err(match v["errorCode"].as_str() {
                        Some("2" | "5" | "6" | "19" | "29") => Failure::Retry(msg),
                        _ => Failure::Stop(msg),
                    })
                }
                _ => {
                    d.remove(&gid);
                    Err("aria2 RPC: invalid status or metrics".into())
                }
            };
            d.gids.remove(&j.id);
            let _ = d.rpc.call("removeDownloadResult", json!([gid]));
            return result;
        }
        restarts += 1;
        if restarts > 1 {
            return Err("aria2c exited repeatedly".into());
        }
        transfer::update(q, j.id, |_| {})?;
    }
}

#[derive(serde::Serialize)]
pub struct TorrentFile {
    index: u32,
    path: String,
    length: u64,
}

fn torrent(q: &Shared, id: u64) -> Answer<Job> {
    q.lock()
        .unwrap()
        .jobs
        .iter()
        .find(|j| j.id == id && j.mode == "torrent")
        .cloned()
        .ok_or("Torrent not found".into())
}
#[tauri::command]
pub async fn torrent_files(q: tauri::State<'_, Shared>, id: u64) -> Answer<Vec<TorrentFile>> {
    let j = torrent(&q, id)?;
    tauri::async_runtime::spawn_blocking(move || files(j))
        .await
        .map_err(err)?
}
fn files(j: Job) -> Answer<Vec<TorrentFile>> {
    let mut slot = DAEMON.lock().unwrap();
    let part = j.dir.join(format!(".fluxdown-{}-{}.part", j.id, j.token));
    let active = slot.as_ref().and_then(|d| d.gids.get(&j.id)).cloned();
    let preview = active.is_none();
    let gid = if let Some(g) = active {
        g
    } else {
        let path = if Path::new(&j.source).is_absolute() {
            Path::new(&j.source).to_owned()
        } else {
            let Some(p) = fs::read_dir(&part)
                .ok()
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .find(|p| p.extension().is_some_and(|x| x == "torrent") && !p.is_symlink())
            else {
                return Ok(vec![]);
            };
            p
        };
        let data = torrent_data(&path)?;
        daemon(&mut slot)?.add(&j, &part, 1, Some(data))?
    };
    let d = slot.as_mut().unwrap();
    if !preview {
        let status = d.rpc.call("tellStatus", json!([gid, ["bittorrent"]]))?;
        if status["bittorrent"]["info"]["name"].is_null() {
            return Ok(vec![]);
        }
    }
    let result = d.rpc.call("getFiles", json!([gid]));
    if preview {
        d.remove(&gid)
    }
    let mut files = Vec::new();
    for f in result?.as_array().ok_or("Invalid torrent files")? {
        let path = Path::new(f["path"].as_str().ok_or("Missing path")?);
        if path.as_os_str().is_empty() {
            continue;
        }
        files.push(TorrentFile {
            index: number(&f["index"])?.try_into().map_err(err)?,
            path: path
                .strip_prefix(&part)
                .unwrap_or(path)
                .display()
                .to_string(),
            length: number(&f["length"])?,
        });
    }
    Ok(files)
}
#[tauri::command]
pub async fn torrent_select(
    q: tauri::State<'_, Shared>,
    id: u64,
    mut indexes: Vec<u32>,
) -> Answer<()> {
    indexes.sort_unstable();
    indexes.dedup();
    if indexes.first() == Some(&0) {
        return Err("Invalid torrent index".into());
    }
    let q = q.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let slot = DAEMON.lock().unwrap();
        let j = torrent(&q, id)?;
        let active = slot
            .as_ref()
            .and_then(|d| d.gids.get(&id).map(|gid| (&d.rpc, gid)));
        let count = if let Some((rpc, gid)) = active {
            let result = rpc.call("getFiles", json!([gid]))?;
            let count = result.as_array().ok_or("Invalid torrent files")?.len();
            if count == 0 || indexes.last().is_some_and(|i| *i as usize > count) {
                return Err("Invalid torrent index".into());
            }
            count
        } else {
            0
        };
        let apply = |ids: &[u32]| -> Answer<()> {
            if let Some((rpc, gid)) = active {
                let range = if ids.is_empty() {
                    format!("1-{count}")
                } else {
                    selection(ids)
                };
                rpc.call("changeOption", json!([gid,{"select-file":range}]))?;
            }
            Ok(())
        };
        apply(&indexes)?;
        let saved = q.lock().unwrap().change(|s| {
            let item = s
                .jobs
                .iter_mut()
                .find(|x| x.id == id && x.token == j.token && x.status != "done")
                .ok_or("Torrent unavailable")?;
            item.files_selected = indexes;
            Ok(())
        });
        if saved.is_err() {
            apply(&j.files_selected)?
        }
        saved
    })
    .await
    .map_err(err)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    #[test]
    fn rpc_status() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let rpc = Rpc::new(listener.local_addr().unwrap().port(), "secret");
        let server = thread::spawn(move || {
            let mut r = BufReader::new(listener.accept().unwrap().0);
            let mut len = 0;
            for line in r.by_ref().lines() {
                let line = line.unwrap();
                if line.is_empty() {
                    break;
                }
                if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                    len = n.trim().parse().unwrap()
                }
            }
            let mut body = vec![0; len];
            r.read_exact(&mut body).unwrap();
            assert_eq!(
                serde_json::from_slice::<Value>(&body).unwrap(),
                json!({"jsonrpc":"2.0","id":1,"method":"aria2.tellStatus","params":["token:secret","abc"]})
            );
            let response=json!({"id":1,"jsonrpc":"2.0","result":{"status":"active","completedLength":"327680","totalLength":"1048576","connections":"1","downloadSpeed":"330655"}}).to_string();
            write!(
                r.get_mut(),
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
                response.len(),
                response
            )
            .unwrap();
        });
        let mut j = Job::default();
        progress(&rpc.call("tellStatus", json!(["abc"])).unwrap(), &mut j).unwrap();
        server.join().unwrap();
        assert_eq!(
            (j.bytes, j.total, j.connections, j.speed),
            (327680, 1048576, 1, 330655)
        );
    }
    #[test]
    fn file_ranges() {
        assert_eq!(selection(&[5, 1, 4, 3, 4]), "1,3-5");
        assert_eq!(selection(&[]), "");
    }
}
