use std::{
    env,
    path::PathBuf,
    process::{Command, Stdio},
    time::Duration,
};

const PACKAGE: &str = "@samanhappy/mcphub@latest";

fn locate(name: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .find(|path| path.is_file())
}

async fn available(cmd: &Command) -> bool {
    let mut probe = tokio::process::Command::new(cmd.get_program());
    probe
        .args(cmd.get_args())
        .arg("--version")
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    probe.creation_flags(0x0800_0000);
    matches!(tokio::time::timeout(Duration::from_secs(10),probe.status()).await,Ok(Ok(status)) if status.success())
}

pub(super) fn candidates() -> impl Iterator<Item = (Command, bool)> {
    [
        ("chub", Some("bunx"), true),
        ("chub", Some("npx"), false),
        ("bun", Some("x"), true),
        ("npx", None, false),
    ]
    .into_iter()
    .filter_map(|(name, prefix, bun)| {
        let filename = if cfg!(windows) {
            if name == "npx" {
                "npx.cmd".into()
            } else {
                format!("{name}.exe")
            }
        } else {
            name.to_string()
        };
        let exe = locate(&filename)?;
        let mut cmd = Command::new(exe);
        cmd.args(prefix);
        Some((cmd, bun))
    })
}

pub(super) async fn prepare(cmd: &mut Command, bun: bool) -> bool {
    if !available(cmd).await {
        return false;
    }
    if bun {
        // JSON profiles do not use the native SQLite addon.
        cmd.args(["--bun", "--ignore-scripts"]);
    } else {
        cmd.args(["-y", "--prefer-online"]);
    }
    cmd.arg(PACKAGE);
    true
}
