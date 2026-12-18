use crate::queue::Job;
use std::path::Path;

pub fn classify(j: &mut Job, base: &Path) {
    if j.dir != base
        || matches!(
            j.mode.as_str(),
            "remote" | "upload" | "torrent" | "metadata"
        )
    {
        return;
    }
    let Some((_, suffix)) = j.name.rsplit_once('.') else {
        return;
    };
    let folder = match suffix.to_ascii_lowercase().as_str() {
        "mp4" | "m4v" | "mkv" | "webm" | "avi" | "ts" | "mov" | "wmv" | "flv" => "Video",
        "mp3" | "ogg" | "wav" | "flac" | "m4a" | "aac" | "opus" | "wma" => "Music",
        "zip" | "rar" | "7z" | "tar" | "gz" | "xz" | "bz2" | "iso" => "Archives",
        "txt" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "pdf" | "csv" | "epub" => {
            "Documents"
        }
        "jpg" | "jpeg" | "png" | "webp" | "gif" | "svg" | "avif" => "Images",
        _ => return,
    };
    j.dir.push(folder);
    if j.category.is_empty() {
        j.category = folder.into();
    }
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
