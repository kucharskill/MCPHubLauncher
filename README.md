# MCP Hub Launcher

Connect Streamable HTTP clients to one shared, local [MCPHub](https://github.com/samanhappy/mcphub). The Rust launcher handles MCP 2026-07-28 discovery, legacy initialization and ping, and `tools/list` locally. Discovery lists the available integration prefixes.

Clients share one local MCPHub per profile. Both listeners use loopback.

## Install

On Windows x64, install from PowerShell. The first start needs internet access and a writable installation folder.

```powershell
irm https://raw.githubusercontent.com/kucharskill/MCPHubLauncher/main/install.ps1 | iex
```

Run the same command to reinstall. You can also download the [executable](https://github.com/kucharskill/MCPHubLauncher/releases/latest/download/mcphub-launcher.exe) into any writable folder.

Each HTTP server start checks for updates in the background. The launcher creates `mcphub-launcher.json` beside the executable with `updatePath` set to the public GitHub release API. No GitHub account is required. For a local build, set `updatePath` to an absolute path or a path relative to the launcher, such as `../target/release/mcphub-launcher.exe`. If the file is missing or unreadable, the launcher checks GitHub. Both sources use SHA-256. A verified replacement takes effect on the next launch. Failed checks leave the current version running.

The launcher uses `chub.exe` from PATH first. If absent, it uses `bin/chub.exe` beside the launcher, downloading it from [CLI Hub](https://github.com/kucharskill/CLIHub/releases/latest) and verifying the release SHA-256 if necessary. Only the hub process tree gets the extra PATH entry. CLI Hub manages its own runtimes, so you can start MCPHub without installing Node.js or Bun separately. Individual integrations may have additional requirements.

The launcher runs `chub bunx --bun --ignore-scripts @samanhappy/mcphub@latest`. A running hub keeps its version.

Set `profileBackupDir` in `mcphub-launcher.json` to a private folder, for example `"profileBackupDir": "backup"` relative to the executable. An empty string disables backups. On startup and after a successful integration add, edit or deletion, the launcher replaces one copy of `mcp_settings.json`. This file can contain secrets. Use a separate destination for each profile. The backup excludes separate credentials, tokens and external files.

To migrate, stop both processes first. Copy your profile to `data` beside the executable or pass its existing path with `--profile-dir`. Keep credentials and settings together. Check absolute paths in your integrations.

## Local HTTP

Start the launcher before connecting a client. Streamable HTTP is the only client transport. Existing stdio backends still run through MCPHub.

```powershell
& "$env:LOCALAPPDATA\MCPHubLauncher\mcphub-launcher.exe"
```

Click the launcher icon in the Windows notification area. Use **Copy URL** and **Copy token** to configure your client. The usual URL is `http://127.0.0.1:31322/mcp`. Keep the bearer token private. It grants tool and administration access. The endpoint rejects requests with an Origin header. Check that `tools/list` includes `get_tools`.

Each installation runs one HTTP server, even if you select a different profile or port. Starting the launcher again with the same profile opens its window. Closing or minimizing the window hides it. Right-click the icon and choose **Exit** to stop the launcher.

Edit `httpPort` (default `31322`) and `hubPort` (default `31321`) in `mcphub-launcher.json` to choose preferred ports. The flags `--http-port` and `--port` override them for one launch. Each start tries that port first, then a free port if necessary. The launcher writes its PID and port to `runtime.json`. The file can outlive the process. Verify the listener before sending credentials and update clients with a fixed URL if the port changes.

Select **Start with Windows** to launch the app at sign-in for your Windows account. Choose **Restart launcher** to apply a verified update. Restarting closes HTTP connections and resets the dashboard counters. MCPHub keeps running. Wait for active calls to finish.

Click an integration in the dashboard to expand its cached tools, or use the right and left arrow keys. Hover over a name for its description. The count shows the last known number of tools. Blank statistics mean no activity since launch. The dashboard reads local files only, including expired catalogs. Expanding a group never starts its server.

The dashboard sorts groups and their operations by most recent activity. It shows successes, errors, active calls and response times since startup. Click a column heading to sort. Counters stay in memory. Every 30 seconds, Windows reports working sets for launchers with the same executable name, this profile's MCPHub and its descendants. An asterisk marks a partial memory total.

Redirect stderr to keep a plain text log with UTC timestamps. Match each tool's `BEGIN` line to its `OK` or `ERROR` line by number. The log omits request and response payloads.

For automation, use `--headless` with redirected streams. The launcher writes the bearer token to stdout and diagnostics to stderr. Keep these streams private.

## Tool timeouts

The launcher waits up to 7,400 seconds for a tool reply. When it starts MCPHub, it sets a default of 7,200 seconds per backend request. Set the client timeout higher than both to allow time for startup.

To override these defaults, set values from 1 to 2,147,483,647 in whole milliseconds in the launcher's environment. `MCPHUB_STDIO_REPLY_TIMEOUT_MS` applies to each new launcher. `DEFAULT_REQUEST_TIMEOUT` takes effect when the shared hub next starts. An integration's `options.timeout` overrides the hub default. Idle shutdown and the launcher's 120-second catalog timeout are separate.

## Use

- `get_tools({})` lists enabled integration prefixes and descriptions from the local profile.
- `get_tools({"prefix":"echo"})` lists tool names and descriptions. Use `get_tools({"prefix":["echo","notes"]})` for several integrations.
- `get_tools({"prefix":"echo","query":"repeat text"})` finds the right tool when an integration has many. Describe the task in a few words to get up to 15 best matches. Without `query`, long lists show every tool name with shorter descriptions.
- `get_tools({"tools":["echo.repeat","notes.search"]})` returns the selected definitions with input schemas in request order. Use a one-element array for a single tool.
- `call({"tool":"echo.repeat","arguments":{"text":"hello"}})` runs the selected tool. Replace `echo.repeat` with a name returned by `get_tools`. For recognized argument errors, the launcher includes the cached input schema if available.
- `add_integration`, `get_integration` and `edit_integration` use the MCPHub server API.
- `reload_integration` reconnects a selected integration and refreshes its catalog. `delete_integration` removes its registration. Both accept the integration name in `server`.
- To restart MCPHub on Windows, use `reload_integration({"all":true})` without `server` or run `mcphub-launcher.exe --restart-hub`. This interrupts active MCP calls across the profile. The launcher clears tool catalogs and starts MCPHub using `@latest`. The HTTP listener stays up and on-demand integrations start on next use.

The launcher reuses each integration’s tool catalog for 10 minutes within the shared local profile, even when MCPHub reports a zero TTL. Reload the integration to refresh it immediately. The dashboard counts fresh reads as hits, fallback responses as last_known and other lookups as misses. Changing only `options.timeout` or `options.maxTotalTimeout` preserves the cached catalog. When a refresh takes more than 300 ms, it can return that snapshot as `catalogSource: last_known` and update it when MCPHub replies. Tool calls use the live hub. On first use, fetching an uncached catalog waits for the hub. Startup may also prompt MCPHub to populate its own missing backend catalogs.

The default profile is the `data` folder beside the executable, with preferred internal MCPHub port `31321`. When starting MCPHub, the launcher selects a free fallback if necessary and records the selected port in `hub-port.json`. A running hub keeps its port until it exits. The profile contains `mcp_settings.json`, the catalog cache, and `hub.log`. For a separate instance, use another installation folder and a different profile. The internal hub stays up when the HTTP launcher stops. Its logs can include backend diagnostics, and its profile holds the local hub credentials.

Register a trusted server with `add_integration({"server":"echo","config":{"type":"stdio","command":"node","args":["C:/tools/echo.mjs"],"startOnDemand":true}})`. The launcher verifies enabled servers and returns the live tool count. Use `get_integration({"server":"echo"})` to read the status and configuration, then pass the complete native configuration to `edit_integration`. Keep MCPHub's `hiddenValues` for unchanged secrets. Clients can run commands and access sensitive settings. Only connect trusted clients.

The startup summary and integration lists rank frequently used integrations first. Each integration ranks its own tools independently. Only successful backend calls earn points. Scores shrink proportionally at a size-dependent threshold and are saved to `usage.json` every minute when changed and on normal exit. A missing or invalid usage file starts with empty rankings. Explicit tool selections keep the order you request.

## Keep agent instructions up to date

Choose an existing UTF-8 Markdown file and call `agent_install({"path":"C:/Work/AGENTS.md"})` with its absolute local path. This authorizes the launcher to maintain one section in that file. A first installation normally returns `{"registered":1,"written":1,"warnings":[]}`. Repeat for other files. Only register files that may contain your integration names and descriptions.

The launcher lists enabled integrations in the same usage order as `get_tools({})`. Examples use the top integration and its highest-ranked cached tool. Replace placeholder argument values using the input schema. If the catalog is missing, the launcher gives general instructions without starting the integration.

The launcher refreshes registered files at startup. To refresh them immediately, run `agent_install` again with a registered path. The launcher watches the profile directory for changes to `mcp_settings.json` and `agents.json`, including atomic replacements. Five seconds after the last save, it checks for changes to enabled integrations or registered paths. Edits through MCP, the dashboard, a text editor or a script need no further request or restart.

Each refresh uses the current rankings and cached tools. Changes to usage statistics or the cache alone do not trigger a refresh. Invalid configuration leaves the previous sections intact. The launcher skips unchanged text and missing files. Missing files stay registered for the next refresh.

Keep your own instructions outside `<!-- MCPHUB_START -->` and `<!-- MCPHUB_END -->`. Ambiguous markers prevent an update. To stop updates, remove the path from `agentFiles` in the profile's `agents.json` before deleting the section.

## Start a local HTTP server on Windows

For a trusted `streamable-http` or `sse` integration, add an optional `startup` object to its configuration. For example, if your Node script serves MCP at the URL below, use this configuration with `add_integration` or `edit_integration`.

```json
{
  "type": "streamable-http",
  "owner": "admin",
  "url": "http://127.0.0.1:8080/mcp",
  "startup": {
    "command": "node",
    "args": ["C:/tools/server.mjs"],
    "env": { "PORT": "8080" },
    "managed": true
  },
  "instructions": "Use the status tool before starting a new task."
}
```

For loopback URLs, MCPHub checks the owner account. Use the actual administrator account of the trusted profile. The launcher never changes ownership automatically.

The launcher runs the command when it starts, when you enable or add the integration, and when you change its startup settings. It passes arguments separately and routes bare `node`, `npx`, `bun` and `bunx` commands through CLI Hub. Use an absolute executable path to select a specific program. The server must serve the configured URL. The launcher does not scan ports or discover a different URL.

By default, the launcher owns the process tree. If the entire tree exits, the next request for that integration's catalog or tools starts it again. Disabling or deleting the integration, removing `startup`, or closing the launcher stops the tree. Set `managed` to `false` for a command such as starting a Windows service. The launcher starts that command without waiting for completion or managing its lifetime.

Explicit `reload_integration` reruns the command, stopping the previous managed tree first. With `all: true` this affects every enabled startup command. The separate `--restart-hub` CLI option only restarts MCPHub. Keep unmanaged commands safe to repeat.

The optional `instructions` field works for all integration types. Clients see it when they request the integration's tools or schemas via `get_tools`.

## Diagnostics

Call `logs({})` for the profile's log folder and the 10 latest events across launcher processes. Use `logs({"hours":24,"limit":100})` for the last day. Filter by exact integration with `logs({"prefix":"echo"})` or by command with `logs({"tool":"echo.echo"})`. The launcher searches summary files in the profile log folder and its subfolders. Pass `nextBefore` as `before` with the same time range to read older events.

By default, each launcher writes JSONL summaries and full traces under `%TEMP%\mcphub-launcher\logs\<profile hash>`. Traces include startup environment variables and routing metadata and may contain private data or secrets despite field masking. Set `MCPHUB_STDIO_LOG=summary` to record only summaries or `MCPHUB_STDIO_LOG=off` to disable recording. Delete traces after troubleshooting.

## Build

```powershell
cargo build --release --locked
node --test tests/http.test.mjs
```

Set `HUB_TEST_LIVE=1` to also test the real MCPHub npm package and a fixture stdio backend. GitHub Actions publishes the tested Windows EXE as a release asset after a successful push to `main`.
