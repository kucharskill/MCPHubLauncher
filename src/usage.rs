use crate::profile::{lock_file, read_json, write_json};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Default, Serialize, Deserialize)]
struct Integration {
    score: u8,
    tools: BTreeMap<String, u8>,
}
type Scores = BTreeMap<String, Integration>;

struct Hit {
    server: String,
    tool: String,
    servers: usize,
    tools: usize,
}

fn normalize<T>(count: usize, scores: &mut BTreeMap<String, T>, field: impl Fn(&mut T) -> &mut u8) {
    let threshold = (3 * count.clamp(10, 30)) as u8;
    while scores.values_mut().any(|v| *field(v) >= threshold) {
        for score in scores.values_mut().map(&field) {
            if *score > 0 {
                *score = ((u16::from(*score) * 2 / 3) as u8).max(1);
            }
        }
    }
}

impl Hit {
    fn apply(&self, scores: &mut Scores) {
        let entry = scores.entry(self.server.clone()).or_default();
        let value = entry.tools.entry(self.tool.clone()).or_default();
        *value = value.saturating_add(1);
        entry.score = entry.score.saturating_add(1);
        normalize(self.tools, &mut entry.tools, |v| v);
        normalize(self.servers, scores, |s| &mut s.score);
    }
}

#[derive(Default)]
struct State {
    scores: Scores,
    pending: Vec<Hit>,
    sizes: BTreeMap<String, (std::time::SystemTime, usize)>,
}
pub struct Usage {
    dir: PathBuf,
    state: Mutex<State>,
}

impl Usage {
    pub fn open(dir: &Path) -> Self {
        let scores = read_json(&dir.join("usage.json")).unwrap_or_default();
        Self {
            dir: dir.into(),
            state: Mutex::new(State {
                scores,
                ..State::default()
            }),
        }
    }
    // Avoid decoding the same catalog on every call. Never wake a backend for statistics.
    pub fn tool_count(&self, key: &str, read: impl FnOnce() -> usize) -> usize {
        let file = self.dir.join("catalog").join(format!("{key}.json"));
        let Ok(modified) = file.metadata().and_then(|m| m.modified()) else {
            return 0;
        };
        let mut state = self.state.lock().unwrap();
        if let Some(&(stamp, count)) = state.sizes.get(key)
            && stamp == modified
        {
            return count;
        }
        let count = read();
        state.sizes.insert(key.to_owned(), (modified, count));
        count
    }
    pub fn record(&self, server: &str, tool: &str, servers: usize, tools: usize) {
        let hit = Hit {
            server: server.into(),
            tool: tool.into(),
            servers,
            tools,
        };
        let mut state = self.state.lock().unwrap();
        hit.apply(&mut state.scores);
        state.pending.push(hit);
    }
    pub fn sort<T>(&self, items: &mut [T], server: Option<&str>, name: impl Fn(&T) -> &str) {
        let state = self.state.lock().unwrap();
        let score = |key: &str| {
            match server {
                None => state.scores.get(key).map(|s| s.score),
                Some(prefix) => state
                    .scores
                    .get(prefix)
                    .and_then(|s| s.tools.get(key).copied()),
            }
            .unwrap_or_default()
        };
        items.sort_by(|a, b| {
            score(name(b))
                .cmp(&score(name(a)))
                .then_with(|| name(a).cmp(name(b)))
        });
    }
    pub fn start(self: &Arc<Self>) {
        let usage = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(60)).await;
                let copy = usage.clone();
                let _ = tokio::task::spawn_blocking(move || copy.flush()).await;
            }
        });
    }
    pub fn flush(&self) {
        if let Err(e) = self.save() {
            eprintln!("Cannot save usage.json: {e}");
        }
    }
    fn save(&self) -> io::Result<()> {
        let mut state = self.state.lock().unwrap();
        if state.pending.is_empty() {
            return Ok(());
        }
        // Replay only this process's successes on top of the latest shared snapshot.
        let lock = lock_file(&self.dir, "usage.lock")?;
        lock.lock()?;
        let path = self.dir.join("usage.json");
        let mut scores = match read_json::<Scores>(&path) {
            Ok(scores) => scores,
            Err(e) if e.kind() == io::ErrorKind::NotFound || e.kind() == io::ErrorKind::Other => {
                Scores::new()
            }
            Err(e) => return Err(e),
        };
        for hit in &state.pending {
            hit.apply(&mut scores);
        }
        write_json(&path, &scores)?;
        state.scores = scores;
        state.pending.clear();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_thresholds_and_shrinking_catalog() {
        let mut s = Scores::new();
        let mut h = Hit {
            server: "a".into(),
            tool: "x".into(),
            servers: 24,
            tools: 171,
        };
        for _ in 0..72 {
            h.apply(&mut s);
        }
        assert_eq!((s["a"].score, s["a"].tools["x"]), (48, 72));
        for _ in 0..18 {
            h.apply(&mut s);
        }
        assert_eq!((s["a"].score, s["a"].tools["x"]), (66, 60));
        h.tools = 4;
        h.tool = "y".into();
        h.apply(&mut s);
        assert_eq!((s["a"].tools["x"], s["a"].tools["y"]), (26, 1));
        h.server = "b".into();
        for _ in 0..72 {
            h.apply(&mut s);
        }
        assert_eq!((s["a"].score, s["a"].tools["x"]), (44, 26));
    }
    #[test]
    fn two_writers() {
        let dir = Path::new(".tmp").join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&dir).unwrap();
        let a = Usage::open(&dir);
        let b = Usage::open(&dir);
        for u in [&a, &b] {
            u.record("z", "t", 2, 3);
            u.save().unwrap();
        }
        let c = Usage::open(&dir);
        let mut names = ["b", "z", "a"];
        c.sort(&mut names, None, |s| *s);
        assert_eq!(names, ["z", "a", "b"]);
        let state = c.state.lock().unwrap();
        assert_eq!(state.scores["z"].score, 2);
        assert_eq!(state.scores["z"].tools["t"], 2);
    }
}
