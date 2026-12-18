#![windows_subsystem = "windows"]
mod cli;
mod queue;
mod remote;
mod server;
mod tools;
mod transfer;
use queue::*;
use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tauri::{Manager, State};
#[tauri::command]
fn snapshot(q: State<Shared>) -> Answer<Queue> {
    Ok(q.lock().unwrap().clone())
}
#[tauri::command]
fn add(q: State<Shared>, jobs: Vec<Job>) -> Answer<()> {
    q.lock().unwrap().change(|s| {
        for j in jobs {
            s.add(j)?
        }
        Ok(())
    })
}
#[tauri::command]
fn control(q: State<Shared>, ids: Vec<u64>, op: String) -> Answer<()> {
    let mut s = q.lock().unwrap();
    if op == "show" {
        let j = s
            .jobs
            .iter()
            .find(|j| ids.contains(&j.id))
            .ok_or("Missing")?;
        let path = if j.dir.is_file() {
            j.dir.parent().unwrap()
        } else {
            &j.dir
        };
        std::process::Command::new("explorer.exe")
            .arg(path)
            .spawn()
            .map_err(err)?;
        return Ok(());
    }
    s.change(|s| {
        for id in ids {
            s.action(id, &op)?
        }
        Ok(())
    })
}
#[tauri::command]
fn headers(q: State<Shared>, id: u64) -> Answer<String> {
    q.lock()
        .unwrap()
        .jobs
        .iter()
        .find(|j| j.id == id)
        .map(|j| j.headers.clone())
        .ok_or("Missing job".into())
}
#[tauri::command]
fn edit(q: State<Shared>, job: Job) -> Answer<()> {
    q.lock().unwrap().change(|s| {
        let j = s
            .jobs
            .iter_mut()
            .find(|j| j.id == job.id && matches!(j.status.as_str(), "paused" | "error"))
            .ok_or("Pause first")?;
        if j.source != job.source {
            if j.mode != "http"
                || !matches!(
                    url::Url::parse(&job.source).map_err(err)?.scheme(),
                    "http" | "https"
                )
            {
                return Err("HTTP(S) only".into());
            }
            j.source = job.source;
            j.validator.clear()
        }
        if j.mode != "http" && !job.headers.is_empty() {
            return Err("Custom headers: HTTP only".into());
        }
        j.private_headers = !job.headers.is_empty();
        j.proxy_mode = job.proxy_mode;
        j.category = job.category;
        j.limit = job.limit;
        j.upload = job.upload;
        j.seed = job.seed;
        j.proxy = job.proxy;
        j.trackers = job.trackers;
        j.headers = job.headers;
        j.mirrors = job.mirrors;
        Ok(())
    })
}
#[tauri::command]
fn configure(q: State<Shared>, dir: PathBuf, parallel: usize) -> Answer<()> {
    if !dir.is_absolute() || parallel > 128 {
        return Err("Invalid settings".into());
    }
    q.lock().unwrap().change(|s| {
        s.dir = dir;
        s.parallel = if parallel == 0 { usize::MAX } else { parallel };
        Ok(())
    })
}
fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let root = app.path().app_local_data_dir()?;
            fs::create_dir_all(&root)?;
            let lock = fs::File::options()
                .create(true)
                .write(true)
                .truncate(false)
                .open(root.join("queue.lock"))?;
            if lock.try_lock().is_err() {
                rfd::MessageDialog::new()
                    .set_title("FluxDown")
                    .set_description("FluxDown is already running.")
                    .show();
                std::process::exit(0)
            }
            app.manage(lock);
            let s = Queue::load(root.join("queue.json"), app.path().download_dir()?)
                .map_err(std::io::Error::other)?;
            let q = Arc::new(Mutex::new(s));
            app.manage(q.clone());
            schedule(q);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            snapshot,
            add,
            control,
            edit,
            headers,
            configure,
            tools::pick,
            tools::tool,
            tools::inspect,
            server::server,
            remote::remote_action,
            cli::startup
        ])
        .run(tauri::generate_context!())
        .expect("FluxDown")
}

#[cfg(test)]
mod tests;
