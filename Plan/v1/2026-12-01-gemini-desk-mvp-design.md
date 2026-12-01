# `gemini-desk` MVP Design Specification

- **Date**: 2026-12-01
- **Working Name**: `gemini-desk` (MIT License, public GitHub repository)
- **Target Platform (MVP)**: Linux (`AppImage` + `.deb`, built via GitHub Actions)
- **Status**: Draft for Review

---

## 1. Purpose & Scope

### Goal
Wrap Google Gemini Web (`gemini.google.com`) behind a Claude Code Desktop-style Tauri v2 application that also hosts a local Custom Connector MCP server (inspired by `cunninghamcard-bit/gemini-workspace`). This allows local coding workflows using Gemini Web's separate quota instead of Antigravity limits, without keeping a browser tab open manually.

### MVP Scope (In)
1. **Desktop Shell & Hidden Gemini WebView Bridge**: Tauri v2 app (React + TypeScript + Vite + Tailwind CSS) wrapping `gemini.google.com` in an isolated hidden WebView via Approach A (restricted single-command Tauri remote capability + `eval()`), with a 1-click visible toggle window for login, connector approval, and DOM fallback.
2. **Pure Rust Local MCP Connector Server**: Embedded Axum HTTP server + SQLite (`rusqlite`) + `portable-pty`, implementing OAuth 2.1, Gemini Web schema sanitization, soft `Mcp-Session-Id` routing, 45s smart hold, and dynamic `instructions` (auto-discovering `AGENTS.md`, `GEMINI.md`, and local skills).
3. **1 Unified MCP Tool (`gemini_desk`)**: Single flat-schema dispatcher tool covering file ops, PTY shell/tasks, skills/workspace inspection, external MCP proxying, and single-round-trip sequential batching (`batch_json`).
4. **Live Coding Progress HUD**: Real-time tool-call timeline, streaming PTY command output, unified file diffs, and active background task controls.
5. **Built-in MCP Aggregator**: Attach external `stdio` and `http` MCP servers configured in `~/.config/gemini-desk/mcp.json`, managed in the UI and exposed behind `gemini_desk`.
6. **Multi-Account Switcher**: Isolated WebKitGTK `data_directory` profiles per Google account.
7. **Managed Tunnel CLI Wrapper & Connector Wizard**: Detect/start/stop `tailscale funnel` or `cloudflared` (named or quick tunnel), display public HTTPS URL and health, and guide 1-click Gemini Custom Connector registration.
8. **Pre-Implementation UI Design Gate**: Visual UI mockups created and reviewed via the `figcraft` MCP before frontend implementation begins.

### Deferred to v2 (Out of MVP)
- Dedicated Skills & `AGENTS.md`/`GEMINI.md` visual editor UI (automatic discovery and injection via MCP `instructions` and `read_skill` ARE in MVP).
- Windows and macOS GitHub Actions release targets.
- Interactive per-command shell approval prompts (MVP uses OAuth 2.1 Owner Password + workspace-scoped path guard + optional unrestricted toggle).
- Code Mode JS VM (`batch_json` handles multi-step round-trip reduction in MVP without embedding a JS runtime).

---

## 2. System Architecture

```mermaid
flowchart LR
  subgraph Desktop["gemini-desk (Tauri v2, Linux)"]
    UI["Main Window\nReact + TypeScript + Tailwind\n(Chat + Live HUD + MCP/Tunnel/Accounts)"]
    GWeb["Hidden Gemini WebView\n(Per-Account data_directory)\n+ On-Demand Show/Hide Toggle"]
    Rust["Rust Core\n- Bridge Controller\n- Tunnel Manager\n- MCP Aggregator\n- Workspace Guard"]
    Server["Axum HTTP Server (127.0.0.1:7676)\n- OAuth 2.1 + 300s Refresh Grace\n- /mcp Streamable HTTP (45s Hold)\n- SQLite Store"]
  end

  Tunnel["cloudflared / tailscale funnel"]
  GeminiCloud["Google Gemini Web Cloud\n(Main Agent + Parallel Subagents)"]
  ExtMCP["External MCP Servers\n(stdio / HTTP)"]

  UI <--> Rust
  GWeb <-- "bridge_emit / eval" --> Rust
  GWeb <--> GeminiCloud
  GeminiCloud -- "HTTPS POST /mcp" --> Tunnel --> Server
  Server <--> Rust
  Rust <--> ExtMCP
  Server -. "Live Tauri Events" .-> UI
```

### Component Boundaries
| Module | Responsibility | Depends On |
| :--- | :--- | :--- |
| `src-tauri/src/bridge/` | Manages per-account WebView lifecycle, injects `bridge.js`, loads selector JSON, handles `bridge_emit` events and `eval()` commands. | Tauri v2 WebView API |
| `src-tauri/src/mcp_server/` | Axum HTTP server: OAuth 2.1 endpoints, `/mcp` Streamable HTTP, schema sanitizer, soft session router, 45s smart hold. | `axum`, `rusqlite`, `tokio` |
| `src-tauri/src/tools/` | Implements the 1 unified `gemini_desk` tool: workspace path guard, file ops + LCS diff, `portable-pty` runner + task manager, skills/`AGENTS.md` discovery, `batch_json` executor. | `portable-pty`, `similar`, `ignore` |
| `src-tauri/src/aggregator/` | Manages external `stdio`/`http` MCP server lifecycles, tool discovery cache, and `mcp_call` proxying. | `tokio::process`, `reqwest` |
| `src-tauri/src/tunnel/` | Detects and spawns `tailscale funnel` / `cloudflared`, parses public HTTPS URL, tracks health. | `tokio::process` |
| `src/` | React + TypeScript + Tailwind UI: Chat stream, Tool Permission Cards, Live Coding HUD, Account Switcher, MCP Aggregator panel, Tunnel Wizard. | Tauri IPC (`invoke`, `listen`) |

---

## 3. Gemini Web Bridge & Native Behavior Handling

### Approach A: Restricted Tauri v2 Remote Capability + `eval()`
- The Gemini WebView loads `https://gemini.google.com/` with an `initialization_script` (`bridge.js`).
- A dedicated Tauri capability grants `https://gemini.google.com/*` access to **exactly one IPC command**: `bridge_emit(event_type, payload_json)`. Zero filesystem, shell, or app-config IPC commands are exposed to Google's origin.
- Rust drives the WebView via `webview.eval(...)` calling namespaced `window.__geminiDeskBridge.*` methods (`sendPrompt`, `newChat`, `selectConversation`, `selectModel`, `clickPermissionAction`, `stopGeneration`).
- All DOM selectors are stored in an externalized versioned JSON file (`~/.config/gemini-desk/selectors.json`, seeded from bundled defaults) so Google DOM changes can be patched without recompiling Rust.

### Handling Gemini Web Tool Access & Behaviors
1. **Tool Permission Prompts ("Allow" / "Always allow" / "Deny")**:
   - `bridge.js` watches the chat DOM via `MutationObserver` for Custom Connector approval cards.
   - When detected, `bridge.js` emits `permission_prompt` (connector name, summary text, available button labels).
   - The React chat UI renders a native **Permission Card** with matching `[Allow Once]`, `[Always Allow]`, and `[Deny]` buttons. Clicking one invokes Rust -> `eval()` -> clicks the exact DOM button in the hidden WebView.
   - **1-Tool Advantage**: Because `gemini-desk` exposes only **1 unified tool (`gemini_desk`)**, clicking **"Always allow"** once in Gemini Web authorizes all future file, shell, skill, and aggregated MCP calls without repeated per-tool popups.
   - Optional workspace setting: **Auto-approve `gemini_desk` connector prompts** (clicks "Allow" automatically when the prompt specifically matches the local `gemini-desk` connector name).
2. **Model, Mode & Connector State Sync**:
   - `bridge.js` scrapes available models (e.g., Fast / Thinking / Pro), active conversation list, streaming status, and connector indicator, syncing them to the React header/sidebar.
   - Switching models or starting a new chat in React triggers the corresponding WebView action.
3. **Unhandled States & Auth (`needs_attention`)**:
   - If the WebView navigates to `accounts.google.com`, encounters a CAPTCHA/anti-bot check, rate-limit banner, or an unrecognized blocking modal, `bridge.js` emits `needs_attention(reason)`.
   - The UI displays an inline banner and offers 1-click **"Show Gemini Web"** to pop the WebView window visible so the user resolves login/CAPTCHA directly.
4. **Multi-Account Isolation**:
   - Each account record maps to `~/.local/share/gemini-desk/profiles/<account_id>/`, passed to `WebviewWindowBuilder::data_directory(...)`.
   - Switching accounts hides the current WebView (or closes it to save RAM) and activates the selected profile's WebView.

---

## 4. Local MCP Connector Server (`gemini-workspace` Parity)

Bound to `127.0.0.1:<port>` (default `7676`).

### OAuth 2.1 & Token Store
- Implements `/.well-known/oauth-protected-resource`, `/.well-known/oauth-authorization-server`, Dynamic Client Registration (`/oauth/register`), Owner Password approval HTML page (`/oauth/authorize`), and `/oauth/token`.
- Auto-generates a strong Owner Password on first launch, stored in `~/.config/gemini-desk/auth.json` (permissions `0600`) and copyable from the Tunnel Wizard UI.
- Tokens are SHA-256 hashed in SQLite (`~/.local/share/gemini-desk/state.db`) with a **300-second refresh-token rotation grace window** so parallel Gemini Task subagents never trigger `401` token-rotation races.

### MCP Streamable HTTP (`/mcp`)
- **Soft `Mcp-Session-Id` Routing**: Issues a session ID on `initialize` (1 Gemini subagent = 1 isolated background-task and notice queue). Unknown/stale session IDs after a local restart are transparently re-hydrated instead of returning `404`.
- **Gemini Schema Sanitizer**: Strips `$schema`, `additionalProperties`, `$defs`, `const`, and >32-bit integer bounds from tool schemas before returning `tools/list`.
- **45-Second Smart Hold**: Non-daemon `run_command` and `manage_task(status)` hold the HTTP response for up to 45s (safely under Gemini Web's ~60s hard RPC timeout). Short commands finish in 1 round trip; longer commands return a `task_id` that Gemini polls via `manage_task(status)` (each poll holding up to 45s).
- **Dynamic `instructions`**: Generated on `initialize` containing:
  - Active workspace root path and security mode (`workspace-scoped` or `unrestricted`).
  - Contents (truncated safely if huge) of workspace `AGENTS.md` and/or `GEMINI.md`.
  - Discovered local skills index (`name`, `description`, `path`) scanned from `~/.agents/skills`, `~/.gemini/config/skills`, and `<workspace>/.agents/skills`.
  - Attached external MCP server names and brief summaries.
  - Concise usage reference for the `gemini_desk` actions and `batch_json` format.

---

## 5. Single Unified Tool (`gemini_desk`)

Exposed as the sole tool in `tools/list` with a flat, Gemini-safe JSON schema:

| Field | Type | Description |
| :--- | :--- | :--- |
| `action` | `string` (required) | Enum: `read_file`, `write_file`, `edit_file`, `list_dir`, `search_text`, `run_command`, `manage_task`, `read_skill`, `workspace_info`, `mcp_list_servers`, `mcp_list_tools`, `mcp_call`, `batch` |
| `path` | `string` | File or directory path (relative to active workspace or absolute). |
| `start_line` / `end_line` | `integer` | 1-based inclusive line range for `read_file` (capped at 800 lines / 46 KiB). |
| `content` | `string` | Content for `write_file`. |
| `overwrite` / `append` | `boolean` | Write mode flags for `write_file`. |
| `target` / `replacement` | `string` | Exact match & replacement for `edit_file` (EOL-normalized, returns unified diff summary). |
| `pattern` | `string` | Literal or regex query for `search_text`. |
| `command` / `cwd` | `string` | Shell command and working directory for `run_command` (runs in 80x24 `portable-pty`, inherits real `HOME`, ANSI-stripped, 10 KiB head/tail cap with spill file). |
| `is_daemon` | `boolean` | Background daemon flag for `run_command`. |
| `task_action` / `task_id` / `input` | `string` | `list` \| `status` \| `send_input` \| `kill` (process-group `SIGKILL`) for `manage_task`. |
| `skill_name` | `string` | Skill identifier for `read_skill` (returns full `SKILL.md`). |
| `server` / `tool` / `arguments_json` | `string` | Target server, tool name, and JSON arguments for `mcp_list_tools` / `mcp_call`. |
| `batch_json` | `string` | JSON array of sequential sub-action objects for `batch` (stops on first error unless `continue_on_error: true`; total wall-clock capped at 45s). |

### Security Boundary
- Every path and `cwd` is canonicalized and checked against the active workspace root by default.
- Attempts to read/write/run outside the active workspace return a clear error unless the user explicitly enables **"Unrestricted home access"** in Settings.
- Every tool call emits live Tauri events (`tool_started`, `tool_stdout`, `tool_diff`, `tool_finished`) to the React HUD and writes an audit record to SQLite.

---

## 6. Built-in MCP Aggregator

- Reads `~/.config/gemini-desk/mcp.json` (standard `{ "mcpServers": { "<name>": { "command", "args", "env" } | { "url", "headers" } } }` format).
- Supports enabling/disabling servers from the UI without restarting `gemini-desk`.
- Lazily starts `stdio` servers on first `mcp_list_tools` / `mcp_call` (or on explicit "Connect" in UI), with clean process shutdown on app exit.
- Surfaces server status (`connected`, `idle`, `error`) and recent stderr logs in the MCP panel.

---

## 7. Managed Tunnel CLI Wrapper & Connector Wizard

- Detects `tailscale` and `cloudflared` in `$PATH`.
- Three modes:
  1. **Tailscale Funnel** (recommended): runs `tailscale funnel --bg <port>` and reads the stable `https://<host>.ts.net` URL.
  2. **Cloudflare Named Tunnel**: runs `cloudflared tunnel run --token <token>` with user-configured stable hostname.
  3. **Cloudflare Quick Tunnel**: runs `cloudflared tunnel --url http://127.0.0.1:<port>` and parses the `https://*.trycloudflare.com` URL from stderr (displays a warning that Google binds OAuth connectors by hostname, so quick tunnels require re-linking if restarted).
- **1-Click Setup Wizard**: Shows live tunnel status, copies `https://<host>/mcp`, copies Owner Password, and opens `https://gemini.google.com/customize/connectors` inside the toggleable Gemini WebView.

---

## 8. UI Design & Pre-Implementation Figcraft Gate

Before implementing frontend components, the implementation plan will include a dedicated **UI Design phase using the `figcraft` MCP** to generate and review visual mockups of:
1. Main Chat + Live Coding HUD layout (including inline tool-call cards and native Gemini Web Permission Cards).
2. Sidebar (workspace picker, conversation list, multi-account switcher, status pills).
3. Settings drawers (MCP Aggregator panel + Tunnel & Connector Wizard).

Implementation of the React UI proceeds only after visual approval of the Figcraft mockups.

---

## 9. Repository Conventions & Build Workflow

- **Public Repo Files**:
  - `AGENTS.md`: Strict repository coding standards, Rust/TypeScript conventions, architecture boundaries, testing expectations, and PR/commit hygiene.
  - `LICENSE`: MIT.
  - `.gitignore`: Includes `private.md`, `target/`, `node_modules/`, `dist/`, `.env*`.
- **GitHub Actions**:
  - `.github/workflows/ci.yml`: Triggered on push/PR — runs `pnpm typecheck`, `pnpm build`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test`.
  - `.github/workflows/release.yml`: Triggered on `v*` tags or `workflow_dispatch` — builds Linux `.AppImage` and `.deb` via `tauri-apps/tauri-action` (attaching to GitHub Release on tags, or uploading workflow artifacts on `workflow_dispatch`).

---

## 10. Verification Strategy

- **Rust Unit & Integration Tests (run in GitHub Actions `ci.yml`)**:
  - OAuth 2.1 flow + 300s refresh-token rotation grace under concurrent requests.
  - Gemini Schema Sanitizer (rejects/strips forbidden JSON Schema keywords).
  - Soft `Mcp-Session-Id` routing and 45s smart hold timeout behavior.
  - `gemini_desk` dispatcher, `batch_json` execution, LCS diff output, and workspace path guard (path traversal & symlink escape tests).
  - External MCP Aggregator mock stdio server round trip.
- **Frontend Verification (run in GitHub Actions `ci.yml`)**:
  - `pnpm typecheck` and `pnpm build` (Vite bundle).
- **Manual Smoke Test (on downloaded GitHub Actions `.AppImage`/`.deb`)**:
  - Login to Gemini Web via visible toggle -> start Tailscale/Cloudflare tunnel -> link Custom Connector -> click "Always allow" via native Permission Card -> run a coding prompt and verify live HUD diffs + PTY output -> switch to a second Google account profile.
