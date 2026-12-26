# MCPHubSTDIO

Connect stdio and Streamable HTTP clients to one shared, local [MCPHub](https://github.com/samanhappy/mcphub). The Rust starter handles MCP 2026-07-28 discovery, legacy initialization and ping, and `tools/list` locally. Discovery lists the available integration prefixes.

Each Windows user gets a local profile. The first starter launches MCPHub through `npx`, and later starters use the running instance. MCPHub talks to backend servers and can keep stdio backends idle between calls. It uses JSON settings and listens only on loopback.

## Install

Install from PowerShell on Windows x64 with Node.js 22 or later and `npx` on PATH.

```powershell
irm https://raw.githubusercontent.com/kucharskill/MCPHubSTDIO/main/install.ps1 | iex
```

The installed starter checks GitHub Releases in the background at startup, at most once every 10 minutes per installation. It skips checks for the first 10 minutes after installation. New processes use the updated executable. Run the same command to update immediately or reinstall.

For local builds, place `mcphub-stdio.json` beside the executable with `{"updatePath":"C:/build/mcphub-stdio.exe"}`. Each startup checks that file instead of GitHub.

MCPHub resolves its latest npm version whenever the shared hub starts.

In Codex, point one stdio MCP entry at the installed executable under your Windows profile.

```toml
[mcp_servers.mcphub]
command = 'C:\Users\you\AppData\Local\Programs\MCPHubSTDIO\mcphub-stdio.exe'
tool_timeout_sec = 7500
```

## Local HTTP

The launcher uses stdio by default. To serve Streamable HTTP, start a separate instance and leave it running. Both modes share the same local MCPHub.

```powershell
& "$env:LOCALAPPDATA\Programs\MCPHubSTDIO\mcphub-stdio.exe" --http-only
```

Use the printed URL (normally `http://127.0.0.1:31322/mcp`) and the single line on stdout as your bearer token. The URL and logs go to stderr. Keep stdout and terminal history private. The token grants the same tool and administration access as stdio. The endpoint rejects requests with an Origin header. Check that `tools/list` includes `get_tools`.

Only one HTTP server runs per profile. A second `--http-only` invocation reads the same token from `%LOCALAPPDATA%\MCPHubSTDIO\http-token.json`, prints it to stdout, reports the PID and URL on stderr, and exits with code 0. Closing the server leaves stdio clients running. To restart HTTP, run the command again.

Use `--http-port` to choose a preferred port. Each start tries that port first, then a free port if necessary. The launcher writes its PID and port to `runtime.json`. The file can outlive the process. Verify the listener before sending credentials and update clients with a fixed URL if the port changes.

In an interactive terminal, the HTTP dashboard fills the window and resizes with it. Scroll with the mouse wheel, arrow keys, `PgUp`, `PgDn`, `Home` or `End`. The header stays in place while rows update. Press `Ctrl+C` to stop the HTTP server and restore the previous screen.

The HTTP console groups calls and connection events by most recent activity. It shows successes, errors, active calls and response times since startup. Counters stay in memory. Every 30 seconds, Windows reports working sets for launchers with the same executable name, this profile's MCPHub and its descendants. An asterisk marks a partial memory total.

Redirect stderr to keep a plain text log with UTC timestamps. Match each tool's `BEGIN` line to its `OK` or `ERROR` line by number. The log omits payloads and traffic from other launchers.

## Tool timeouts

The starter waits up to 7,400 seconds for a tool reply. When it starts MCPHub, it sets a default of 7,200 seconds per backend request. Set the client timeout higher than both to allow time for startup.

To override these defaults, set values from 1 to 2,147,483,647 in whole milliseconds in the starter's environment. `MCPHUB_STDIO_REPLY_TIMEOUT_MS` applies to each new starter. `DEFAULT_REQUEST_TIMEOUT` takes effect when the shared hub next starts. An integration's `options.timeout` overrides the hub default. Idle shutdown and the starter's 120-second catalog timeout are separate.

## Use

- `get_tools({})` lists enabled integration prefixes and descriptions from the local profile.
- `get_tools({"prefix":"echo"})` lists tool names and descriptions. Use `get_tools({"prefix":["echo","notes"]})` for several integrations.
- `get_tools({"tools":["echo.repeat","notes.search"]})` returns the selected definitions with input schemas in request order. Use a one-element array for a single tool.
- `call({"tool":"echo.repeat","arguments":{"text":"hello"}})` runs the selected tool. Replace `echo.repeat` with a name returned by `get_tools`. For recognized argument errors, the starter includes the cached input schema if available.
- `add_integration`, `get_integration` and `edit_integration` use the MCPHub server API.
- `reload_integration` reconnects a selected integration and refreshes its catalog. `delete_integration` removes its registration. Both accept the integration name in `server`.
- To restart MCPHub on Windows, use `reload_integration({"all":true})` without `server`, run `mcphub-stdio.exe --restart-hub`, or press `R` then `Y` in the HTTP dashboard. This interrupts active MCP calls across the profile. The launcher clears tool catalogs and starts MCPHub through `npx` using `@latest`. The HTTP listener stays up and on-demand integrations start on next use.

Changing only `options.timeout` or `options.maxTotalTimeout` preserves the cached catalog. When a refresh takes more than 300 ms, it can return that snapshot as `catalogSource: last_known` and update it when MCPHub replies. Tool calls use the live hub. On first use, fetching an uncached catalog waits for the hub. Startup may also prompt MCPHub to populate its own missing backend catalogs.

The default profile is `%LOCALAPPDATA%\MCPHubSTDIO`, with preferred internal MCPHub port `31321`. When starting MCPHub, the launcher selects a free fallback if necessary and records the selected port in `hub-port.json`. A running hub keeps its port until it exits. The profile contains `mcp_settings.json`, the catalog cache, and `hub.log`. For a separate instance, pass both `--profile-dir` and a free `--port`. The hub stays up when a client closes its stdio connection. Its logs can include backend diagnostics, and its profile holds the local hub credentials.

Register a trusted server with `add_integration({"server":"echo","config":{"type":"stdio","command":"node","args":["C:/tools/echo.mjs"],"startOnDemand":true}})`. The launcher verifies enabled servers and returns the live tool count. Use `get_integration({"server":"echo"})` to read the status and configuration, then pass the complete native configuration to `edit_integration`. Keep MCPHub's `hiddenValues` for unchanged secrets. Clients can run commands and access sensitive settings. Only connect trusted clients.

The startup summary and integration lists rank frequently used integrations first. Each integration ranks its own tools independently. Only successful backend calls earn points. Scores shrink proportionally at a size-dependent threshold and are saved to `usage.json` every minute when changed and on normal exit. Explicit tool selections keep the order you request.

## Diagnostics

Call `logs({})` for the profile's log folder and the 10 latest events across launcher processes. Use `logs({"hours":24,"limit":100})` for the last day. Filter by exact integration with `logs({"prefix":"echo"})` or by command with `logs({"tool":"echo.echo"})`. The launcher searches summary files in the profile log folder and its subfolders. Pass `nextBefore` as `before` with the same time range to read older events.

By default, each launcher writes JSONL summaries and full traces under `%TEMP%\mcphub-stdio\logs\<profile hash>`. Traces include environment variables and MCP messages and may contain private data or secrets despite field masking. Set `MCPHUB_STDIO_LOG=summary` to record only summaries or `MCPHUB_STDIO_LOG=off` to disable recording. Delete traces after troubleshooting.

## Build

```powershell
cargo build --release --locked
node --test tests/stdio.test.mjs
```

Set `HUB_TEST_LIVE=1` to also test the real MCPHub npm package and a fixture stdio backend. GitHub Actions publishes the tested Windows EXE as a release asset after a successful push to `main`.
