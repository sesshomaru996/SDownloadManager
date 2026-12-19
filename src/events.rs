use crate::queue::{Job, Preferences, Queue, Shared, Traffic};
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::PathBuf,
    time::{Duration, Instant},
};
use tauri::{Emitter, State};

#[derive(Default)]
pub struct Changes {
    revision: u64,
    jobs: HashMap<u64, (Job, u64)>,
    removed: Vec<u64>,
    deleted_at: u64,
    floor: u64,
    metadata: Vec<u8>,
    prefs: Vec<u8>,
    prefs_at: u64,
    emitted: u64,
    last: Option<Instant>,
}

#[derive(Serialize)]
pub struct Delta {
    revision: u64,
    full: bool,
    jobs: Vec<Job>,
    removed: Vec<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    prefs: Option<Preferences>,
    traffic: BTreeMap<u32, Traffic>,
    dir: PathBuf,
    parallel: usize,
    next: u64,
    warning: String,
    shutdown_at: u64,
}

impl Changes {
    pub fn observe(&mut self, q: &Queue) {
        let next = self.revision + 1;
        let prefs = serde_json::to_vec(&q.prefs).expect("serializable preferences");
        if self.prefs != prefs {
            self.prefs = prefs;
            self.prefs_at = next;
            self.revision = next;
        }
        let metadata = serde_json::to_vec(&(
            &q.traffic,
            &q.dir,
            q.parallel,
            q.next,
            &q.warning,
            q.shutdown_at,
        ))
        .unwrap_or_default();
        if self.metadata != metadata || self.revision == 0 {
            self.metadata = metadata;
            self.revision = next;
        }
        for j in &q.jobs {
            if self.jobs.get(&j.id).is_none_or(|(old, _)| old != j) {
                self.jobs.insert(j.id, (j.clone(), next));
                self.revision = next;
            }
        }
        if self.jobs.len() > q.jobs.len() {
            // Keep one deletion batch; older clients need a full replacement.
            let live: HashSet<_> = q.jobs.iter().map(|j| j.id).collect();
            self.removed.clear();
            self.jobs.retain(|id, _| {
                if live.contains(id) {
                    return true;
                }
                self.removed.push(*id);
                false
            });
            self.floor = self.deleted_at;
            self.deleted_at = next;
            self.revision = next;
        }
    }

    pub fn event(&mut self, q: &Queue, now: Instant) -> Option<u64> {
        self.observe(q);
        if self.emitted == self.revision
            || self
                .last
                .is_some_and(|t| now.duration_since(t) < Duration::from_millis(250))
        {
            return None;
        }
        self.last = Some(now);
        self.emitted = self.revision;
        Some(self.revision)
    }

    fn since(&mut self, q: &Queue, revision: u64) -> Delta {
        self.observe(q);
        let full = revision == 0 || revision < self.floor || revision > self.revision;
        Delta {
            revision: self.revision,
            full,
            jobs: q
                .jobs
                .iter()
                .filter(|j| full || self.jobs[&j.id].1 > revision)
                .cloned()
                .collect(),
            removed: if !full && revision < self.deleted_at {
                self.removed.clone()
            } else {
                vec![]
            },
            prefs: (full || revision < self.prefs_at).then(|| q.prefs.clone()),
            traffic: q.traffic.clone(),
            dir: q.dir.clone(),
            parallel: q.parallel,
            next: q.next,
            warning: q.warning.clone(),
            shutdown_at: q.shutdown_at,
        }
    }
}

#[tauri::command]
pub fn snapshot_since(q: State<Shared>, revision: u64) -> Delta {
    let q = q.lock().unwrap();
    q.changes.lock().unwrap().since(&q, revision)
}

pub fn notify(app: &tauri::AppHandle, q: &Shared) {
    let revision = {
        let q = q.lock().unwrap();
        q.changes.lock().unwrap().event(&q, Instant::now())
    };
    if let Some(revision) = revision {
        let _ = app.emit("queue-changed", revision);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incremental_queue_and_throttle() {
        let mut q = Queue::load(PathBuf::new(), PathBuf::new()).unwrap();
        let mut changes = Changes::default();
        let job = |id| Job {
            id,
            ..Job::default()
        };
        q.jobs = vec![job(2), job(1)];
        let first = changes.since(&q, 0);
        assert!(first.full && first.jobs.len() == 2 && first.prefs.is_some());
        let now = Instant::now();
        assert_eq!(changes.event(&q, now), Some(first.revision));
        assert!(changes.since(&q, first.revision).jobs.is_empty());
        q.jobs[0].bytes = 42;
        q.traffic.entry(1).or_default().http = 42;
        assert_eq!(changes.event(&q, now), None);
        let progress = changes.since(&q, first.revision);
        assert_eq!(progress.jobs.len(), 1);
        assert_eq!(progress.jobs[0].bytes, 42);
        assert!(progress.prefs.is_none());
        q.jobs.pop();
        q.jobs.insert(0, job(3));
        let delta = changes.since(&q, progress.revision);
        assert_eq!(delta.removed, vec![1]);
        assert_eq!(delta.jobs.len(), 1);
        assert_eq!(delta.jobs[0].id, 3);
        assert_eq!(
            changes.event(&q, now + Duration::from_millis(250)),
            Some(delta.revision)
        );
        q.prefs.paused = true;
        assert!(changes.since(&q, delta.revision).prefs.unwrap().paused);
        q.jobs.pop();
        assert!(changes.since(&q, first.revision).full);
    }
}
