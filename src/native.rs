use crate::queue::{Answer, Job, Shared, err};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

const HOST: &str = "app.fluxdown.desktop";
const REGISTRY: &str = r"Software\Google\Chrome\NativeMessagingHosts\app.fluxdown.desktop";
const ORIGIN: &str = "chrome-extension://cddendeohfpeakiapfahpcchkfddppjd/";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Request {
    url: String,
    #[serde(default)]
    stream: bool,
}

impl Request {
    fn validate(&self) -> Answer<()> {
        let u = url::Url::parse(&self.url).map_err(err)?;
        if self.url.len() > 4096
            || !matches!(u.scheme(), "http" | "https")
            || !u.username().is_empty()
            || u.password().is_some()
            || self.url != u.as_str()
        {
            return Err("Invalid URL".into());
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
fn inbox(
    root: &Path,
    update: impl FnOnce(&mut Vec<Request>) -> Answer<()>,
) -> Answer<Vec<Request>> {
    let lock = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join("chrome.lock"))
        .map_err(err)?;
    lock.lock().map_err(err)?;
    let path = root.join("chrome-inbox.json");
    let mut pending = match fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(err)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(err(e)),
    };
    update(&mut pending)?;
    replace(&path, &serde_json::to_vec(&pending).map_err(err)?)?;
    Ok(pending)
}

fn receive(mut input: impl Read, root: &Path) -> Answer<String> {
    let mut header = [0; 4];
    input.read_exact(&mut header).map_err(err)?;
    let len = u32::from_le_bytes(header);
    if !(1..=8192).contains(&len) {
        return Err("Invalid message size".into());
    }
    let mut bytes = vec![0; len as usize];
    input.read_exact(&mut bytes).map_err(err)?;
    if bytes == br#"{"ping":true}"# {
        let path = root.join("queue.json");
        if !path.exists() {
            return Ok(String::new());
        }
        let queue: serde_json::Value =
            serde_json::from_slice(&fs::read(path).map_err(err)?).map_err(err)?;
        return Ok(queue["prefs"]["capture_types"]
            .as_str()
            .unwrap_or_default()
            .into());
    }
    let request: Request = serde_json::from_slice(&bytes).map_err(err)?;
    request.validate()?;
    inbox(root, |pending| {
        if !pending.iter().any(|p| p.url == request.url) {
            if pending.len() >= 32 {
                return Err("Inbox full".into());
            }
            pending.push(request);
        }
        Ok(())
    })?;
    Ok(String::new())
}

pub fn run_host() -> bool {
    let Some(arg) = env::args_os().nth(1) else {
        return false;
    };
    if !arg.to_string_lossy().starts_with("chrome-extension://") {
        return false;
    }
    let result = (|| -> Answer<String> {
        let path = registration()?.ok_or("Not installed")?;
        if arg != ORIGIN || fs::read(&path).map_err(err)? != manifest()? {
            return Err("Invalid origin or host".into());
        }
        receive(
            io::stdin().lock(),
            path.parent().ok_or("Missing host directory")?,
        )
    })();
    let body =
        serde_json::json!({"ok":result.is_ok(),"types":result.unwrap_or_default()}).to_string();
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

#[tauri::command]
pub fn native_bridge(
    q: tauri::State<Shared>,
    op: String,
    source: Option<String>,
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
            registry
                .create_subkey(REGISTRY)
                .map_err(err)?
                .0
                .set_value("", &path.to_str().ok_or("Invalid manifest path")?)
                .map_err(err)?;
            None
        }
        "uninstall" => {
            if current.as_ref() == Some(&path) {
                registry.delete_subkey(REGISTRY).map_err(err)?;
                if path.exists() {
                    fs::remove_file(&path).map_err(err)?;
                }
            }
            None
        }
        "approve" | "reject" => Some(inbox(&root, |pending| {
            let source = source.ok_or("Missing URL")?;
            let index = pending
                .iter()
                .position(|p| p.url == source)
                .ok_or("Request expired")?;
            let request = pending.remove(index);
            if op == "approve" {
                request.validate()?;
                let mut state = q.lock().unwrap();
                let job = Job {
                    source,
                    dir: state.dir.clone(),
                    limit: state.prefs.limit,
                    mode: if request.stream {
                        "stream".into()
                    } else {
                        state.prefs.mode.clone()
                    },
                    ..Default::default()
                };
                state.add_batch(vec![job])?;
            }
            Ok(())
        })?),
        "status" => None,
        _ => return Err("Invalid operation".into()),
    };
    let list = root.join("chrome-inbox.json");
    let requests = match pending {
        Some(items) => items,
        None if list.exists() => {
            serde_json::from_slice(&fs::read(list).map_err(err)?).map_err(err)?
        }
        None => Vec::new(),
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
    fn inbox_frames() {
        let dir = env::temp_dir().join(format!("native-{}", getrandom::u64().unwrap()));
        fs::create_dir(&dir).unwrap();
        let send = |s: &str| {
            let mut data = (s.len() as u32).to_le_bytes().to_vec();
            data.extend(s.as_bytes());
            receive(&*data, &dir)
        };
        assert!(receive(&u32::MAX.to_le_bytes()[..], &dir).is_err());
        assert!(send(r#"{"url":"file:///private"}"#).is_err());
        assert!(send(r#"{"url":"https://x:y@example.org/"}"#).is_err());
        assert!(send(r#"{"url":"https://example.org/","headers":"private"}"#).is_err());
        fs::write(
            dir.join("queue.json"),
            r#"{"prefs":{"capture_types":"zip,mp4"}}"#,
        )
        .unwrap();
        assert_eq!(send(r#"{"ping":true}"#).unwrap(), "zip,mp4");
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
