#![windows_subsystem = "windows"]
mod cli;
mod clipboard;
mod credentials;
mod desktop;
mod events;
mod native;
mod organize;
mod post;
mod queue;
mod remote;
mod server;
mod tools;
mod toast;
mod aria;
mod transfer;
mod ytdlp;
use queue::*;
use std::{
    collections::HashSet,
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
fn add(q: State<Shared>, jobs: Vec<Job>) -> Answer<usize> {
    q.lock().unwrap().add_batch(jobs)
}
#[tauri::command]
fn add_checked(q: State<Shared>, jobs: Vec<Job>, on_duplicate: String) -> Answer<AddResult> {
    q.lock().unwrap().checked(jobs, &on_duplicate)
}
#[tauri::command]
fn migrate_rules(q: State<Shared>, rules: Vec<SiteRule>) -> Answer<()> {
    q.lock().unwrap().change(|s| {
        for rule in rules {
            if !s
                .prefs
                .site_rules
                .iter()
                .any(|r| r.host.eq_ignore_ascii_case(&rule.host))
            {
                s.prefs.site_rules.push(rule)
            }
        }
        s.prefs.validate()
    })
}
#[tauri::command]
fn export_list(q: State<Shared>, kind: String, path: PathBuf) -> Answer<()> {
    q.lock().unwrap().export_list(&kind, &path)
}
#[tauri::command]
fn import_list(q: State<Shared>, path: PathBuf) -> Answer<AddResult> {
    q.lock().unwrap().import_list(&path)
}
#[tauri::command]
fn export_settings(q: State<Shared>, app: tauri::AppHandle, path: PathBuf) -> Answer<()> {
    let prefs = q.lock().unwrap().prefs.clone();
    let backup = Backup {
        prefs,
        desktop: desktop::desktop_settings(app, None).ok(),
    };
    fs::write(path, serde_json::to_vec_pretty(&backup).map_err(err)?).map_err(err)
}
#[tauri::command]
fn import_settings(q: State<Shared>, app: tauri::AppHandle, path: PathBuf) -> Answer<()> {
    let Backup { mut prefs, desktop } =
        serde_json::from_slice(&fs::read(path).map_err(err)?).map_err(err)?;
    prefs.shutdown = false;
    let mut s = q.lock().unwrap();
    s.validate_prefs(&prefs)?;
    let previous = s.prefs.clone();
    s.change(|s| {
        s.prefs = prefs;
        s.http_ready = None;
        Ok(())
    })?;
    if let Some(settings) = desktop
        && let Err(e) = desktop::desktop_settings(app, Some(settings))
    {
        s.change(|s| {
            s.prefs = previous;
            Ok(())
        })?;
        return Err(e);
    }
    Ok(())
}
#[tauri::command]
fn reorder(q: State<Shared>, ids: Vec<u64>) -> Answer<()> {
    q.lock().unwrap().change(|s| s.reorder(&ids))
}
#[tauri::command]
fn remove_downloads(q: State<Shared>, ids: HashSet<u64>, files: HashSet<u64>) -> Answer<()> {
    q.lock().unwrap().remove_many(ids, files)
}
#[tauri::command]
fn control(q: State<Shared>, ids: Vec<u64>, op: String) -> Answer<()> {
    let mut s = q.lock().unwrap();
    if op == "open" {
        let j = s
            .jobs
            .iter()
            .find(|j| ids.contains(&j.id) && j.status == "done")
            .ok_or("Missing")?;
        return desktop::open_download(&j.dir.join(&j.name));
    }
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
        job.validate_queue(&s.prefs)?;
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
            j.refresh_pending = j.total != 0 || j.bytes != 0;
        }
        if j.mode != "http" && !job.headers.is_empty() {
            return Err("Custom headers: HTTP only".into());
        }
        j.private_headers = !job.headers.is_empty();
        j.queue = job.queue;
        j.priority = job.priority;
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
fn configure(q: State<Shared>, dir: PathBuf, parallel: usize, prefs: Preferences) -> Answer<()> {
    if !dir.is_absolute() || parallel > 128 {
        return Err("Invalid settings".into());
    }
    q.lock().unwrap().change(|s| {
        s.validate_prefs(&prefs)?;
        if s.prefs.global_limit != prefs.global_limit {
            s.http_ready = None;
        }
        s.dir = dir;
        s.prefs = prefs;
        s.parallel = if parallel == 0 { usize::MAX } else { parallel };
        Ok(())
    })
}
#[tauri::command]
fn cancel_shutdown(q: State<Shared>) {
    let mut s = q.lock().unwrap();
    s.shutdown_at = 0;
    s.prefs.shutdown = false;
}
fn main() {
    if native::run_host() {
        return;
    }
    let minimized = std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == desktop::START_MINIMIZED);
    let background = minimized || std::env::args_os().any(|a| a == "--capture");
    let mut context = tauri::generate_context!();
    if background {
        context.config_mut().app.windows[0].visible = false;
    }
    tauri::Builder::default()
        .setup(move |app| {
            let root = data_root()?;
            remote::portable_config(&root);
            fs::create_dir_all(&root)?;
            let lock = fs::File::options()
                .create(true)
                .write(true)
                .truncate(false)
                .open(root.join("queue.lock"))?;
            if lock.try_lock().is_err() {
                if background {
                    std::process::exit(0);
                }
                rfd::MessageDialog::new()
                    .set_title("S Download Manager")
                    .set_description("S Download Manager is already running.")
                    .show();
                std::process::exit(0)
            }
            app.manage(lock);
            app.add_capability(r#"{
                "identifier":"queue-events",
                "windows":["main"],
                "permissions":["core:event:allow-listen","core:event:allow-unlisten"]
            }"#)?;
            credentials::init(root.join("credentials.bin"));
            let s = Queue::load(root.join("queue.json"), app.path().download_dir()?)
                .map_err(std::io::Error::other)?;
            let q = Arc::new(Mutex::new(s));
            app.manage(q.clone());
            ytdlp::QUEUE.get_or_init(|| q.clone());
            credentials::restore(&q);
            organize::init(&q);
            desktop::setup(app)?;
            clipboard::watch(root.clone(), q.clone());
            native::auto_register(&root);
            native::watch(app.handle().clone(), root, q.clone());
            schedule(q, app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            toast::toast_info,
            toast::toast_action,
            aria::torrent_files,
            aria::torrent_select,
            snapshot,
            events::snapshot_since,
            add_checked,
            export_list,
            import_list,
            export_settings,
            import_settings,
            migrate_rules,
            cancel_shutdown,
            reorder,
            desktop::desktop_settings,
            credentials::site_logins,
            post::set_checksum,
            native::native_bridge,
            ytdlp::probe_video,
            ytdlp::install_ytdlp,
            ytdlp::install_ffmpeg,
            ytdlp::tool_status,
            ytdlp::cancel_tool,
            native::capture_info,
            native::probe,
            add,
            control,
            remove_downloads,
            edit,
            credentials::edit_headers,
            organize::configure_desktop,
            tools::pick,
            tools::open_extension,
            tools::tool,
            server::server,
            server::share_qr,
            remote::remote_action,
            remote::create_remote,
            cli::startup
        ])
        .build(context)
        .expect("S Download Manager")
        .run(|app, event| {
            // Closing the last capture popup must not quit the app while the main window lives on
            // hidden in the tray. Closing the main window itself, or tray Quit, still exits.
            if let tauri::RunEvent::ExitRequested { code: None, api, .. } = event
                && app.get_webview_window("main").is_some()
            {
                api.prevent_exit();
            }
        });
}

#[cfg(test)]
mod tests;
