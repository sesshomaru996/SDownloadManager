use crate::{Answer, Shared, desktop, err};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{OnceLock, mpsc},
};
use tauri::{AppHandle, Manager, State, WebviewWindow, WebviewWindowBuilder, WindowEvent};

pub fn position(right: i32, bottom: i32, scale: f64, slot: usize) -> (f64, f64) {
    (
        right as f64 / scale - 372.,
        bottom as f64 / scale - 132. - slot as f64 * 128.,
    )
}

enum Event {
    Show(u64),
    Closed(usize),
}

pub fn enqueue(app: &AppHandle, id: u64) {
    static TX: OnceLock<mpsc::Sender<Event>> = OnceLock::new();
    let tx = TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        let sender = tx.clone();
        let app = app.clone();
        // Build WebView2 windows off the UI thread, serializing slot allocation.
        std::thread::spawn(move || {
            let mut waiting = VecDeque::new();
            let mut slots = [None; 4];
            for event in rx {
                match event {
                    Event::Show(id) => waiting.push_back(id),
                    Event::Closed(slot) => slots[slot] = None,
                }
                while let Some(slot) = slots.iter().position(Option::is_none) {
                    let Some(id) = waiting.pop_front() else { break };
                    if desktop::is_silent()
                        || slots.contains(&Some(id))
                        || info(&app.state::<Shared>(), id).is_err()
                    {
                        continue;
                    }
                    let Ok(Some(m)) = app.primary_monitor() else {
                        continue;
                    };
                    let area = m.work_area();
                    let (x, y) = position(
                        area.position.x + area.size.width as i32,
                        area.position.y + area.size.height as i32,
                        m.scale_factor(),
                        slot,
                    );
                    let url = tauri::WebviewUrl::App(format!("toast.html?id={id}").into());
                    match WebviewWindowBuilder::new(&app, format!("toast-{id}"), url)
                        .inner_size(360., 120.)
                        .position(x, y)
                        .resizable(false)
                        .decorations(false)
                        .shadow(false)
                        .always_on_top(true)
                        .skip_taskbar(true)
                        .focused(false)
                        .build()
                    {
                        Ok(window) => {
                            slots[slot] = Some(id);
                            let sender = sender.clone();
                            window.on_window_event(move |event| {
                                if matches!(event, WindowEvent::Destroyed) {
                                    let _ = sender.send(Event::Closed(slot));
                                }
                            });
                        }
                        Err(e) => app.state::<Shared>().lock().unwrap().warning = err(e),
                    }
                }
            }
        });
        tx
    });
    let _ = tx.send(Event::Show(id));
}

#[derive(serde::Serialize)]
pub struct Info {
    name: String,
    path: PathBuf,
    size: u64,
    kind: String,
    message: String,
}

fn info(q: &Shared, id: u64) -> Answer<Info> {
    let s = q.lock().unwrap();
    let j = s
        .jobs
        .iter()
        .find(|j| j.id == id && matches!(j.status.as_str(), "done" | "error"))
        .ok_or("Download no longer available")?;
    Ok(Info {
        name: j.name.clone(),
        path: j.dir.join(&j.name),
        size: j.total,
        kind: j.status.clone(),
        message: if j.status == "error" {
            j.message.chars().take(160).collect()
        } else {
            String::new()
        },
    })
}

#[tauri::command]
pub fn toast_info(q: State<Shared>, id: u64) -> Answer<Info> {
    info(&q, id)
}

pub fn allowed(kind: &str, action: &str) -> bool {
    matches!(
        (kind, action),
        (_, "close") | ("done", "open" | "folder") | ("error", "retry")
    )
}

#[tauri::command]
pub fn toast_action(
    window: WebviewWindow,
    q: State<Shared>,
    id: u64,
    action: String,
) -> Answer<()> {
    if window.label() != format!("toast-{id}") {
        return Err("Invalid toast".into());
    }
    if action != "close" {
        let item = info(&q, id)?;
        if !allowed(&item.kind, &action) {
            return Err("Invalid action".into());
        }
        match action.as_str() {
            "open" => desktop::open_download(&item.path)?,
            "folder" => {
                std::process::Command::new(r"C:\Windows\explorer.exe")
                    .arg("/select,")
                    .arg(item.path)
                    .spawn()
                    .map_err(err)?;
            }
            "retry" => crate::control(q, vec![id], "resume".into())?,
            _ => unreachable!(),
        }
    }
    window.destroy().map_err(err)
}
