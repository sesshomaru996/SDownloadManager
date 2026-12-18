use crate::queue::{Answer, err};
use crate::transfer::{command, remote};
use serde::Deserialize;
use std::process::Stdio;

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
