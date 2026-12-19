use crate::queue::Job;
use std::path::Path;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Category {
    pub name: String,
    pub extensions: Vec<String>,
    pub dir: std::path::PathBuf,
}
pub fn defaults() -> Vec<Category> {
    [
        ("Video", "mp4 m4v mkv webm avi ts mov wmv flv"),
        ("Music", "mp3 ogg wav flac m4a aac opus wma"),
        ("Archives", "zip rar 7z tar gz xz bz2 iso"),
        ("Documents", "txt doc docx xls xlsx ppt pptx pdf csv epub"),
        ("Images", "jpg jpeg png webp gif svg avif"),
    ]
    .into_iter()
    .map(|(name, types)| Category {
        name: name.into(),
        dir: name.into(),
        extensions: types.split_whitespace().map(String::from).collect(),
    })
    .collect()
}
use crate::queue::{Answer, Preferences, Shared};
use std::sync::RwLock;
static CATEGORIES: RwLock<Option<Vec<Category>>> = RwLock::new(None);

pub fn init(q: &Shared) {
    let s = q.lock().unwrap();
    *CATEGORIES.write().unwrap() = Some(s.prefs.categories.clone());
}
#[tauri::command(rename = "configure")]
pub fn configure_desktop(
    q: tauri::State<Shared>,
    dir: std::path::PathBuf,
    parallel: usize,
    mut prefs: Preferences,
) -> Answer<()> {
    for c in &prefs.categories {
        if c.name.trim().is_empty()
            || c.dir.as_os_str().is_empty()
            || c.extensions.is_empty()
            || (!c.dir.is_absolute()
                && c.dir.components().any(|p| {
                    !matches!(
                        p,
                        std::path::Component::Normal(_) | std::path::Component::CurDir
                    )
                }))
        {
            return Err("Invalid category".into());
        }
    }
    {
        let s = q.lock().unwrap();
        prefs.checksums = s.prefs.checksums.clone();
        prefs
            .checksums
            .retain(|token, _| s.jobs.iter().any(|j| &j.token == token));
    }
    crate::configure(q.clone(), dir, parallel, prefs)?;
    init(q.inner());
    Ok(())
}
pub fn classify(j: &mut Job, base: &Path) {
    if let Some(groups) = CATEGORIES.read().unwrap().as_ref() {
        classify_with(j, base, groups)
    } else {
        classify_with(j, base, &defaults())
    }
}
fn classify_with(j: &mut Job, base: &Path, categories: &[Category]) {
    if j.dir != base
        || matches!(
            j.mode.as_str(),
            "remote" | "upload" | "torrent" | "metadata"
        )
    {
        return;
    }

    let name = j.name.to_ascii_lowercase();
    for (i, _) in name.match_indices('.') {
        if let Some(c) = categories.iter().find(|c| {
            c.extensions.iter().any(|ext| {
                ext.trim_start_matches('.')
                    .eq_ignore_ascii_case(&name[i + 1..])
            })
        }) {
            j.dir.push(&c.dir);
            if j.category.is_empty() {
                j.category = c.name.clone();
            }
            break;
        }
    }
}
#[test]
fn custom() {
    let base = Path::new("Downloads");
    let mut j = Job {
        name: "a.TAR.GZ".into(),
        dir: base.into(),
        ..Default::default()
    };
    let mut groups = defaults();
    groups.push(Category {
        name: "Backup".into(),
        extensions: vec![".tar.gz".into()],
        dir: r"C:\backup".into(),
    });
    classify_with(&mut j, base, &groups);
    assert_eq!(j.dir, Path::new(r"C:\backup"));
    assert_eq!(j.category, "Backup");
}
#[test]
fn sorts_only_default_destinations() {
    let base = Path::new("Downloads");
    let mut j = Job {
        name: "data.TAR.GZ".into(),
        dir: base.into(),
        category: "Work".into(),
        ..Default::default()
    };
    classify(&mut j, base);
    assert_eq!(j.dir, base.join("Archives"));
    assert_eq!(j.category, "Work");
    j.name = "sample.mp4".into();
    classify(&mut j, base);
    assert_eq!(j.dir, base.join("Archives"));
}
