mod http;
#[cfg(test)]
mod tests;
use crate::install_cleanup;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const UPDATE_BUDGET: Duration = Duration::from_secs(30);
const API: &str = "https://api.github.com/repos/kucharskill/MCPHubLauncher/releases/latest";
const CONFIG: &str = "mcphub-launcher.json";

pub struct Guard(Arc<Mutex<bool>>);
impl Drop for Guard {
    fn drop(&mut self) {
        // A normal launcher exit can cancel downloads, but waits for the brief file-swap section.
        if let Ok(mut stopped) = self.0.lock() {
            *stopped = true;
        }
    }
}

use std::sync::atomic::{AtomicU8, Ordering};
static STATUS: AtomicU8 = AtomicU8::new(0);
pub fn checking() -> bool {
    STATUS.load(Ordering::Acquire) == 1
}
pub fn status() -> &'static str {
    match STATUS.load(Ordering::Acquire) {
        1 => "Checking for updates...",
        2 => "Up to date",
        3 => "Update ready. Restart to apply.",
        4 => "Update check unavailable",
        _ => "",
    }
}
pub fn start() -> Option<Guard> {
    let executable = std::env::current_exe().ok()?;
    if executable.file_name()? != "mcphub-launcher.exe" {
        return None;
    }
    let directory = executable.parent()?.to_path_buf();
    let stopped = Arc::new(Mutex::new(false));
    let cancel = stopped.clone();
    let deadline = Instant::now() + UPDATE_BUDGET;
    STATUS.store(1, Ordering::Release);
    std::thread::Builder::new()
        .name("mcp-update".into())
        .spawn(move || {
            let state = match attempt(&directory, &cancel, deadline, http::get) {
                Ok(true) => 3,
                Ok(false) => 2,
                Err(_) => 4,
            };
            STATUS.store(state, Ordering::Release);
        })
        .map_err(|_| STATUS.store(4, Ordering::Release))
        .ok()?;
    Some(Guard(stopped))
}

fn remaining(deadline: Instant) -> io::Result<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|d| !d.is_zero())
        .ok_or_else(|| io::ErrorKind::TimedOut.into())
}

fn digest(path: &Path) -> io::Result<String> {
    Ok(format!("sha256:{:x}", Sha256::digest(fs::read(path)?)))
}
struct Incoming(PathBuf);
impl Drop for Incoming {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

type Fetch<'a> = dyn FnMut(&str, &mut dyn io::Write, usize, Instant) -> io::Result<()> + 'a;
const MAX_SIZE: usize = 32 * 1024 * 1024;

fn github_asset(get: &mut Fetch<'_>, deadline: Instant) -> io::Result<(String, String)> {
    let mut bytes = Vec::new();
    get(API, &mut bytes, 2 * 1024 * 1024, deadline)?;
    let release: Value = serde_json::from_slice(&bytes)?;
    let assets = release["assets"]
        .as_array()
        .ok_or_else(|| io::Error::other("missing release assets"))?;
    let mut assets = assets
        .iter()
        .filter(|asset| asset["name"] == "mcphub-launcher.exe");
    let asset = assets
        .next()
        .ok_or_else(|| io::Error::other("missing executable"))?;
    if assets.next().is_some() {
        return Err(io::Error::other("ambiguous executable"));
    }
    let expected = asset["digest"]
        .as_str()
        .filter(|value| {
            value
                .strip_prefix("sha256:")
                .is_some_and(|hash| hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
        })
        .ok_or_else(|| io::Error::other("missing asset SHA-256"))?
        .to_ascii_lowercase();
    let url = asset["browser_download_url"]
        .as_str()
        .ok_or_else(|| io::Error::other("missing download URL"))?;
    if !url.starts_with("https://github.com/kucharskill/MCPHubLauncher/releases/download/") {
        return Err(io::Error::other("unexpected release URL"));
    }

    Ok((expected, url.to_owned()))
}

fn attempt(
    directory: &Path,
    stopped: &Mutex<bool>,
    deadline: Instant,
    mut get: impl FnMut(&str, &mut dyn io::Write, usize, Instant) -> io::Result<()>,
) -> io::Result<bool> {
    let _lock = install_cleanup::lock(directory)?;
    install_cleanup::clean(directory);
    let config = directory.join(CONFIG);
    let state: Value = match crate::profile::read_json(&config) {
        Ok(value) => value,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let value = json!({"updatePath":API});
            crate::profile::write_json(&config, &value)?;
            value
        }
        Err(e) => return Err(e),
    };
    let source = state["updatePath"]
        .as_str()
        .ok_or_else(|| io::Error::other("invalid updatePath"))?;
    let (expected, url) = if source == API {
        let (sha, url) = github_asset(&mut get, deadline)?;
        (sha, Some(url))
    } else {
        let path = Path::new(source);
        if !path.is_absolute() {
            return Err(io::Error::other("expected an absolute update path"));
        }
        let meta = path.metadata()?;
        if !meta.is_file() || !(1..=MAX_SIZE as u64).contains(&meta.len()) {
            return Err(io::Error::other("invalid local update file"));
        }
        (digest(path)?, None)
    };
    if expected == digest(&directory.join("mcphub-launcher.exe"))? {
        return Ok(false);
    }
    remaining(deadline)?;
    let (id, incoming) = staging(directory);
    {
        let mut file = fs::File::create_new(&incoming.0)?;
        if let Some(url) = url {
            get(&url, &mut file, MAX_SIZE, deadline)?;
        } else {
            io::copy(&mut fs::File::open(source)?, &mut file)?;
        }
        file.sync_all()?;
    }
    if digest(&incoming.0)? != expected {
        return Err(io::Error::other("asset SHA-256 mismatch"));
    }
    replace(directory, incoming, &id, stopped, deadline)?;
    Ok(true)
}

fn staging(directory: &Path) -> (String, Incoming) {
    let id = uuid::Uuid::new_v4().simple().to_string();
    let incoming = Incoming(directory.join(format!("mcphub-launcher.new-{id}.exe")));
    (id, incoming)
}

fn replace(
    directory: &Path,
    incoming: Incoming,
    id: &str,
    stopped: &Mutex<bool>,
    deadline: Instant,
) -> io::Result<()> {
    let cancelled = stopped
        .lock()
        .map_err(|_| io::Error::other("updater stopped"))?;
    if *cancelled {
        return Ok(());
    }
    let target = directory.join("mcphub-launcher.exe");
    let backup = directory.join(format!("mcphub-launcher.old-{id}.exe"));
    // Once the swap begins, always finish it or roll back.
    remaining(deadline)?;
    fs::rename(&target, &backup)?;
    if let Err(error) = fs::rename(&incoming.0, &target) {
        let _ = fs::rename(&backup, &target);
        return Err(error);
    }
    Ok(())
}
