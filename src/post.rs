use crate::queue::{Answer, Job, Preferences, Shared, err};
use sha2::Digest;
use std::{
    fs,
    io::{self, Read},
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
};

fn parse(value: &str) -> Answer<String> {
    let value = value.trim().to_ascii_lowercase();
    let valid = value.split_once(':').is_some_and(|(alg, h)| {
        let len = match alg {
            "sha256" => 64,
            "sha1" => 40,
            "md5" => 32,
            _ => return false,
        };
        h.len() == len && h.bytes().all(|b| b.is_ascii_hexdigit())
    });
    if valid || value.is_empty() {
        Ok(value)
    } else {
        Err("Invalid checksum (sha256:… / sha1:… / md5:…)".into())
    }
}

fn sidecar(path: &Path) -> Answer<String> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("Invalid filename")?;
    for (file, single) in [
        (path.with_file_name(format!("{name}.sha256")), true),
        (path.with_file_name("SHA256SUMS"), false),
    ] {
        if path == file {
            continue;
        }
        let mut text = String::new();
        match fs::File::open(file) {
            Ok(f) => {
                f.take(8 * 1024 * 1024)
                    .read_to_string(&mut text)
                    .map_err(err)?;
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(err(e)),
        }
        for line in text.trim_start_matches('\u{feff}').lines() {
            let (hash, target) = line
                .trim()
                .split_once(char::is_whitespace)
                .unwrap_or((line.trim(), ""));
            let target = target
                .trim_start()
                .trim_start_matches('*')
                .trim_start_matches("./");
            if (target.is_empty() && single) || target == name {
                return parse(&format!("sha256:{hash}"));
            }
        }
    }
    Ok(String::new())
}

fn hash<D: Digest + io::Write + Default>(file: &mut fs::File) -> Answer<String> {
    let mut h = D::default();
    io::copy(file, &mut h).map_err(err)?;
    Ok(hex::encode(h.finalize()))
}

fn verify(path: &Path, expected: &str) -> Answer<bool> {
    let mut file = fs::File::open(path).map_err(err)?;
    let (alg, value) = expected.split_once(':').ok_or("Invalid checksum")?;
    let actual = match alg {
        "sha256" => hash::<sha2::Sha256>(&mut file)?,
        "sha1" => hash::<sha1::Sha1>(&mut file)?,
        "md5" => {
            let output = Command::new(r"C:\Windows\System32\certutil.exe")
                .creation_flags(0x08000000)
                .arg("-hashfile")
                .arg(path)
                .arg("MD5")
                .output()
                .map_err(err)?;
            if !output.status.success() {
                return Err("MD5 failed".into());
            }
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .map(|l| l.trim().replace(' ', ""))
                .find(|l| l.len() == 32 && l.bytes().all(|b| b.is_ascii_hexdigit()))
                .ok_or("Invalid MD5")?
                .to_ascii_lowercase()
        }
        _ => return Err("Invalid checksum".into()),
    };
    Ok(actual == value)
}

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct Checksum {
    pub checksum: String,
    pub checksum_ok: Option<bool>,
}

#[tauri::command]
pub fn set_checksum(q: tauri::State<Shared>, id: u64, checksum: String) -> Answer<()> {
    let checksum = parse(&checksum)?;
    let mut state = q.lock().unwrap();
    state.change(|s| {
        let j = s
            .jobs
            .iter_mut()
            .find(|j| j.id == id)
            .ok_or("Missing job")?;
        s.prefs.checksums.insert(
            j.token.clone(),
            Checksum {
                checksum,
                checksum_ok: None,
            },
        );
        Ok(())
    })?;
    let j = state.jobs.iter().find(|j| j.id == id).unwrap();
    if j.status == "done" {
        start(q.inner(), j, &state.prefs, false)
    }
    Ok(())
}

pub fn after_complete(q: &Shared, j: &Job, prefs: &Preferences) {
    if j.status == "error" && prefs.notify_errors {
        crate::desktop::failed(&j.name)
    }
    if j.status == "done" {
        start(q, j, prefs, prefs.auto_extract)
    }
}

fn start(q: &Shared, j: &Job, prefs: &Preferences, extract_after: bool) {
    if matches!(j.mode.as_str(), "upload" | "metadata" | "torrent") {
        return;
    }
    let expected = prefs
        .checksums
        .get(&j.token)
        .map(|check| check.checksum.clone())
        .unwrap_or_default();
    let prefs = extract_after.then(|| prefs.clone());
    let (q, token, path) = (q.clone(), j.token.clone(), j.dir.join(&j.name));
    thread::spawn(move || {
        let process = || -> Answer<()> {
            let checksum = if expected.is_empty() {
                sidecar(&path)?
            } else {
                parse(&expected)?
            };
            let ok = if checksum.is_empty() {
                None
            } else {
                Some(verify(&path, &checksum)?)
            };
            {
                let mut s = q.lock().unwrap();
                if !s
                    .jobs
                    .iter()
                    .any(|j| j.token == token && j.status == "done")
                    || s.prefs
                        .checksums
                        .get(&token)
                        .map(|c| c.checksum.as_str())
                        .unwrap_or_default()
                        != expected
                {
                    return Ok(());
                }
                if ok.is_some() {
                    s.change(|s| {
                        s.prefs.checksums.insert(
                            token,
                            Checksum {
                                checksum,
                                checksum_ok: ok,
                            },
                        );
                        Ok(())
                    })?;
                }
            }
            if ok == Some(false) {
                return Err("Checksum mismatch".into());
            }
            if let Some(p) = prefs {
                extract(&path, &p)?
            }
            Ok(())
        };
        if let Err(e) = process() {
            q.lock().unwrap().warning = format!("{}: {e}", path.display())
        }
    });
}

fn safe(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(['/', '\\'])
        && !name.contains([':', '*', '?', '[', ']'])
        && !name.contains(char::is_control)
        && name.split(['/', '\\']).all(|part| {
            if part == "." || part.is_empty() {
                return true;
            }
            let stem = part.split('.').next().unwrap().trim().to_uppercase();
            !part.ends_with(['.', ' '])
                && !matches!(
                    stem.as_str(),
                    "CON" | "PRN" | "NUL" | "AUX" | "CONIN$" | "CONOUT$"
                )
                && !(stem.len() == 4
                    && (stem.starts_with("COM") || stem.starts_with("LPT"))
                    && stem.ends_with(|c: char| c.is_ascii_digit()))
        })
}

fn seven_zip() -> Option<PathBuf> {
    let local = std::env::current_exe().ok()?.with_file_name("7z.exe");
    std::iter::once(local)
        .chain(
            std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
                .filter(|d| d.is_absolute())
                .map(|d| d.join("7z.exe")),
        )
        .find(|p| p.is_file())
}

const TAR: &str = r"C:\Windows\System32\tar.exe";
use windows_sys::Win32::System::JobObjects::*;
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
fn spawn(cmd: &mut Command) -> Answer<(std::process::Child, OwnedHandle)> {
    let mut child = cmd
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(err)?;
    let _guard = match guard(&child) {
        Ok(g) => g,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(err(e));
        }
    };
    Ok((child, _guard))
}

fn extract(path: &Path, p: &Preferences) -> Answer<()> {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("Invalid archive")?;
    let Some(ext) = [".tar.gz", ".tgz", ".tar", ".zip", ".rar", ".7z"]
        .into_iter()
        .find(|e| name.to_ascii_lowercase().ends_with(e))
    else {
        return Ok(());
    };
    let stem = &name[..name.len() - ext.len()];
    if !safe(stem) || stem == "." {
        return Err("Invalid archive name".into());
    }
    let dest = path.with_file_name(stem);
    if dest.exists() {
        return Err("Destination exists".into());
    }
    let seven = if matches!(ext, ".rar" | ".7z") {
        seven_zip()
    } else {
        None
    };
    let mut passwords = vec![String::new()];
    if seven.is_some() {
        for s in &p.extract_passwords {
            passwords.push(format!("-p{}", crate::credentials::password(s)?))
        }
    }
    for password in passwords {
        let command = |op: &str| {
            let mut cmd = Command::new(seven.as_deref().unwrap_or(Path::new(TAR)));
            if seven.is_some() {
                cmd.args([op, "-sccUTF-8", "-y"]);
                if !password.is_empty() {
                    cmd.arg(&password);
                }
                if op == "l" {
                    cmd.args(["-slt", "-ba"]);
                } else {
                    cmd.arg("-so");
                }
                cmd.arg("--").arg(path);
            } else {
                cmd.arg(op).arg(path);
            }
            cmd
        };
        let (listing, _guard) = spawn(&mut command(if seven.is_some() { "l" } else { "-tf" }))?;
        let list = listing.wait_with_output().map_err(err)?;
        if !list.status.success() {
            continue;
        }
        let text = String::from_utf8(list.stdout).map_err(err)?;
        if p.extract_delete && seven.is_none() {
            let (listing, _guard) = spawn(&mut command("-tvf"))?;
            let detail = listing.wait_with_output().map_err(err)?;
            let entries = String::from_utf8(detail.stdout).map_err(err)?;
            if !detail.status.success()
                || entries.lines().count() != text.lines().count()
                || entries.lines().any(|line| !line.starts_with(['-', 'd']))
            {
                return Err("Archive contains unsupported entries".into());
            }
        }
        let mut files = vec![];
        let mut dirs = vec![];
        if seven.is_some() {
            for entry in text
                .split("\r\n\r\n")
                .flat_map(|s| s.split("\n\n"))
                .filter(|s| !s.trim().is_empty())
            {
                if entry.lines().any(|line| {
                    line.starts_with("Symbolic Link = ")
                        || line.starts_with("Hard Link = ")
                        || line.starts_with("Alternate Stream = +")
                }) {
                    return Err("Archive contains unsupported entries".into());
                }
                let file = entry
                    .lines()
                    .next()
                    .and_then(|l| l.strip_prefix("Path = "))
                    .ok_or("Invalid listing")?;
                if entry
                    .lines()
                    .any(|l| l.starts_with("Folder = +") || l.starts_with("Attributes = D"))
                {
                    dirs.push(file)
                } else {
                    files.push(file)
                }
            }
        } else {
            for file in text.lines() {
                if file.ends_with(['/', '\\']) {
                    dirs.push(file)
                } else {
                    files.push(file)
                }
            }
        }
        if files.is_empty() || files.iter().chain(&dirs).any(|f| !safe(f)) {
            return Err("Unsafe or empty archive".into());
        }
        // Only the parent creates paths; archive links and reparse points cannot be installed.
        let tmp = path.with_file_name(format!(".fluxdown-{:016x}", getrandom::u64().map_err(err)?));
        fs::create_dir(&tmp).map_err(err)?;
        let unpack = || -> Answer<bool> {
            for dir in dirs {
                fs::create_dir_all(tmp.join(dir)).map_err(err)?;
            }
            for file in files {
                let out = tmp.join(file);
                fs::create_dir_all(out.parent().unwrap()).map_err(err)?;
                let mut target = fs::File::create_new(out).map_err(err)?;
                let mut cmd = command(if seven.is_some() { "x" } else { "-xOf" });
                if seven.is_none() {
                    cmd.arg("--");
                }
                cmd.arg(file);
                let (mut child, _guard) = spawn(&mut cmd)?;
                io::copy(&mut child.stdout.take().unwrap(), &mut target).map_err(err)?;
                if !child.wait().map_err(err)?.success() {
                    return Ok(false);
                }
            }
            Ok(true)
        };
        match unpack() {
            Ok(true) => {
                if let Err(e) = fs::rename(&tmp, &dest) {
                    let _ = fs::remove_dir_all(&tmp);
                    return Err(err(e));
                }
            }
            result => {
                let _ = fs::remove_dir_all(&tmp);
                result?;
                continue;
            }
        }
        if p.extract_delete {
            fs::remove_file(path).map_err(err)?;
        }
        return Ok(());
    }
    Err("Extraction failed".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn traversal() {
        for s in [
            "../a",
            r"a\..\b",
            "/a",
            r"C:\x",
            r"\\host\a",
            "a:stream",
            "a/.. /x",
            "NUL.txt",
            "./../a",
            "a/*",
        ] {
            assert!(!safe(s), "{s}")
        }
        assert!(safe("./a/b.txt"));
    }
    #[test]
    fn tar_roundtrip() {
        let dir = std::env::temp_dir().join(format!("unpack-{}", getrandom::u64().unwrap()));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("a.txt"), "hello").unwrap();
        let archive = dir.join("sample.zip");
        assert!(
            Command::new(TAR)
                .current_dir(&dir)
                .args(["-acf", "sample.zip", "a.txt"])
                .status()
                .unwrap()
                .success()
        );
        extract(&archive, &Preferences::default()).unwrap();
        assert_eq!(fs::read(dir.join("sample/a.txt")).unwrap(), b"hello");
        assert!(archive.exists());
        let delete = Preferences {
            extract_delete: true,
            ..Default::default()
        };
        assert!(extract(&archive, &delete).is_err());
        assert!(archive.exists());
        let other = dir.join("next.zip");
        fs::rename(archive, &other).unwrap();
        extract(&other, &delete).unwrap();
        assert!(!other.exists());
        assert_eq!(fs::read(dir.join("next/a.txt")).unwrap(), b"hello");
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn sums() {
        let dir = std::env::temp_dir().join(format!("sum-{}", getrandom::u64().unwrap()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("a b.txt");
        fs::write(&path, b"abc").unwrap();
        let h = hex::encode(sha2::Sha256::digest(b"abc"));
        fs::write(dir.join("SHA256SUMS"), format!("bad  x\n{h} *a b.txt\n")).unwrap();
        let sum = sidecar(&path).unwrap();
        assert_eq!(sum, format!("sha256:{h}"));
        fs::write(dir.join("a b.txt.sha256"), "0".repeat(64)).unwrap();
        assert!(!verify(&path, &sidecar(&path).unwrap()).unwrap());
        assert!(verify(&path, &sum).unwrap());
        assert!(parse("sha1:abc").is_err());
        assert!(
            verify(
                &path,
                &parse("MD5:900150983cd24fb0d6963f7d28e17f72").unwrap()
            )
            .unwrap()
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
