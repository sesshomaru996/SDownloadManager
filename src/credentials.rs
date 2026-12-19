use crate::queue::{Answer, Job, err};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use std::ffi::c_void;
use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    ptr::{null, null_mut},
    sync::{Mutex, OnceLock},
};
use windows_sys::Win32::Foundation::LocalFree;

#[repr(C)]
#[derive(Default)]
struct Blob {
    size: u32,
    data: *mut u8,
}
const CRYPTPROTECT_UI_FORBIDDEN: u32 = 1;

#[link(name = "crypt32")]
unsafe extern "system" {
    fn CryptProtectData(
        input: *const Blob,
        description: *const u16,
        entropy: *const Blob,
        reserved: *const c_void,
        prompt: *const c_void,
        flags: u32,
        result: *mut Blob,
    ) -> i32;
    fn CryptUnprotectData(
        input: *const Blob,
        description: *mut *mut u16,
        entropy: *const Blob,
        reserved: *const c_void,
        prompt: *const c_void,
        flags: u32,
        result: *mut Blob,
    ) -> i32;
}

static FILE: OnceLock<PathBuf> = OnceLock::new();
static LOCK: Mutex<()> = Mutex::new(());
type Sites = BTreeMap<String, String>;

pub fn init(path: PathBuf) {
    let _ = FILE.set(path);
}

fn crypt(bytes: &[u8], protect: bool) -> Answer<Vec<u8>> {
    let input = Blob {
        size: bytes.len().try_into().map_err(err)?,
        data: bytes.as_ptr().cast_mut(),
    };
    let mut out = Blob::default();
    // DPAPI owns the result until LocalFree; the input lives through the call.
    unsafe {
        let ok = if protect {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 {
            return Err(err(std::io::Error::last_os_error()));
        }
        let data = std::slice::from_raw_parts(out.data, out.size as usize).to_vec();
        LocalFree(out.data.cast());
        Ok(data)
    }
}

const PREFIX: &str = "dpapi:";
pub fn passwords<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    use serde::de::Error;
    Vec::<String>::deserialize(d)?
        .into_iter()
        .map(|s| {
            if s.starts_with(PREFIX) {
                return Ok(s);
            }
            let encrypted = crypt(s.as_bytes(), true).map_err(D::Error::custom)?;
            Ok(format!("{PREFIX}{}", STANDARD.encode(encrypted)))
        })
        .collect()
}

pub fn password(value: &str) -> Answer<String> {
    let data = STANDARD
        .decode(value.strip_prefix(PREFIX).ok_or("Invalid password")?)
        .map_err(err)?;
    String::from_utf8(crypt(&data, false)?).map_err(err)
}

fn read() -> Answer<Sites> {
    let Some(path) = FILE.get() else {
        return Ok(Sites::new());
    };
    match fs::read(path) {
        Ok(data) => serde_json::from_slice(&crypt(&data, false)?).map_err(err),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Sites::new()),
        Err(e) => Err(err(e)),
    }
}

#[derive(Deserialize)]
pub struct Entry {
    host: String,
    username: String,
    password: String,
    headers: String,
}

impl Entry {
    fn validate(self) -> Answer<(String, String)> {
        let host = url::Host::parse(self.host.trim()).map_err(err)?.to_string();
        let headers = if self.headers.is_empty() {
            if self.username.is_empty() || self.username.contains(':') {
                return Err("Invalid username".into());
            }
            format!(
                "Authorization: Basic {}",
                STANDARD.encode(format!("{}:{}", self.username, self.password))
            )
        } else {
            self.headers
        };
        if headers.len() > 32768
            || headers.lines().any(|l| {
                l.contains(char::is_control)
                    || !l.split_once(':').is_some_and(|(k, v)| {
                        matches!(k.to_ascii_lowercase().as_str(), "authorization" | "cookie")
                            && !v.trim().is_empty()
                    })
            })
        {
            return Err("Cookie / Authorization".into());
        }
        Ok((host, headers))
    }
}
#[tauri::command]
pub fn site_logins(
    q: tauri::State<crate::queue::Shared>,
    entry: Option<Entry>,
    remove: Option<String>,
) -> Answer<Vec<String>> {
    let _guard = LOCK.lock().unwrap();
    let mut sites = read()?;
    if entry.is_some() || remove.is_some() {
        if let Some(host) = remove {
            sites.remove(&host);
        }
        if let Some(e) = entry {
            let (k, v) = e.validate()?;
            sites.insert(k, v);
        }
        let path = FILE.get().ok_or("Missing credentials path")?;
        let tmp = path.with_extension("tmp");
        fs::write(
            &tmp,
            crypt(&serde_json::to_vec(&sites).map_err(err)?, true)?,
        )
        .map_err(err)?;
        fs::rename(tmp, path).map_err(err)?;
        let mut state = q.lock().unwrap();
        let tokens = LOGIN_TOKENS.lock().unwrap();
        for j in &mut state.jobs {
            if tokens.contains(&j.token)
                && let Ok(u) = url::Url::parse(&j.source)
            {
                j.headers = u
                    .host_str()
                    .and_then(|h| sites.get(h))
                    .cloned()
                    .unwrap_or_default();
                if j.headers.is_empty() && j.status == "queued" {
                    j.status = "paused".into()
                }
            }
        }
    }
    Ok(sites.into_keys().collect())
}

static LOGIN_TOKENS: Mutex<std::collections::BTreeSet<String>> =
    Mutex::new(std::collections::BTreeSet::new());

#[tauri::command(rename = "headers")]
pub fn edit_headers(q: tauri::State<crate::queue::Shared>, id: u64) -> Answer<String> {
    let headers = crate::headers(q.clone(), id)?;
    if q.lock()
        .unwrap()
        .jobs
        .iter()
        .any(|j| j.id == id && LOGIN_TOKENS.lock().unwrap().contains(&j.token))
    {
        return Ok(String::new());
    }
    Ok(headers)
}

pub fn restore(q: &crate::queue::Shared) {
    let mut state = q.lock().unwrap();
    for job in &mut state.jobs {
        if job.private_headers && job.status != "done" {
            apply(job)
        }
    }
}

pub fn apply(j: &mut Job) {
    if j.mode != "http" || !j.headers.is_empty() {
        return;
    }
    if let Ok(u) = url::Url::parse(&j.source)
        && matches!(u.scheme(), "http" | "https")
        && let Some(host) = u.host_str()
        && let Ok(mut sites) = read()
        && let Some(value) = sites.remove(host)
    {
        j.headers = value;
        j.private_headers = true;
        LOGIN_TOKENS.lock().unwrap().insert(j.token.clone());
    }
}

#[cfg(windows)]
#[test]
fn dpapi_roundtrip() {
    let (host, header) = Entry {
        host: "EXAMPLE.com".into(),
        username: "a".into(),
        password: "b".into(),
        headers: String::new(),
    }
    .validate()
    .unwrap();
    assert_eq!(host, "example.com");
    assert_eq!(header, "Authorization: Basic YTpi");
    assert!(
        Entry {
            host: "example.org".into(),
            username: String::new(),
            password: String::new(),
            headers: "Cookie: abc\nHost: other".into()
        }
        .validate()
        .is_err()
    );
    let prefs: crate::queue::Preferences =
        serde_json::from_str(r#"{"extract_passwords":["example-secret"]}"#).unwrap();
    assert!(
        !serde_json::to_string(&prefs)
            .unwrap()
            .contains("example-secret")
    );
    assert_eq!(
        password(&prefs.extract_passwords[0]).unwrap(),
        "example-secret"
    );
    let bytes = crypt(header.as_bytes(), true).unwrap();
    assert_ne!(bytes, header.as_bytes());
    assert_eq!(crypt(&bytes, false).unwrap(), header.as_bytes());
}
