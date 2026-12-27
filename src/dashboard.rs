//! In-memory HTTP activity. The renderer never runs on the request thread.
#[cfg(windows)]
pub(crate) mod processes;

use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

#[derive(Clone, Default)]
pub(crate) struct Row {
    pub(crate) order: u64,
    pub(crate) time: String,
    pub(crate) ok: u64,
    pub(crate) errors: u64,
    pub(crate) running: u64,

    pub(crate) last: Option<Duration>,
    pub(crate) total: Duration,
}
#[derive(Clone, Default)]
pub(crate) struct State {
    pub(crate) rows: HashMap<String, Row>,
    pub(crate) sequence: u64,
    pub(crate) hits: u64,
    pub(crate) misses: u64,
    pub(crate) last_known: u64,
    pub(crate) resources: String,
    integrations: Option<usize>,
}
impl State {
    fn touch(&mut self, name: &str) -> &mut Row {
        self.sequence += 1;
        let row = self.rows.entry(name.to_owned()).or_default();
        row.order = self.sequence;
        row.time = jiff::Timestamp::now().strftime("%H:%M:%S").to_string();
        row
    }
    fn begin(&mut self, name: &str) -> String {
        // Arbitrary client-supplied names cannot grow process memory indefinitely.
        let key = if self.rows.len() >= 1024 && !self.rows.contains_key(name) {
            "other"
        } else {
            name
        };
        self.touch(key).running += 1;
        key.to_owned()
    }
    fn finish(&mut self, name: &str, error: bool, duration: Option<Duration>) {
        let row = self.touch(name);
        row.running -= 1;
        if error {
            row.errors += 1
        } else {
            row.ok += 1
        }

        row.last = duration;
        row.total += duration.unwrap_or_default();
    }
}

static PANEL: OnceLock<Mutex<State>> = OnceLock::new();
pub fn active() -> bool {
    PANEL.get().is_some()
}
fn update(f: impl FnOnce(&mut State)) {
    if let Some(state) = PANEL.get() {
        f(&mut state.lock().unwrap());
    }
}
pub fn cache(event: &str) {
    update(|s| match event {
        "cache.hit" => s.hits += 1,
        "cache.miss" => s.misses += 1,
        "cache.last_known" => s.last_known += 1,
        _ => {}
    })
}

pub struct Activity(Option<(String, Instant)>);
pub fn begin(name: &str) -> Activity {
    let mut op = Activity(None);
    update(|s| op.0 = Some((s.begin(name), Instant::now())));
    op
}
impl Activity {
    pub fn end(mut self, error: bool) {
        if let Some((name, t)) = self.0.take() {
            update(|s| s.finish(&name, error, Some(t.elapsed())))
        }
    }
}
impl Drop for Activity {
    fn drop(&mut self) {
        if let Some((name, t)) = self.0.take() {
            update(|s| s.finish(&name, true, Some(t.elapsed())))
        }
    }
}
pub fn event(name: &str, error: bool) {
    update(|s| {
        let key = s.begin(name);
        s.finish(&key, error, None)
    })
}

#[cfg(windows)]
pub fn sample(hub: &crate::hub::Hub) {
    if let Ok((ram, count, summary)) = processes::snapshot(hub) {
        if active() {
            let integrations = hub.profile.servers().ok().map(|servers| servers.len());
            update(|s| {
                s.resources = summary;
                s.integrations = integrations;
            })
        } else {
            eprintln!(
                "{} STATS http_ram={:.1}MiB launcher_processes={count}",
                jiff::Timestamp::now().strftime("%H:%M:%SZ"),
                ram as f64 / 1048576.
            )
        }
    }
}

pub(crate) fn duration(ms: f64) -> String {
    if ms >= 1000. {
        format!("{:.1}s", ms / 1000.)
    } else {
        format!("{ms:.0}ms")
    }
}
impl Row {
    pub(crate) fn average(&self) -> Duration {
        self.total.div_f64((self.ok + self.errors).max(1) as f64)
    }
}
impl State {
    pub fn summary(&self) -> String {
        let (mut ok, mut err, mut active, mut timed, mut ms) = (0, 0, 0, 0, 0.);
        for r in self.rows.values() {
            ok += r.ok;
            err += r.errors;
            active += r.running;
            if r.last.is_some() {
                timed += r.ok + r.errors;
                ms += r.total.as_secs_f64() * 1000.;
            }
        }
        let avg = duration(ms / timed.max(1) as f64);
        let n = self
            .integrations
            .map_or_else(|| "-".into(), |v| v.to_string());
        format!(
            "Events     {ok} OK       {err} errors       {active} running       Average   {avg}       Integrations   {n}"
        )
    }
}
pub fn snapshot() -> State {
    PANEL.get().unwrap().lock().unwrap().clone()
}
pub fn start(port: u16, hub: crate::hub::Hub) -> Option<tokio::sync::oneshot::Receiver<()>> {
    #[cfg(windows)]
    if !crate::headless() {
        PANEL.get_or_init(Default::default);
        return Some(crate::gui::start(port, hub));
    }
    let _ = (port, hub);
    None
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn concurrent_calls_and_events() {
        let mut s = State {
            hits: 3,
            misses: 1,
            ..Default::default()
        };
        s.begin("x.run");
        s.begin("x.run");
        s.finish("x.run", false, Some(Duration::from_millis(40)));
        assert_eq!(s.rows["x.run"].running, 1);
        s.begin("HTTP 401");
        s.finish("HTTP 401", true, None);
        s.finish("x.run", true, Some(Duration::from_millis(80)));
        let row = &s.rows["x.run"];
        assert_eq!((row.ok, row.errors, row.running), (1, 1, 0));
        assert_eq!(row.average(), Duration::from_millis(60));
        assert!(row.order > s.rows["HTTP 401"].order);
    }
}
