use crate::queue::{Answer, Shared, err};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    cell::OnceCell,
    fs, io,
    path::Path,
    sync::{Mutex, OnceLock},
};
use tauri::{AppHandle, Manager, WindowEvent};
use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder,
    menu::{ContextMenu, Menu, MenuItem},
};
use windows_sys::{
    Win32::UI::Shell::{
        NIF_GUID, NIF_INFO, NIIF_INFO, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
    },
    core::GUID,
};
use winreg::{
    RegKey,
    enums::{HKEY_CURRENT_USER, KEY_SET_VALUE},
};

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    startup: bool,
    startup_minimized: bool,
    minimize: bool,
    close: bool,
    notify: bool,
    english: bool,
}

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "FluxDown"; // Keep existing startup registrations.
pub const START_MINIMIZED: &str = "--start-minimized";
static APP: OnceLock<AppHandle> = OnceLock::new();
// tray-icon owns thread-affine Windows handles. Keep it on the event loop.
thread_local! {
    static TRAY: OnceCell<(TrayIcon, Menu, MenuItem, MenuItem, MenuItem, u128)> = const { OnceCell::new() };
}

fn startup_command(exe: &Path, minimized: bool) -> String {
    let mut command = format!("\"{}\"", exe.display());
    if minimized {
        command.push(' ');
        command.push_str(START_MINIMIZED);
    }
    command
}

fn startup_entry() -> io::Result<Option<String>> {
    match RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN)
        .and_then(|k| k.get_value(NAME))
    {
        Ok(value) => Ok(Some(value)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn change_startup(command: Option<&str>) -> io::Result<()> {
    let key = RegKey::predef(HKEY_CURRENT_USER);
    if let Some(command) = command {
        if command.encode_utf16().count() > 260 {
            return Err(io::Error::other(
                "Windows startup command exceeds 260 characters",
            ));
        }
        key.create_subkey(RUN)?.0.set_value(NAME, &command)
    } else {
        key.open_subkey_with_flags(RUN, KEY_SET_VALUE)?
            .delete_value(NAME)
    }
}

fn labels(en: bool) -> (&'static str, &'static str) {
    if en {
        ("Open S Download Manager", "Quit S Download Manager")
    } else {
        ("Mở S Download Manager", "Thoát S Download Manager")
    }
}

#[tauri::command]
pub fn desktop_settings(app: AppHandle, settings: Option<Settings>) -> Answer<Settings> {
    let state = app.state::<Mutex<Settings>>();
    let mut current = state.lock().map_err(err)?;
    let exe = std::env::current_exe().map_err(err)?;
    let normal = startup_command(&exe, false);
    let minimized = startup_command(&exe, true);
    let entry = startup_entry().map_err(err)?;
    current.startup_minimized = entry.as_deref() == Some(minimized.as_str());
    current.startup = current.startup_minimized || entry.as_deref() == Some(normal.as_str());
    let Some(mut next) = settings else {
        return Ok(*current);
    };
    if next.startup && !current.startup && entry.is_some() {
        return Err(
            "Another S Download Manager executable is registered for Windows startup".into(),
        );
    }
    let path = crate::queue::data_root()
        .map_err(err)?
        .join("desktop.json");
    let tmp = path.with_extension("tmp");
    next.startup_minimized &= next.startup;
    let command = next.startup.then_some(if next.startup_minimized {
        minimized.as_str()
    } else {
        normal.as_str()
    });
    let update_startup = (current.startup || next.startup) && command != entry.as_deref();
    fs::write(&tmp, serde_json::to_vec(&next).map_err(err)?).map_err(err)?;
    if update_startup {
        change_startup(command).map_err(err)?;
    }
    if let Err(e) = fs::rename(tmp, path) {
        if update_startup {
            change_startup(entry.as_deref()).map_err(err)?;
        }
        return Err(err(e));
    }
    *current = next;
    drop(current);
    app.run_on_main_thread(move || {
        TRAY.with(|tray| {
            if let Some((_, _, open, quit, silent, _)) = tray.get() {
                let (a, b) = labels(next.english);
                open.set_text(a);
                quit.set_text(b);
                silent.set_text(silent_label(next.english));
            }
        })
    })
    .map_err(err)?;
    Ok(next)
}

fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn silent_label(english: bool) -> &'static str {
    if english {
        "Toggle silent mode"
    } else {
        "Bật/tắt yên lặng"
    }
}

pub fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let path = crate::queue::data_root()?.join("desktop.json");
    let settings: Settings = fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    app.manage(Mutex::new(settings));
    let (a, b) = labels(settings.english);
    let open = MenuItem::with_id("tray-open", a, true, None);
    let quit = MenuItem::with_id("tray-quit", b, true, None);
    let silent = MenuItem::with_id("tray-silent", silent_label(settings.english), true, None);
    let image = app
        .default_window_icon()
        .ok_or_else(|| io::Error::other("Missing S Download Manager icon"))?;
    let icon = Icon::from_rgba(image.rgba().to_vec(), image.width(), image.height())?;
    // Windows binds a tray GUID to the unsigned executable path. Portable builds can move.
    let hash = Sha256::digest(std::env::current_exe()?.as_os_str().as_encoded_bytes());
    let guid = u128::from_be_bytes(hash[..16].try_into().unwrap());
    let tray = TrayIconBuilder::new()
        .with_guid(guid)
        .with_tooltip("S Download Manager")
        .with_icon(icon)
        .build()?;
    let menu = Menu::with_items(&[&open, &silent, &quit])?;
    unsafe {
        if windows_sys::Win32::UI::Shell::SetWindowSubclass(
            tray.window_handle(),
            Some(tray_callback),
            1,
            0,
        ) == 0
        {
            return Err(io::Error::last_os_error().into());
        }
    }
    TRAY.with(|slot| {
        slot.get_or_init(|| (tray, menu, open, quit, silent, guid));
    });
    let _ = APP.set(app.handle().clone());
    app.on_menu_event(|app, event| match event.id().as_ref() {
        "tray-open" => show(app),
        "tray-silent" => {
            let q = app.state::<Shared>();
            let mut s = q.lock().unwrap();
            if let Err(e) = s.change(|s| {
                s.prefs.silent = !s.prefs.silent;
                Ok(())
            }) {
                s.warning = e
            }
        }
        "tray-quit" => app.exit(0),
        _ => (),
    });
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| io::Error::other("Missing main window"))?;
    let main = window.clone();
    window.on_window_event(move |event| {
        let settings = *main.state::<Mutex<Settings>>().lock().unwrap();
        match event {
            WindowEvent::CloseRequested { api, .. } if settings.close => {
                if main.hide().is_ok() {
                    api.prevent_close();
                }
            }
            WindowEvent::Resized(_)
                if settings.minimize && main.is_minimized().unwrap_or(false) =>
            {
                let _ = main.hide();
            }
            _ => (),
        }
    });
    Ok(())
}

fn wide<const N: usize>(text: &str) -> [u16; N] {
    let mut buf = [0; N];
    let mut used = 0;
    for ch in text.chars() {
        if used + ch.len_utf16() >= N {
            break;
        }
        used += ch.encode_utf16(&mut buf[used..]).len();
    }
    buf
}

pub fn show_countdown() {
    if let Some(app) = APP.get() {
        show(app)
    }
}

pub fn shutdown() -> Answer<()> {
    use std::os::windows::process::CommandExt;
    let system = std::env::var_os("SystemRoot").ok_or("Missing SystemRoot")?;
    let status = std::process::Command::new(Path::new(&system).join(r"System32\shutdown.exe"))
        .creation_flags(0x08000000)
        .args(["/s", "/t", "0"])
        .status()
        .map_err(err)?;
    if !status.success() {
        return Err(format!("Shutdown: {status}"));
    }
    Ok(())
}

pub fn open_download(path: &Path) -> Answer<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    if !path.is_file() || path.is_symlink() {
        return Err("Not a regular file".into());
    }
    // Preserve Windows security prompts even for an explicitly allowed extension.
    let mut zone = path.as_os_str().to_owned();
    zone.push(":Zone.Identifier");
    fs::write(zone, b"[ZoneTransfer]\r\nZoneId=3\r\n").map_err(err)?;
    let file: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let code = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            std::ptr::null(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        )
    } as isize;
    if code <= 32 {
        return Err(format!("Open file: {code}"));
    }
    Ok(())
}

static TARGET: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);

fn fullscreen() -> bool {
    use windows_sys::Win32::UI::Shell::*;
    let mut state = 0;
    unsafe {
        SHQueryUserNotificationState(&mut state) >= 0
            && matches!(
                state,
                QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE
            )
    }
}
pub fn is_silent() -> bool {
    fullscreen()
        || APP
            .get()
            .is_some_and(|app| app.state::<Shared>().lock().unwrap().prefs.silent)
}

unsafe extern "system" fn tray_callback(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    w: usize,
    l: isize,
    _: usize,
    _: usize,
) -> isize {
    use windows_sys::Win32::UI::{Shell::*, WindowsAndMessaging::*};
    // tray-icon 0.27 sends shell callbacks to WM_USER_TRAYICON (6002). Handle them here: it drops
    // clicks while the icon sits in the closed overflow flyout, which breaks Seelen UI.
    if msg == 6002 {
        match l as u32 & 0xffff {
            WM_LBUTTONUP => {
                if let Some(app) = APP.get() {
                    show(app);
                }
            }
            WM_RBUTTONUP => TRAY.with(|slot| {
                if let Some((_, menu, ..)) = slot.get() {
                    unsafe { menu.show_context_menu_for_hwnd(hwnd as isize, None) };
                }
            }),
            NIN_BALLOONUSERCLICK => {
                if let Some(path) = TARGET.lock().unwrap().take() {
                    let _ = std::process::Command::new(r"C:\Windows\explorer.exe")
                        .arg("/select,")
                        .arg(path)
                        .spawn();
                }
            }
            _ => (),
        }
        return 0;
    }
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}

pub fn popup(id: u64) {
    if let Some(app) = APP.get() && !is_silent() {
        crate::toast::enqueue(app, id);
    }
}

pub fn completed(name: &str) {
    let Some(app) = APP.get() else { return };
    let path = app
        .state::<Shared>()
        .lock()
        .unwrap()
        .jobs
        .iter()
        .filter(|j| j.status == "done" && j.name == name)
        .max_by_key(|j| j.finished_at)
        .map(|j| j.dir.join(name));
    balloon(name, false, path)
}
pub fn failed(name: &str) {
    let english = APP
        .get()
        .is_some_and(|app| app.state::<Mutex<Settings>>().lock().unwrap().english);
    notify(
        &format!(
            "{}: {name}",
            if english {
                "Download failed"
            } else {
                "Tải thất bại"
            }
        ),
        true,
    )
}

pub fn notify(name: &str, capture: bool) {
    balloon(name, capture, None)
}
fn balloon(name: &str, capture: bool, path: Option<std::path::PathBuf>) {
    let Some(app) = APP.get() else { return };
    let settings = *app.state::<Mutex<Settings>>().lock().unwrap();
    if !capture && !settings.notify {
        return;
    }
    let body = wide(name);
    let _ = app.run_on_main_thread(move || {
        if is_silent() {
            return;
        }
        TRAY.with(|slot| {
            if let Some((tray, _, _, _, _, guid)) = slot.get() {
                let info = NOTIFYICONDATAW {
                    cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: tray.window_handle(),
                    guidItem: GUID::from_u128(*guid),
                    uFlags: NIF_GUID | NIF_INFO,
                    dwInfoFlags: NIIF_INFO,
                    szInfoTitle: wide(if capture {
                        "S Download Manager"
                    } else if settings.english {
                        "S Download Manager · Transfer complete"
                    } else {
                        "S Download Manager · Đã hoàn tất"
                    }),
                    szInfo: body,
                    ..Default::default()
                };
                // The tray and null-terminated message buffers outlive this synchronous call.
                unsafe {
                    if Shell_NotifyIconW(NIM_MODIFY, &info) != 0 {
                        *TARGET.lock().unwrap() = path;
                    }
                }
            }
        })
    });
}

#[test]
fn desktop_defaults_and_windows_strings() {
    let settings: Settings = serde_json::from_str(r#"{"startup":true}"#).unwrap();
    assert!(settings.startup);
    assert!(
        !settings.startup_minimized && !settings.close && !settings.minimize && !settings.notify
    );
    let exe = Path::new(r"C:\Portable App\fluxdown.exe");
    assert_eq!(
        startup_command(exe, false),
        r#""C:\Portable App\fluxdown.exe""#
    );
    assert_eq!(
        startup_command(exe, true),
        r#""C:\Portable App\fluxdown.exe" --start-minimized"#
    );
    assert_eq!(wide::<4>("ab😀"), [97, 98, 0, 0]);
    assert_eq!(wide::<4>("abcde"), [97, 98, 99, 0]);
}
