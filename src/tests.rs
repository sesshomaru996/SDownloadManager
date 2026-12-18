use super::*;
use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
};
fn setup() -> Shared {
    let dir = std::env::temp_dir().join(format!("fluxdown-test-{}", getrandom::u64().unwrap()));
    fs::create_dir(&dir).unwrap();
    Arc::new(Mutex::new(
        Queue::load(dir.join("state.json"), dir).unwrap(),
    ))
}
fn enqueue(q: &Shared, source: String) -> Job {
    let mut s = q.lock().unwrap();
    s.change(|s| {
        s.add(Job {
            source,
            dir: s.dir.clone(),
            ..Default::default()
        })
    })
    .unwrap();
    s.jobs[0].status = "running".into();
    s.jobs[0].clone()
}
#[test]
fn range_and_safety() {
    let q = setup();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/test.bin", listener.local_addr().unwrap());
    let worker = thread::spawn(move || {
        for (i,res) in ["200 OK\r\nContent-Length: 6\r\nETag: \"rev\"\r\n\r\nabc","206 Partial Content\r\nContent-Length: 3\r\nContent-Range: bytes 3-5/6\r\nETag: \"rev\"\r\n\r\ndef"].iter().enumerate(){
 let(mut conn,_)=listener.accept().unwrap();let mut line=String::new();
 while !line.contains("\r\n\r\n"){let mut buf=[0;4096];let n=conn.read(&mut buf).unwrap();assert!(n>0);line.push_str(&String::from_utf8_lossy(&buf[..n]))}
 if i==1{assert!(line.to_lowercase().contains("range: bytes=3-"));assert!(line.to_lowercase().contains("if-range: \"rev\""))}
 write!(conn,"HTTP/1.1 {res}").unwrap();
 }
    });
    let job = enqueue(&q, url.clone());
    assert!(transfer::run(&q, &job).is_err());
    assert!(!job.dir.join("test.bin").exists());
    let retry = q.lock().unwrap().jobs[0].clone();
    transfer::run(&q, &retry).unwrap();
    worker.join().unwrap();
    assert_eq!(fs::read(job.dir.join("test.bin")).unwrap(), b"abcdef");
    assert!(transfer::run(&q, &job).is_err());
    let other = enqueue(&q, url);
    assert_eq!(other.name, "test (1).bin");
    let s = q.lock().unwrap();
    let restored = Queue::load(s.path.clone(), job.dir.clone()).unwrap();
    assert!(restored.jobs.iter().all(|j| j.status == "paused"));
    fs::remove_dir_all(job.dir).unwrap()
}
#[test]
fn batch_rollback_and_secret() {
    let q = setup();
    let mut s = q.lock().unwrap();
    let dir = s.dir.clone();
    let job = Job {
        source: "https://example.org/data".into(),
        dir: dir.clone(),
        headers: "Cookie: private".into(),
        ..Default::default()
    };
    assert!(
        s.change(|s| {
            s.add(job.clone())?;
            s.add(Job::default())
        })
        .is_err()
    );
    assert!(s.jobs.is_empty());
    s.change(|s| s.add(job)).unwrap();
    let saved = fs::read_to_string(&s.path).unwrap();
    assert!(!saved.contains("Cookie: private"));
    assert!(!saved.contains("\"headers\":"));
    let mut restored = Queue::load(s.path.clone(), dir.clone()).unwrap();
    assert!(restored.action(1, "resume").is_err());
    fs::remove_dir_all(dir).unwrap()
}
#[test]
#[ignore = "Needs FFmpeg on PATH"]
fn local_hls() {
    let q = setup();
    let dir = q.lock().unwrap().dir.clone();
    let status = transfer::command("ffmpeg")
        .current_dir(&dir)
        .args([
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=duration=2:size=128x96",
            "-c:v",
            "libx264",
            "-f",
            "hls",
            "sample.m3u8",
        ])
        .status()
        .unwrap();
    assert!(status.success());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/sample.m3u8", listener.local_addr().unwrap());
    let job = enqueue(&q, url);
    let root = dir.clone();
    thread::spawn(move || {
        for stream in listener.incoming().take(2) {
            let mut conn = stream.unwrap();
            let mut buf = [0; 4096];
            let n = conn.read(&mut buf).unwrap();
            let path = if String::from_utf8_lossy(&buf[..n]).starts_with("GET /sample.m3u8 ") {
                "sample.m3u8"
            } else {
                "sample0.ts"
            };
            let bytes = fs::read(root.join(path)).unwrap();
            write!(
                conn,
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                bytes.len()
            )
            .unwrap();
            conn.write_all(&bytes).unwrap();
        }
    });
    transfer::run(&q, &job).unwrap();
    let file = dir.join(job.name);
    assert!(fs::metadata(&file).unwrap().len() > 1024);
    assert!(
        transfer::command("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(file)
            .args(["-f", "null", "-"])
            .status()
            .unwrap()
            .success()
    );
    fs::remove_dir_all(dir).unwrap()
}
#[test]
#[ignore = "Needs aria2c on PATH"]
fn multi_http() {
    let q = setup();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let source = format!("http://{}/tiny.bin", listener.local_addr().unwrap());
    thread::spawn(move || {
        let (mut conn, _) = listener.accept().unwrap();
        let mut buf = [0; 4096];
        conn.read_exact(&mut buf[..3]).unwrap();
        let _ = conn.read(&mut buf);
        write!(
            conn,
            "HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nabcdef"
        )
        .unwrap();
    });
    let mut job = enqueue(&q, source);
    job.mode = "multi".into();
    transfer::run(&q, &job).unwrap();
    assert_eq!(fs::read(job.dir.join("tiny.bin")).unwrap(), b"abcdef");
    fs::remove_dir_all(job.dir).unwrap()
}
#[test]
fn protocol_import() {
    let q = setup();
    let j=enqueue(&q,"fileu:0eyJ1cmkiOiJodHRwczovL2dpdGh1Yi5jb20vZmlsZWN4eC9GaWxlQ2VudGlwZWRlL3Jhdy9tYWluL3JlbGVhc2UvY2hyb21lLmNyeCJ9".into());
    assert_eq!(j.name, "chrome.crx");
    assert_eq!(j.mode, "http");
    fs::remove_dir_all(j.dir).unwrap()
}
