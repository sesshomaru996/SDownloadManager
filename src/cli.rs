use crate::queue::{Answer, Job};
#[tauri::command]
pub fn startup() -> Answer<Option<(Job, String)>> {
    Ok(parse(std::env::args().skip(1))?.map(|mut j| {
        let headers = std::mem::take(&mut j.headers);
        (j, headers)
    }))
}
fn parse(mut args: impl Iterator<Item = String>) -> Answer<Option<Job>> {
    let mut job = Job::default();
    let mut urls = vec![];
    let mut headers = vec![];
    while let Some(arg) = args.next() {
        let mut next = || args.next().ok_or_else(|| format!("Missing value: {arg}"));
        match arg.as_str() {
            "--capture" | crate::desktop::START_MINIMIZED => continue,
            "curl" | "wget" | "aria2c" | "aria2" | "axel" | "-L" | "--location" | "-c"
            | "--continue" => continue,
            "-o" | "-O" | "--output" | "--out" | "--output-document" => job.name = next()?,
            "-d" | "--dir" | "-P" | "--directory-prefix" => job.dir = next()?.into(),
            "-H" | "--header" => headers.push(next()?),
            "-A" | "--user-agent" => headers.push(format!("User-Agent: {}", next()?)),
            "-e" | "--referer" => headers.push(format!("Referer: {}", next()?)),
            "-x" | "--proxy" | "--all-proxy" => job.proxy = next()?,
            "--url" => urls.push(next()?),
            _ if arg.starts_with('-') => return Err(format!("Unsupported: {arg}")),
            _ => urls.push(arg),
        }
    }
    if urls.is_empty() {
        return Ok(None);
    }
    job.source = urls.join("\n");
    job.headers = headers.join("\n");
    Ok(Some(job))
}
#[test]
fn cli_import() {
    assert!(
        parse([crate::desktop::START_MINIMIZED.to_owned()].into_iter())
            .unwrap()
            .is_none()
    );
    let job = parse(
        ["curl", "-o", "demo.zip", "https://example.org"]
            .into_iter()
            .map(String::from),
    )
    .unwrap()
    .unwrap();
    assert_eq!(job.name, "demo.zip");
    assert_eq!(job.source, "https://example.org")
}
