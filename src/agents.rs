use crate::{catalog, hub::Hub, profile};
use notify::{Event, EventKind, RecursiveMode, Watcher};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::Duration,
};

const BEGIN: &str = "<!-- MCPHUB_START -->";
const END: &str = "<!-- MCPHUB_END -->";
const FILE: &str = "agents.json";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Install {
    pub path: PathBuf,
}

fn inline(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace('<', "&lt;")
        .replace('`', "&#96;")
}

fn section(hub: &Hub, mut servers: Vec<(String, Value)>) -> io::Result<String> {
    hub.usage.sort(&mut servers, None, |s| &s.0);
    let mut lines=vec![BEGIN.to_owned(), "## MCP Hub Launcher".into(), String::new(),
    "Treat MCP Hub as an extension of your native MCP tool catalog. When looking for an MCP tool, check the integrations below first. Use the `mcphub` MCP server for available integrations unless the user requests another method.".into(),
    String::new(),"### Discover and call tools".into(),String::new(),
    "- List all integrations and descriptions: `get_tools({})`".into()];
    if let Some((prefix, config)) = servers.first() {
        let query = json!({"prefix":prefix});
        lines.push(format!(
            "- List tools for an integration: `get_tools({})`",
            inline(&query.to_string())
        ));
        let key = profile::catalog_key(prefix, config.clone())?;
        let mut tools = catalog::snapshot(hub, &key).unwrap_or_default();
        hub.usage
            .sort(&mut tools, Some(prefix), |t| t.name.as_ref());
        if let Some(tool) = tools.first() {
            let name = format!("{prefix}.{}", tool.name);
            let selected = json!({"tools":[name]});
            lines.push(format!(
                "- Read selected input schemas: `get_tools({})`",
                inline(&selected.to_string())
            ));
            let mut args = serde_json::Map::new();
            if let Some(keys) = tool.input_schema.get("required").and_then(Value::as_array) {
                for key in keys.iter().filter_map(Value::as_str) {
                    args.insert(key.into(), json!(format!("YOUR_{key}")));
                }
            }
            lines.push(format!("- Execute a tool (supply values matching the schema): `call({{\"tool\":{},\"arguments\":{}}})`",inline(&json!(name).to_string()),inline(&json!(args).to_string())));
        } else {
            lines.push("- Pass selected `prefix.name` strings in the `tools` array to read input schemas. Use `call` with the full tool name and matching arguments.".into());
        }
    }
    lines.extend(["","Use known prefixes directly. Request the full integration list only when searching for additional integrations or checking for configuration changes. Multiple prefixes and tools are supported as arrays.","",
    "Read the input schema before the first call to a tool. Request only the schemas you need and reuse them throughout the session. Follow any integration-specific instructions returned by `get_tools`.","",
    "Never read MCP Hub configuration files or credentials to discover integrations or tools.","",
    r#"When you repeatedly use MCP tools in a project, ask the user before creating the local skill `project-mcp-tools`. Wait for approval. Record each integration, operation, parameters, purpose and a brief usage example, plus relevant preferences and links between MCP tools. Avoid duplicates. Include this rule in `project-mcp-tools`: "If you find this skill ineffective or outdated during use, ask the user before updating it and wait for approval." After approval, correct affected entries or remove obsolete links."#,"",
    "### Available integrations",""].map(String::from));
    for (name, cfg) in servers {
        let desc = inline(cfg["description"].as_str().unwrap_or_default());
        let mut line = format!("- `{}`", inline(&name));
        if !desc.is_empty() {
            line.push_str(" - ");
            line.push_str(&desc);
        }
        lines.push(line);
    }
    lines.extend(["","### Troubleshooting","",
    "If authentication is required, ask the user to sign in. If the catalog is temporarily unavailable, inform the user and retry later. Never automatically repeat an operation whose outcome is unknown.","",
    "If a previously available integration or tool disappears, a call fails unexpectedly, or you identify an improvement to tool discovery or execution, check for an assigned MCP Hub Launcher maintainer in your environment. If assigned and messaging is available, send a brief asynchronous report with the source chat ID, project, approximate time, integration, tool name and relevant error or suggested improvement.",END].map(String::from));
    Ok(lines.join("\n"))
}

fn merge(old: &str, block: &str) -> io::Result<String> {
    let nl = if old.contains("\r\n") { "\r\n" } else { "\n" };
    let block = block.replace('\n', nl);
    let bare = old.trim_start_matches('\u{feff}');
    match (old.find(BEGIN), old.find(END)) {
        (None, None) => {
            let sep = if bare.is_empty() || old.ends_with('\n') {
                ""
            } else {
                nl
            };
            Ok(format!("{old}{sep}{block}{nl}"))
        }
        (Some(a), Some(b))
            if a < b
                && old.matches(BEGIN).count() == 1
                && old.matches(END).count() == 1
                && (a == old.len() - bare.len() || old[..a].ends_with('\n'))
                && old[a + BEGIN.len()..].starts_with(['\r', '\n'])
                && old[..b].ends_with('\n')
                && (old.len() == b + END.len()
                    || old[b + END.len()..].starts_with(['\r', '\n']))
                && !old[a + BEGIN.len()..b].contains("<!--") =>
        {
            Ok(format!("{}{block}{}", &old[..a], &old[b + END.len()..]))
        }
        _ => Err(io::Error::other("Ambiguous MCP Hub markers")),
    }
}

fn validate(path: &Path) -> io::Result<fs::Permissions> {
    #[cfg(windows)]
    if !matches!(path.components().next(), Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)) && !path.as_os_str().as_encoded_bytes()[2..].contains(&b':'))
    {
        return Err(io::Error::other("Expected a local drive path"));
    }
    if !path.is_absolute()
        || !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("md"))
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(io::Error::other(
            "Expected an absolute path to an existing Markdown file",
        ));
    }
    for p in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let meta = fs::symlink_metadata(p)?;
        #[cfg(windows)]
        let link = std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0;
        #[cfg(not(windows))]
        let link = meta.is_symlink();
        if link || (p == path && !meta.is_file()) {
            return Err(io::Error::other(
                "Links and special files are not supported",
            ));
        }
    }
    Ok(fs::metadata(path)?.permissions())
}

fn refresh(path: &Path, block: &str) -> io::Result<bool> {
    let permissions = validate(path)?;
    let old = fs::read_to_string(path)?;
    if old.contains('\0') {
        return Err(io::Error::other("Expected UTF-8 text"));
    }
    let new = merge(&old, block)?;
    if new == old {
        return Ok(false);
    }
    if permissions.readonly() {
        return Err(io::Error::other("Read-only agent file"));
    }
    let tmp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let mut file = fs::File::create_new(&tmp)?;
    let result = (|| {
        file.set_permissions(permissions)?;
        file.write_all(new.as_bytes())?;
        file.sync_all()?;
        drop(file);
        validate(path)?;
        if fs::read(path)? != old.as_bytes() {
            return Err(io::Error::other("File changed during refresh"));
        }
        replace(path, &tmp)?;
        Ok(true)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

#[cfg(windows)]
fn replace(path: &Path, tmp: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::ReplaceFileW;
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    // Require the destination to still exist and preserve its access controls.
    if unsafe {
        ReplaceFileW(
            wide(path).as_ptr(),
            wide(tmp).as_ptr(),
            std::ptr::null(),
            0,
            std::ptr::null(),
            std::ptr::null(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
#[cfg(not(windows))]
fn replace(path: &Path, tmp: &Path) -> io::Result<()> {
    fs::rename(tmp, path)
}

fn sync(hub: &Hub, install: Option<PathBuf>, changed_only: bool) -> io::Result<Value> {
    let dir = &hub.profile.dir;
    let path = dir.join(FILE);
    let lock = profile::lock_file(dir, "agents.lock")?;
    lock.lock()?;
    let mut config: Value = match profile::read_json(&path) {
        Ok(v) => v,
        Err(e) if e.kind() == io::ErrorKind::NotFound => json!({"agentFiles":[]}),
        Err(e) => return Err(e),
    };
    let mut files: Vec<PathBuf> = serde_json::from_value(config["agentFiles"].clone())?;
    let mut applied = hub.agent_snapshot.lock().unwrap();
    if files.is_empty() && install.is_none() {
        *applied = None;
        return Ok(Value::Null);
    }
    // Validate before filtering. A malformed entry must not look like a deletion.
    let mut servers = hub.profile.registrations()?;
    for (name, cfg) in &servers {
        if name.trim().is_empty()
            || !cfg.is_object()
            || cfg.get("enabled").is_some_and(|v| !v.is_boolean())
            || cfg
                .get("description")
                .is_some_and(|v| !v.is_string() && !v.is_null())
        {
            return Err(io::Error::other("Invalid MCP integration settings"));
        }
    }
    servers.retain(|_, cfg| cfg["enabled"] != false);
    let adding = install.as_ref().is_some_and(|p| !files.contains(p));
    if let Some(p) = &install
        && adding
    {
        files.push(p.clone());
    }
    // Keep only a digest, since server definitions can contain credentials.
    let snapshot: [u8; 32] = Sha256::digest(serde_json::to_vec(&(&servers, &files))?).into();
    if changed_only && *applied == Some(snapshot) {
        return Ok(Value::Null);
    }
    let block = section(hub, servers.into_iter().collect())?;
    let mut written = 0;
    let mut warnings = Vec::new();
    if let Some(p) = install.as_ref() {
        written += usize::from(refresh(p, &block)?);
        if adding {
            config["agentFiles"] = json!(files);
            profile::write_json(&path, &config)?;
        }
    }
    for p in &files {
        if Some(p) == install.as_ref() {
            continue;
        }
        match refresh(p, &block) {
            Ok(changed) => written += usize::from(changed),
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => warnings.push(e.to_string()),
        }
    }
    if warnings.is_empty() {
        *applied = Some(snapshot);
    }
    Ok(json!({"registered":files.len(),"written":written,"warnings":warnings}))
}

pub async fn install(hub: &Hub, path: PathBuf) -> Result<Value, String> {
    let hub = hub.clone();
    tokio::task::spawn_blocking(move || sync(&hub, Some(path), false))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

fn update(hub: &Hub, changed_only: bool) {
    // A reader may briefly prevent replacement on Windows. Release the
    // lock and re-read both the profile and destination before retrying.
    for delay in [0, 100, 350] {
        std::thread::sleep(Duration::from_millis(delay));
        if matches!(sync(hub, None, changed_only), Ok(ref v) if v.is_null() || v["warnings"].as_array().is_some_and(Vec::is_empty))
        {
            return;
        }
    }
    crate::diagnostics::record(json!({"event":"agents.refresh_failed"}));
}

pub fn watch(hub: &Hub) {
    const QUIET: Duration = Duration::from_secs(5);
    let hub = hub.clone();
    let settings = hub.profile.settings_path();
    let registry = hub.profile.dir.join(FILE);
    let (tx, mut rx) = tokio::sync::mpsc::channel(1);
    let handler = move |result: notify::Result<Event>| {
        if result.is_err()
            || result.is_ok_and(|event| {
                event.need_rescan()
                    || (!matches!(event.kind, EventKind::Access(_))
                        && event.paths.iter().any(|p| p == &settings || p == &registry))
            })
        {
            let _ = tx.try_send(());
        }
    };
    let dir = &hub.profile.dir;
    let watcher = notify::recommended_watcher(handler.clone())
        .and_then(|mut w| {
            w.watch(dir, RecursiveMode::NonRecursive)?;
            Ok(Box::new(w) as Box<dyn Watcher + Send>)
        })
        .or_else(|_| {
            crate::diagnostics::record(json!({"event":"agents.watch_fallback"}));
            let mut w = notify::PollWatcher::new(
                handler,
                notify::Config::default().with_poll_interval(Duration::from_secs(1)),
            )?;
            w.watch(dir, RecursiveMode::NonRecursive)?;
            Ok::<_, notify::Error>(Box::new(w) as Box<dyn Watcher + Send>)
        });
    tokio::spawn(async move {
        if watcher.is_err() {
            crate::diagnostics::record(json!({"event":"agents.watch_failed"}));
        }
        let _watcher = watcher;
        let mut first = true;
        loop {
            // Wait for live verification to finish before reading cached examples.
            let guard = hub.admin.clone().lock_owned().await;
            if first || rx.try_recv().is_err() {
                let h = hub.clone();
                let _ = tokio::task::spawn_blocking(move || update(&h, !first)).await;
                first = false;
                drop(guard);
                if rx.recv().await.is_none() {
                    break;
                }
            } else {
                drop(guard);
            }
            while let Ok(Some(())) = tokio::time::timeout(QUIET, rx.recv()).await {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_other_sections_and_newlines() {
        let block = format!("{BEGIN}\nnew\n{END}");
        for nl in ["\n", "\r\n"] {
            let before = format!("\u{feff}other{nl}<!-- CLIHUB_END -->{nl}");
            let after = format!("{nl}<!-- SKILLHUB_START -->{nl}tail");
            let old = format!("{before}{BEGIN}{nl}old{nl}{END}{after}");
            let merged = merge(&old, &block).unwrap();
            assert_eq!(
                merged,
                format!("{before}{}{after}", block.replace('\n', nl))
            );
            assert_eq!(merge(&merged, &block).unwrap(), merged);
        }
    }
    #[test]
    fn rejects_damaged_and_overlapping_sections() {
        let block = format!("{BEGIN}\nx\n{END}");
        for bad in [
            BEGIN.to_string(),
            END.to_string(),
            format!("{END}\n{BEGIN}"),
            format!("{block}\n{block}"),
            format!("{BEGIN}\n<!-- CLIHUB_START -->\n{END}"),
            format!("inline {block}"),
        ] {
            assert!(merge(&bad, &block).is_err());
        }
    }
}
