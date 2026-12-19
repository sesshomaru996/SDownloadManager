use crate::queue::{Answer, err};
use crate::transfer::{command, remote};
use serde::Deserialize;
use std::{io::Write, process::Stdio, sync::Mutex};

pub fn portable_config(root: &std::path::Path) {
    if root.ends_with("data") {
        // Windows: all rclone children, including transfers, inherit this path.
        unsafe { std::env::set_var("RCLONE_CONFIG", root.join("rclone.conf")) };
    }
}

#[derive(Deserialize)]
pub struct Connection {
    name: String,
    protocol: String,
    address: String,
    port: u16,
    user: String,
    password: String,
    known_hosts: String,
}

impl Connection {
    fn settings(&self) -> Answer<Vec<(&'static str, String)>> {
        component(&self.name)?;
        remote(&format!("{}:", self.name))?;
        if self.name.len() > 64
            || self.port == 0
            || self.user.trim().is_empty()
            || self.password.is_empty()
            || self.password.len() > 2048
            || [&self.address, &self.user, &self.known_hosts, &self.password]
                .iter()
                .any(|v| v.chars().any(char::is_control))
        {
            return Err("Invalid connection details".into());
        }
        let mut options = vec![("user", self.user.clone())];
        if self.protocol == "webdav" {
            let url = url::Url::parse(&self.address).map_err(err)?;
            if !matches!(url.scheme(), "http" | "https")
                || !url.username().is_empty()
                || url.password().is_some()
                || url.query().is_some()
                || url.fragment().is_some()
            {
                return Err(
                    "Use an HTTP(S) WebDAV URL without credentials, query or fragment".into(),
                );
            }
            options.extend([("url", url.to_string()), ("vendor", "other".into())]);
            return Ok(options);
        }
        let host = url::Host::parse(&self.address).map_err(err)?;
        options.extend([("host", host.to_string()), ("port", self.port.to_string())]);
        match self.protocol.as_str() {
            "ftp" => (),
            "ftpes" => options.push(("explicit_tls", "true".into())),
            "ftps" => options.push(("tls", "true".into())),
            "sftp" => {
                let file = std::path::Path::new(&self.known_hosts);
                if !file.is_absolute() || !file.is_file() {
                    return Err("Select an existing known_hosts file".into());
                }
                options.extend([
                    ("known_hosts_file", self.known_hosts.clone()),
                    ("shell_type", "none".into()),
                ]);
            }
            _ => return Err("Unsupported protocol".into()),
        }
        Ok(options)
    }
}

// Keep the raw password out of process arguments and diagnostics.
fn obscure(password: &str) -> Answer<String> {
    let mut proc = command("rclone")
        .args(["obscure", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(err)?;
    let written = proc.stdin.take().unwrap().write_all(password.as_bytes());
    let output = proc.wait_with_output().map_err(err)?;
    written.map_err(err)?;
    let value = String::from_utf8(output.stdout).map_err(err)?;
    if !output.status.success() || value.trim().is_empty() {
        return Err("Cannot protect password".into());
    }
    Ok(value.trim().to_string())
}

#[tauri::command]
pub async fn create_remote(connection: Connection) -> Answer<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut options = connection.settings()?;
        let backend = match connection.protocol.as_str() {
            "webdav" => "webdav",
            "sftp" => "sftp",
            _ => "ftp",
        };
        options.push(("pass", obscure(&connection.password)?));
        // Probe using an ephemeral remote before touching the user's configuration.
        let mut probe = command("rclone");
        probe
            .args([
                "lsf",
                "probe:",
                "--config",
                "NUL",
                "--timeout",
                "15s",
                "--contimeout",
                "10s",
                "--retries",
                "1",
                "--low-level-retries",
                "1",
            ])
            .env("RCLONE_CONFIG_PROBE_TYPE", backend)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        for (key, value) in &options {
            probe.env(
                format!("RCLONE_CONFIG_PROBE_{}", key.to_ascii_uppercase()),
                value,
            );
        }
        if !probe.status().map_err(err)?.success() {
            return Err("connection_failed".into());
        }
        // config create replaces an existing profile. Serialize the check and write.
        static CONFIG: Mutex<()> = Mutex::new(());
        let _guard = CONFIG.lock().map_err(err)?;
        let names = String::from_utf8(rclone(&["listremotes"])?).map_err(err)?;
        let target = format!("{}:", connection.name);
        if names.lines().any(|name| name.eq_ignore_ascii_case(&target)) {
            return Err("duplicate_remote".into());
        }
        let status = command("rclone")
            .args([
                "config",
                "create",
                &connection.name,
                backend,
                "--no-output",
                "--no-obscure",
                "--ask-password=false",
            ])
            .args(options.iter().map(|(key, value)| format!("{key}={value}")))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(err)?;
        if !status.success() {
            return Err("save_failed".into());
        }
        Ok(())
    })
    .await
    .map_err(err)?
}

fn component(name: &str) -> Answer<()> {
    if matches!(name, "" | "." | "..")
        || name.trim() != name
        || name.contains(['/', '\\', ':'])
        || name.chars().any(char::is_control)
    {
        return Err("Invalid remote name".into());
    }
    Ok(())
}

fn rclone(args: &[&str]) -> Answer<Vec<u8>> {
    let result = command("rclone")
        .args(args)
        .args(["--retries", "1", "--ask-password=false"])
        .stdin(Stdio::null())
        .output()
        .map_err(err)?;
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr).trim().to_string());
    }
    Ok(result.stdout)
}

#[derive(Deserialize)]
struct Entry {
    #[serde(rename = "Name")]
    name: String,
    #[serde(rename = "IsDir")]
    is_dir: bool,
}

#[tauri::command]
pub async fn remote_action(op: String, dir: String, source: String, name: String) -> Answer<()> {
    tauri::async_runtime::spawn_blocking(move || {
        remote(&dir)?;
        let (_, path) = dir.split_once(':').ok_or("Missing remote")?;
        if !path.is_empty() {
            for part in path.split('/') {
                component(part)?;
            }
        }
        component(&name)?;
        let prefix = if path.is_empty() {
            dir.clone()
        } else {
            format!("{dir}/")
        };
        let to = format!("{prefix}{name}");
        // Recheck the destination instead of relying on the webview cache.
        let entries: Vec<Entry> =
            serde_json::from_slice(&rclone(&["lsjson", "--max-depth", "1", &dir])?).map_err(err)?;
        if entries
            .iter()
            .any(|e| e.name.to_lowercase() == name.to_lowercase())
        {
            return Err("Destination already exists".into());
        }
        match op.as_str() {
            "mkdir" => {
                rclone(&["mkdir", &to])?;
            }
            "copy" | "rename" => {
                component(&source)?;
                let entry = entries
                    .iter()
                    .find(|e| e.name == source)
                    .ok_or("Source not found")?;
                let from = format!("{prefix}{source}");
                if op == "copy" && entry.is_dir {
                    rclone(&[
                        "copy",
                        "--ignore-existing",
                        "--immutable",
                        "--create-empty-src-dirs",
                        &from,
                        &to,
                    ])?;
                } else {
                    let action = if op == "copy" { "copyto" } else { "moveto" };
                    rclone(&[action, "--ignore-existing", "--immutable", &from, &to])?;
                }
            }
            _ => return Err("Unknown remote action".into()),
        }
        Ok(())
    })
    .await
    .map_err(err)?
}

#[test]
fn validate_server_settings() {
    let mut connection = Connection {
        name: "demo-1".into(),
        protocol: "ftpes".into(),
        address: "localhost".into(),
        user: "demo".into(),
        password: "password".into(),
        known_hosts: String::new(),
        port: 21,
    };
    assert!(
        connection
            .settings()
            .unwrap()
            .contains(&("explicit_tls", "true".into()))
    );
    connection.name = "abc:bad".into();
    assert!(connection.settings().is_err());
    connection.name = "demo".into();
    connection.protocol = "sftp".into();
    assert!(connection.settings().is_err());
    connection.protocol = "webdav".into();
    connection.address = "https://example.org/dav/".into();
    assert!(connection.settings().is_ok());
    connection.address = "https://user:secret@example.org".into();
    assert!(connection.settings().is_err());
    connection.address = "https://example.org/".into();
    connection.user = "user\nother=x".into();
    assert!(connection.settings().is_err());
}

#[test]
fn remote_names_are_single_components() {
    for invalid in [
        "",
        ".",
        "..",
        "a/b",
        "a\\b",
        "bad:",
        "line\nbreak",
        " trailing ",
    ] {
        assert!(component(invalid).is_err());
    }
    assert!(component("Đồ án 2026.zip").is_ok());
}
