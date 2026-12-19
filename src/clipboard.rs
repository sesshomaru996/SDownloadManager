use crate::queue::Shared;
use std::{
    collections::HashMap,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use std::ffi::c_void;
#[link(name = "user32")]
unsafe extern "system" {
    fn GetClipboardSequenceNumber() -> u32;
    fn GetClipboardOwner() -> *mut c_void;
    fn OpenClipboard(owner: *mut c_void) -> i32;
    fn GetClipboardData(format: u32) -> *mut c_void;
    fn CloseClipboard() -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalSize(handle: *mut c_void) -> usize;
    fn GlobalLock(handle: *mut c_void) -> *mut c_void;
    fn GlobalUnlock(handle: *mut c_void) -> i32;
}

const TYPES: &str = "zip rar 7z tar gz bz2 xz iso img exe msi msix apk dmg deb rpm mp4 mkv webm avi mov wmv flv m4v mp3 flac wav aac m4a ogg opus pdf epub torrent";

fn urls(text: &str, types: &str) -> Vec<String> {
    let types = if types.trim().is_empty() {
        TYPES
    } else {
        types
    };
    let pattern = regex::Regex::new(r#"(?i)(?:https?://|magnet:\?)[^\s<>"']+"#).unwrap();
    pattern
        .find_iter(text)
        .filter_map(|m| {
            let mut u =
                url::Url::parse(m.as_str().trim_end_matches(['.', ',', ';', ')', ']'])).ok()?;
            if u.as_str().len() > 4096 {
                return None;
            }
            if u.scheme() == "magnet" {
                if !u.query_pairs().any(|(k, v)| k == "xt" && !v.is_empty()) {
                    return None;
                }
            } else {
                if u.host().is_none() || !u.username().is_empty() || u.password().is_some() {
                    return None;
                }
                let name = u.path().rsplit('/').next()?.to_ascii_lowercase();
                if !types.split([',', ';', ' ', '\n', '\t']).any(|ext| {
                    !ext.is_empty()
                        && name.ends_with(&format!(
                            ".{}",
                            ext.trim_start_matches('.').to_ascii_lowercase()
                        ))
                }) {
                    return None;
                }
            }
            u.set_fragment(None);
            Some(u.into())
        })
        .take(32)
        .collect()
}

fn read() -> Option<String> {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(GetClipboardOwner(), &mut pid);
        let mut foreground = 0;
        GetWindowThreadProcessId(GetForegroundWindow(), &mut foreground);
        // WebView2 can own copied text on behalf of a focused desktop window.
        if foreground == std::process::id() {
            return None;
        }
        if pid == std::process::id() || OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let handle = GetClipboardData(13); // CF_UNICODETEXT
        let size = if handle.is_null() {
            0
        } else {
            GlobalSize(handle) / 2
        };
        let result = if size > 0 && size <= 1_048_576 {
            let ptr = GlobalLock(handle).cast::<u16>();
            if ptr.is_null() {
                None
            } else {
                let words = std::slice::from_raw_parts(ptr, size);
                let text = words
                    .iter()
                    .position(|&c| c == 0)
                    .map(|n| String::from_utf16_lossy(&words[..n]));
                GlobalUnlock(handle);
                text
            }
        } else {
            None
        };
        CloseClipboard();
        result
    }
}

fn capture(root: &std::path::Path, q: &Shared, url: &str) -> crate::queue::Answer<()> {
    if !url.starts_with("magnet:") {
        return crate::native::enqueue(root, url);
    }
    // The Chrome inbox only accepts HTTP(S).
    let auto = q.lock().unwrap().prefs.capture_auto_start;
    if !auto
        && !crate::desktop::is_silent()
        && rfd::MessageDialog::new()
            .set_title("Thêm Magnet? / Add magnet?")
            .set_description(url)
            .set_buttons(rfd::MessageButtons::YesNo)
            .show()
            != rfd::MessageDialogResult::Yes
    {
        return Ok(());
    }
    let mut s = q.lock().unwrap();
    let job = crate::queue::Job {
        source: url.into(),
        dir: s.dir.clone(),
        mode: "torrent".into(),
        ..Default::default()
    };
    s.add_batch(vec![job]).map(|_| ())
}

pub fn watch(root: PathBuf, q: Shared) {
    thread::spawn(move || {
        let mut last = unsafe { GetClipboardSequenceNumber() };
        let mut seen = HashMap::new();
        loop {
            thread::sleep(Duration::from_millis(700));
            let seq = unsafe { GetClipboardSequenceNumber() };
            if last == seq {
                continue;
            }
            last = seq;
            let types = {
                let s = q.lock().unwrap();
                if !s.prefs.clipboard_watch {
                    continue;
                }
                s.prefs.capture_types.clone()
            };
            if let Some(text) = read() {
                seen.retain(|_, time: &mut Instant| time.elapsed() < Duration::from_secs(30));
                for url in urls(&text, &types) {
                    if !seen.contains_key(&url) && capture(&root, &q, &url).is_ok() {
                        seen.insert(url, Instant::now());
                    }
                }
            }
        }
    });
}

#[test]
fn filter() {
    let prefs = crate::queue::Preferences::default();
    assert!(
        !prefs.clipboard_watch
            && !prefs.silent
            && prefs.notify_errors
            && !prefs.auto_extract
            && !prefs.extract_delete
    );
    let s =
        "(https://x/a.ZIP?q=1#fragment) http://x/a.tar.gz https://x/b.html magnet:?xt=urn:btih:abc";
    assert_eq!(
        urls(s, ".tar.gz"),
        ["http://x/a.tar.gz", "magnet:?xt=urn:btih:abc"]
    );
    assert_eq!(urls(s, "").len(), 3);
    assert!(urls("http://user:pass@x/a.zip http://x/?v=.zip", "").is_empty());
}
