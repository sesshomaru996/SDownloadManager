use super::*;
use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
};
#[test]
fn toast_stack_and_actions() {
    assert_eq!(toast::position(1920, 1040, 1., 0), (1548., 908.));
    assert_eq!(toast::position(2880, 1560, 1.5, 3), (1548., 524.));
    for action in ["open", "folder", "close"] {
        assert!(toast::allowed("done", action));
    }
    assert!(toast::allowed("error", "retry"));
    assert!(!toast::allowed("error", "open"));
    assert!(!toast::allowed("done", "retry"));
    assert!(!toast::allowed("done", "delete"));
}

#[test]
fn toast_defaults_for_legacy_preferences() {
    assert!(Preferences::default().toast_popup);
    let old: Preferences = serde_json::from_str(r#"{"silent":true}"#).unwrap();
    assert!(old.toast_popup && old.silent);
    let off: Preferences = serde_json::from_str(r#"{"toast_popup":false}"#).unwrap();
    assert!(!off.toast_popup);
}

fn setup() -> Shared {
    let dir = std::env::temp_dir().join(format!("fluxdown-test-{}", getrandom::u64().unwrap()));
    fs::create_dir(&dir).unwrap();
    Arc::new(Mutex::new(
        Queue::load(dir.join("state.json"), dir).unwrap(),
    ))
}
fn enqueue(q: &Shared, source: String) -> Job {
    let mut s = q.lock().unwrap();
    let job = Job {
        source,
        dir: s.dir.clone(),
        ..Default::default()
    };
    s.add_batch(vec![job]).unwrap();
    s.jobs[0].status = "running".into();
    s.jobs[0].clone()
}
#[test]
fn torrent_selection_migrates_and_persists() {
    let q = setup();
    let mut s = q.lock().unwrap();
    s.jobs.push(Job {
        id: 1,
        mode: "torrent".into(),
        ..Default::default()
    });
    let mut legacy = serde_json::to_value(&*s).unwrap();
    legacy["jobs"][0]
        .as_object_mut()
        .unwrap()
        .remove("files_selected");
    fs::write(&s.path, serde_json::to_vec(&legacy).unwrap()).unwrap();
    let load = || Queue::load(s.path.clone(), s.dir.clone()).unwrap();
    let mut restored = load();
    assert!(restored.jobs[0].files_selected.is_empty());
    restored
        .change(|state| {
            state.jobs[0].files_selected = vec![1, 3];
            Ok(())
        })
        .unwrap();
    assert_eq!(load().jobs[0].files_selected, [1, 3]);
    fs::remove_dir_all(&s.dir).unwrap();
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
    assert_eq!((retry.received, retry.written, retry.bytes), (3, 3, 3));
    transfer::run(&q, &retry).unwrap();
    let finished = q.lock().unwrap().jobs[0].clone();
    assert_eq!(
        (
            finished.offset,
            finished.received,
            finished.written,
            finished.bytes
        ),
        (3, 3, 3, 6)
    );
    worker.join().unwrap();
    assert_eq!(fs::read(job.dir.join("test.bin")).unwrap(), b"abcdef");
    assert!(transfer::run(&q, &job).is_err());
    let other = enqueue(&q, url);
    assert_eq!(other.name, "test (1).bin");
    let s = q.lock().unwrap();
    let restored = Queue::load(s.path.clone(), job.dir.clone()).unwrap();
    assert_eq!(restored.traffic.values().map(|d| d.http).sum::<u64>(), 6);
    assert!(restored.jobs.iter().all(|j| j.status == "paused"));
    fs::remove_dir_all(job.dir).unwrap()
}
#[test]
fn aggregate_download_budget() {
    use std::time::{Duration, Instant};
    let q = setup();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        for _ in 0..2 {
            let (mut conn, _) = listener.accept().unwrap();
            let mut buf = [0; 4096];
            assert!(conn.read(&mut buf).unwrap() > 0);
            write!(
                conn,
                "HTTP/1.1 200 OK\r\nContent-Length: 8192\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
            conn.write_all(&[7; 8192]).unwrap();
        }
    });
    let a = enqueue(&q, format!("{url}/a"));
    let b = enqueue(&q, format!("{url}/b"));
    q.lock().unwrap().prefs.global_limit = 32;
    let start = Instant::now();
    thread::scope(|s| {
        s.spawn(|| transfer::run(&q, &a).unwrap());
        s.spawn(|| transfer::run(&q, &b).unwrap());
    });
    // 16 KiB shared at 32 KiB/s needs at least 500 ms, not 250 ms per task in parallel.
    assert!(start.elapsed() >= Duration::from_millis(490));
    server.join().unwrap();
    fs::remove_dir_all(a.dir).unwrap();
}
#[test]
fn batch_removal_keeps_active_jobs_and_unfinished_destinations() {
    let q = setup();
    let done = enqueue(&q, "https://example.org/done".into());
    let paused = enqueue(&q, "https://example.org/paused".into());
    let active = enqueue(&q, "https://example.org/active".into());
    let mut s = q.lock().unwrap();
    s.jobs[2].status = "done".into();
    s.jobs[1].status = "paused".into();
    let dir = s.dir.clone();
    fs::write(dir.join("paused"), "original").unwrap();
    let part = dir.join(format!(".fluxdown-{}-{}.part", paused.id, paused.token));
    fs::write(&part, "partial").unwrap();
    assert!(s
        .remove_many([done.id, active.id, paused.id].into(), [done.id, paused.id].into())
        .is_err());
    assert!(!part.exists());
    assert_eq!(fs::read_to_string(dir.join("paused")).unwrap(), "original");
    let saved = Queue::load(dir.join("state.json"), dir.clone()).unwrap();
    assert_eq!(saved.jobs.len(), 1);
    assert_eq!(saved.jobs[0].id, active.id);
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn priorities_queue_caps_reordering_and_organization() {
    let q = setup();
    let mut s = q.lock().unwrap();
    s.prefs.queues.push(Lane {
        stop_outside: false,
        name: "Work".into(),
        parallel: 1,
        days: 0,
        start: "00:00".into(),
        end: "00:00".into(),
    });
    s.prefs.dedupe = true;
    s.prefs.organize = true;
    s.prefs.global_limit = 300;
    let first = Job {
        source: "https://example.org/a.zip".into(),
        dir: s.dir.clone(),
        queue: "Work".into(),
        mode: "multi".into(),
        ..Default::default()
    };
    let second = Job {
        source: "https://example.org/b.zip".into(),
        ..first.clone()
    };
    let high = Job {
        source: "https://example.org/c.zip".into(),
        priority: 1,
        ..first.clone()
    };
    let other = Job {
        source: "https://example.org/d.zip".into(),
        queue: "".into(),
        ..first.clone()
    };
    assert_eq!(
        s.add_batch(vec![first.clone(), first, second, high, other])
            .unwrap(),
        1
    );
    assert_eq!(s.jobs[0].dir, s.dir.join("Archives"));
    assert_eq!(s.next, 5);
    // Plain HTTP now always uses the built-in engine; force the external-engine budget path.
    for job in &mut s.jobs {
        job.mode = "multi".into();
    }
    assert!(s.reorder(&[1, 1]).is_err());
    assert!(s.reorder(&[1, 3]).is_err());
    assert!(s.reorder(&[1, 4]).is_err());
    s.reorder(&[2, 1]).unwrap();
    let next = s.next_job().unwrap();
    assert_eq!(next.id, 3);
    assert_eq!(next.effective_limit, 0);
    next.status = "running".into();
    assert_eq!(s.engine_budget(true), 300);
    assert_eq!(s.http_budget(), 150);
    assert_eq!(s.next_job().unwrap().id, 4);
    let mut prefs = s.prefs.clone();
    prefs.global_limit = 400;
    s.validate_prefs(&prefs).unwrap();
    s.jobs.iter_mut().find(|j| j.id == 3).unwrap().status = "done".into();
    assert_eq!(s.next_job().unwrap().id, 2);
    prefs.queues.clear();
    assert!(s.validate_prefs(&prefs).is_err());
    fs::remove_dir_all(&s.dir).unwrap();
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
    assert!(s.add_batch(vec![job.clone(), Job::default()]).is_err());
    assert!(s.jobs.is_empty());
    s.prefs.resume = true;
    s.add_batch(vec![job]).unwrap();
    let saved = fs::read_to_string(&s.path).unwrap();
    assert!(!saved.contains("Cookie: private"));
    assert!(!saved.contains("\"headers\":"));
    let mut restored = Queue::load(s.path.clone(), dir.clone()).unwrap();
    assert_eq!(restored.jobs[0].status, "paused");
    assert!(restored.action(1, "resume").is_err());
    fs::remove_dir_all(dir).unwrap()
}
#[test]
fn preferences_migration_and_validation() {
    let q = setup();
    let s = q.lock().unwrap();
    let mut legacy = serde_json::to_value(&*s).unwrap();
    legacy.as_object_mut().unwrap().remove("prefs");
    fs::write(&s.path, legacy.to_string()).unwrap();
    let mut prefs = Queue::load(s.path.clone(), s.dir.clone()).unwrap().prefs;
    assert_eq!((prefs.connections, prefs.per_host, prefs.limit), (8, 0, 0));
    assert_eq!(prefs.mode, "auto");
    assert!(!prefs.resume && !prefs.paused && !prefs.dedupe);
    for n in [0, 17] {
        prefs.connections = n;
        assert!(prefs.validate().is_err());
    }
    prefs.connections = 16;
    prefs.per_host = 129;
    assert!(prefs.validate().is_err());
    prefs.per_host = 128;
    prefs.validate().unwrap();
    prefs.mode = "unknown".into();
    assert!(prefs.validate().is_err());
    fs::remove_dir_all(&s.dir).unwrap()
}
#[test]
fn preferences_queue_and_host_limits() {
    let q = setup();
    let mut s = q.lock().unwrap();
    s.prefs.resume = true;
    s.prefs.paused = true;
    s.prefs.dedupe = true;
    s.prefs.per_host = 1;
    let first = Job {
        source: "https://EXAMPLE.org/a".into(),
        dir: s.dir.clone(),
        ..Default::default()
    };
    assert_eq!(s.add_batch(vec![first.clone(), first.clone()]).unwrap(), 1);
    assert!(s.add_batch(vec![first.clone()]).is_err());
    assert_eq!(s.jobs.len(), 1);
    assert!(s.next_job().is_none());
    s.prefs.paused = false;
    s.action(1, "resume").unwrap();
    s.next_job().unwrap().status = "running".into();
    let second = Job {
        source: "http://example.org/b".into(),
        ..first.clone()
    };
    let third = Job {
        dir: first.dir.join("other"),
        ..first.clone()
    };
    let fourth = Job {
        source: "https://another.org/a".into(),
        ..first
    };
    assert_eq!(s.add_batch(vec![second, third, fourth]).unwrap(), 0);
    assert_eq!(s.next_job().unwrap().id, 4);
    s.parallel = 1;
    assert!(s.next_job().is_none());
    let mut restored = Queue::load(s.path.clone(), s.dir.clone()).unwrap();
    assert!(restored.jobs.iter().all(|j| j.status == "queued"));
    assert_eq!(restored.prefs.per_host, 1);
    assert_eq!(restored.next_job().unwrap().id, 1);
    fs::remove_dir_all(&s.dir).unwrap()
}
#[test]
fn stream_headers_mapping_and_time() {
    let mut job = Job {
        source: "https://example.test/media.mpd".into(),
        headers: "Cookie: sid=x\nReferer: https://page.test/\r\nUser-Agent: UA".into(),
        stream_video_id: Some(2),
        stream_audio_id: Some(0),
        ..Default::default()
    };
    let args = transfer::stream_args(&job).unwrap();
    for pair in [
        [
            "-headers",
            "Cookie: sid=x\r\nReferer: https://page.test/\r\n",
        ],
        ["-user_agent", "UA"],
        ["-referer", "https://page.test/"],
        ["-map", "0:v:2"],
        ["-map", "0:a:0"],
        ["-allowed_extensions", "ALL"],
        ["-protocol_whitelist", "file,http,https,tcp,tls,crypto"],
    ] {
        assert!(args.windows(2).any(|w| w == pair));
    }
    job.headers.push_str("\nHost: bad");
    assert!(transfer::stream_args(&job).is_err());
    let mut progress = transfer::StreamProgress::default();
    progress.duration = transfer::stream_duration("  Duration: 00:01:40.00, start: 0");
    progress.parse("out_time_ms=25000000");
    job.speed = 400;
    progress.parse("speed= 8.0x");
    progress.apply(&mut job, 5000);
    assert_eq!((job.bytes, job.total, job.speed), (5000, 20000, 400));
    assert_eq!((job.total - job.bytes) / job.speed, 37);
    assert_eq!(transfer::stream_duration("Duration: N/A"), None);
    assert!(transfer::check_duration(progress.duration, 95.).is_ok());
    assert!(transfer::check_duration(progress.duration, 105.1).is_err());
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
    q.lock()
        .unwrap()
        .add_batch(vec![Job {
            source: url,
            dir: dir.clone(),
            headers: "Cookie: sid=x\nReferer: https://page.test/\nUser-Agent: UA".into(),
            ..Default::default()
        }])
        .unwrap();
    let job = {
        let mut state = q.lock().unwrap();
        state.jobs[0].status = "running".into();
        state.jobs[0].clone()
    };
    let root = dir.clone();
    thread::spawn(move || {
        for stream in listener.incoming().take(2) {
            let mut conn = stream.unwrap();
            let mut buf = [0; 4096];
            let n = conn.read(&mut buf).unwrap();
            let request = String::from_utf8_lossy(&buf[..n]);
            assert!(
                request.contains("Cookie: sid=x")
                    && request.contains("Referer: https://page.test/")
            );
            assert!(request.contains("User-Agent: UA"));
            let path = if request.starts_with("GET /sample.m3u8 ") {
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
    q.lock().unwrap().jobs[0] = job.clone();
    transfer::run(&q, &job).unwrap();
    assert_eq!(fs::read(job.dir.join("tiny.bin")).unwrap(), b"abcdef");
    assert_eq!(
        q.lock()
            .unwrap()
            .traffic
            .values()
            .map(|d| d.external)
            .sum::<u64>(),
        6
    );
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

#[test]
fn adaptive_ranges_respect_server_limits() {
    const SIZE: usize = 8 * 1024 * 1024;
    for (cap, disconnect) in [(1, false), (2, false), (3, false), (2, true)] {
        let q = setup();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut job = enqueue(
            &q,
            format!("http://{}/blocks.bin", listener.local_addr().unwrap()),
        );
        job.headers = "Cookie: test=1".into();
        q.lock().unwrap().jobs[0].headers = job.headers.clone();
        let server = thread::spawn(move || {
            thread::scope(|scope| {
                for index in 0..=cap {
                    let (mut conn, _) = listener.accept().unwrap();
                    scope.spawn(move || {
                        let mut req=String::new();
                        while !req.contains("\r\n\r\n") {
                            let mut buf=[0;4096];
                            let n=conn.read(&mut buf).unwrap();
                            assert!(n>0);
                            req.push_str(&String::from_utf8_lossy(&buf[..n]));
                        }
                        assert!(req.to_lowercase().contains("cookie: test=1"));
                        if index==cap {
                            write!(conn,"HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\n\r\n").unwrap();
                            return
                        }
                        let (from,to)=if index==0 {
                            write!(conn,"HTTP/1.1 200 OK\r\n").unwrap();
                            (0,SIZE-1)
                        } else {
                            let req=req.to_lowercase();
                            assert!(req.contains("if-range: \"rev\""));
                            let range=req.lines().find_map(|line|line.strip_prefix("range: bytes=")).unwrap();
                            let (a,b)=range.split_once('-').unwrap();
                            write!(conn,"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {range}/{SIZE}\r\n").unwrap();
                            (a.parse().unwrap(),b.parse().unwrap())
                        };
                        write!(conn,"ETag: \"rev\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",to-from+1).unwrap();
                        thread::sleep(std::time::Duration::from_millis(700));
                        if disconnect && index==0 {return}
                        for pos in (from..=to).step_by(65536) {
                            if conn.write_all(&vec![(pos/65536) as u8;65536]).is_err(){break}
                        }
                    });
                }
            });
        });
        let result = transfer::run(&q, &job);
        server.join().unwrap();
        if disconnect {
            assert!(matches!(result, Err(transfer::Failure::Retry(_))));
            let interrupted = q.lock().unwrap().jobs[0].clone();
            assert_eq!(interrupted.bytes, SIZE as u64 / 2);
            assert_eq!(interrupted.validator, "\"rev\"");
            assert!(!job.dir.join("blocks.bin").exists());
            let part = job
                .dir
                .join(format!(".fluxdown-{}-{}.part", job.id, job.token));
            assert_eq!(part.metadata().unwrap().len(), SIZE as u64);
            let sidecar = part.with_extension("part.json");
            let map: serde_json::Value =
                serde_json::from_slice(&fs::read(&sidecar).unwrap()).unwrap();
            assert_eq!(map["blocks"][1]["written"], SIZE / 2);
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let mut restored = Queue::load(job.dir.join("state.json"), job.dir.clone()).unwrap();
            let retry = &mut restored.jobs[0];
            retry.source = format!("http://{}/blocks.bin", listener.local_addr().unwrap());
            retry.headers = job.headers.clone();
            retry.status = "running".into();
            let retry = retry.clone();
            let state = Arc::new(Mutex::new(restored));
            let server = thread::spawn(move || {
                let (mut conn, request) = http_request(&listener);
                assert!(request.contains("range: bytes=0-4194303"));
                write!(conn,"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-4194303/{SIZE}\r\nContent-Length: 4194304\r\nETag: \"rev\"\r\n\r\n").unwrap();
                conn.write_all(&vec![1; SIZE / 2]).unwrap();
            });
            transfer::run(&state, &retry).unwrap();
            server.join().unwrap();
            assert!(!sidecar.exists());
            let bytes = fs::read(job.dir.join("blocks.bin")).unwrap();
            assert!(bytes[..SIZE / 2].iter().all(|b| *b == 1));
            assert!(
                bytes[SIZE / 2..]
                    .iter()
                    .enumerate()
                    .all(|(i, b)| *b == ((i + SIZE / 2) / 65536) as u8)
            );
            fs::remove_dir_all(job.dir).unwrap();
            continue;
        }
        result.unwrap();
        let finished = q.lock().unwrap().jobs[0].clone();
        assert_eq!(finished.blocks.len(), cap);
        assert_eq!(finished.split_note, "limited");
        assert_eq!(finished.connections, 0);
        assert!(
            finished.blocks.iter().all(|b| b.stage == "done"
                && b.written == b.end - b.start
                && b.received == b.written)
        );
        let bytes = fs::read(job.dir.join("blocks.bin")).unwrap();
        assert_eq!(bytes.len(), SIZE);
        assert!(
            bytes
                .iter()
                .enumerate()
                .all(|(i, b)| *b == (i / 65536) as u8)
        );
        fs::remove_dir_all(job.dir).unwrap();
    }
}

fn http_request(listener: &TcpListener) -> (std::net::TcpStream, String) {
    let (mut conn, _) = listener.accept().unwrap();
    let mut request = String::new();
    while !request.contains("\r\n\r\n") {
        let mut buf = [0; 4096];
        let n = conn.read(&mut buf).unwrap();
        assert!(n > 0);
        request.push_str(&String::from_utf8_lossy(&buf[..n]));
    }
    (conn, request.to_lowercase())
}
#[test]
fn sparse_refresh_checks_before_writing() {
    let q = setup();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut j = enqueue(&q, format!("http://{}/new", listener.local_addr().unwrap()));
    j.total = 8;
    j.validator = "\"a\"".into();
    j.refresh_pending = true;
    j.checkpointed = true;
    j.name = "mine".into();
    q.lock().unwrap().jobs[0] = j.clone();
    let part = j.dir.join(format!(".fluxdown-{}-{}.part", j.id, j.token));
    let path = part.with_extension("part.json");
    fs::write(&part, b"ab..ef..").unwrap();
    let map = r#"{"total":8,"validator":"\"a\"","blocks":[{"start":4,"end":8,"received":2,"written":2},{"start":0,"end":4,"received":3,"written":2}]}"#;
    fs::write(&path, map).unwrap();
    let server = thread::spawn(move || {
        for (range, size, body) in [("2-3", 9, "xx"), ("2-3", 8, "cd"), ("6-7", 8, "gh")] {
            let (mut conn, req) = http_request(&listener);
            assert!(req.contains(&format!("range: bytes={range}")));
            assert!(req.contains("if-range: \"a\""));
            write!(conn,"HTTP/1.1 206 Partial Content\r\nContent-Disposition: attachment; filename=other\r\nContent-Range: bytes {range}/{size}\r\nETag: \"a\"\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{body}").unwrap();
        }
    });
    assert!(
        matches!(transfer::run(&q,&j),Err(transfer::Failure::Stop(s)) if s.contains("different file"))
    );
    assert_eq!(fs::read(&part).unwrap(), b"ab..ef..");
    assert_eq!(fs::read_to_string(&path).unwrap(), map);
    transfer::run(&q, &j).unwrap();
    server.join().unwrap();
    assert_eq!(fs::read(j.dir.join("mine")).unwrap(), b"abcdefgh");
    assert!(!path.exists());
    fs::remove_dir_all(j.dir).unwrap();
}
#[test]
fn redirects_filter_credentials_and_rename() {
    let q = setup();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut j = enqueue(&q, format!("http://127.0.0.1:{port}/download"));
    j.headers="Cookie: sid=test\nAuthorization: Basic YTpi\nReferer: https://example.org/\nUser-Agent: TestAgent".into();
    q.lock().unwrap().jobs[0] = j.clone();
    fs::write(j.dir.join("final name.zip"), b"old").unwrap();
    let server = thread::spawn(move || {
        for i in 0..3 {
            let (mut conn, req) = http_request(&listener);
            assert_eq!(req.contains("cookie: sid=test"), i < 2);
            assert_eq!(req.contains("authorization: basic ytpi"), i < 2);
            assert!(
                req.contains("referer: https://example.org/")
                    && req.contains("user-agent: testagent")
            );
            let status = match i {
                0 => "302 Found\r\nLocation: /next".into(),
                1 => format!("302 Found\r\nLocation: http://localhost:{port}/final%20name.zip"),
                _ => "200 OK".into(),
            };
            write!(
                conn,
                "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
        }
    });
    transfer::run(&q, &j).unwrap();
    server.join().unwrap();
    assert!(j.dir.join("final name (1).zip").exists());
    fs::remove_dir_all(j.dir).unwrap();
}

#[test]
fn changed_validator_restarts_and_uses_server_name() {
    let q = setup();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let j = enqueue(&q, format!("http://{}/get", listener.local_addr().unwrap()));
    let server = thread::spawn(move || {
        let (mut conn, _) = http_request(&listener);
        write!(conn,"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nLast-Modified: Wed, 21 Oct 2015 07:28:00 GMT\r\n\r\nab").unwrap();
        drop(conn);
        let (mut conn, req) = http_request(&listener);
        assert!(req.contains("if-range: wed, 21 oct 2015 07:28:00 gmt"));
        write!(conn,"HTTP/1.1 200 OK\r\nContent-Disposition: attachment; filename*=UTF-8''new%20file.txt\r\nETag: \"v2\"\r\nContent-Length: 4\r\n\r\nwxyz").unwrap();
    });
    assert!(transfer::run(&q, &j).is_err());
    let retry = q.lock().unwrap().jobs[0].clone();
    transfer::run(&q, &retry).unwrap();
    server.join().unwrap();
    assert_eq!(fs::read(j.dir.join("new file.txt")).unwrap(), b"wxyz");
    fs::remove_dir_all(j.dir).unwrap();
}
#[test]
fn checked_rules_and_cleanup() {
    let q = setup();
    let mut s = q.lock().unwrap();
    let dir = s.dir.clone();
    s.prefs.site_rules = serde_json::from_str(
        r#"[
        {"host":"*","category":"other","limit":2,"proxy":""},
        {"host":"example.org","category":"docs","limit":7,"proxy":"http://localhost:8080"}
    ]"#,
    )
    .unwrap();
    let mut j = Job {
        source: "https://SUB.example.org:443/file#one".into(),
        dir: dir.clone(),
        ..Default::default()
    };
    s.add_batch(vec![j.clone()]).unwrap();
    assert_eq!(s.jobs[0].category, "docs");
    assert_eq!(s.jobs[0].limit, 7);
    assert_eq!(s.jobs[0].proxy, "http://localhost:8080");
    s.jobs[0].status = "done".into();
    j.source = "https://sub.example.org/file#two".into();
    let result = serde_json::to_value(s.checked(vec![j.clone()], "ask").unwrap()).unwrap();
    assert_eq!(result["added"], 0);
    assert_eq!(result["duplicates"][0]["existing_id"], 1);
    assert_eq!(result["duplicates"][0]["status"], "done");
    assert_eq!(result["duplicates"][0]["exists_on_disk"], false);
    fs::write(dir.join("file"), "old").unwrap();
    s.remove_many([1].into(), HashSet::new()).unwrap();
    assert_eq!(s.checked(vec![j.clone()], "skip").unwrap().added, 0);
    j.source = "https://notexample.org/file".into();
    j.limit = 5;
    s.checked(vec![j.clone()], "rename").unwrap();
    assert_eq!(s.jobs[0].name, "file (1)");
    assert_eq!(s.jobs[0].category, "other");
    assert_eq!(s.jobs[0].limit, 5);
    let part = dir.join(format!(".fluxdown-2-{}.part", s.jobs[0].token));
    let side = part.with_extension("part.json");
    fs::write(&part, "").unwrap();
    fs::write(&side, "").unwrap();
    s.remove_many([2].into(), HashSet::new()).unwrap();
    assert!(!part.exists() && !side.exists());
    s.checked(vec![j], "overwrite").unwrap();
    assert!(s.jobs[0].overwrite);
    assert_eq!(fs::read_to_string(dir.join("file")).unwrap(), "old");
    s.prefs.limit = 10;
    s.add(
        Job {
            dir: dir.clone(),
            source: "https://example.org/other".into(),
            limit: 10,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert_eq!(s.jobs[0].limit, 7);
    s.checked(
        vec![Job {
            dir: dir.clone(),
            source: "https://example.org/custom".into(),
            category: "custom".into(),
            proxy: "http://localhost:99".into(),
            explicit_limit: true,
            limit: 10,
            ..Default::default()
        }],
        "ask",
    )
    .unwrap();
    assert_eq!(s.jobs[0].limit, 10);
    assert_eq!(s.jobs[0].proxy, "http://localhost:99");
    assert_eq!(s.jobs[0].category, "custom");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn overwrite_only_after_success() {
    let q = setup();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let source = format!("http://{}/original", listener.local_addr().unwrap());
    let worker = thread::spawn(move || {
        for response in ["404 Not Found", "200 OK"] {
            let (mut socket, _) = listener.accept().unwrap();
            let mut bytes = [0; 4096];
            assert!(socket.read(&mut bytes).unwrap() > 0);
            write!(
                socket,
                "HTTP/1.1 {response}\r\nContent-Length: 3\r\nConnection: close\r\n\r\nnew"
            )
            .unwrap();
        }
    });
    let mut s = q.lock().unwrap();
    let dir = s.dir.clone();
    let path = dir.join("original");
    fs::write(&path, "old").unwrap();
    s.checked(
        vec![Job {
            source,
            dir: dir.clone(),
            mode: "http".into(),
            ..Default::default()
        }],
        "overwrite",
    )
    .unwrap();
    s.jobs[0].status = "running".into();
    let job = s.jobs[0].clone();
    drop(s);
    assert!(run_job(&q, &job).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "old");
    run_job(&q, &job).unwrap();
    worker.join().unwrap();
    assert_eq!(fs::read_to_string(path).unwrap(), "new");
    fs::remove_dir_all(dir).unwrap()
}

#[test]
fn multi_http_folds_into_adaptive_engine() {
    let q = setup();
    let mut s = q.lock().unwrap();
    let dir = s.dir.clone();
    s.add_batch(vec![Job {
        source: "https://example.org/x.zip".into(),
        dir: dir.clone(),
        mode: "multi".into(),
        ..Default::default()
    }])
    .unwrap();
    assert_eq!(s.jobs[0].mode, "http");
    assert!(s.jobs[0].adaptive);
    let _ = fs::remove_dir_all(dir);
}
