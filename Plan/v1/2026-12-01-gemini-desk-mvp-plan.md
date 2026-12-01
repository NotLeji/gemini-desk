# `gemini-desk` MVP Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use `superpowers:subagent-driven-development` (recommended) or `superpowers:executing-plans` to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.
>
> **Important:** Read `AGENTS.md` (and any local gitignored workflow overrides) before executing any task. Verify every task through `.github/workflows/ci.yml`.

**Goal:** Build the `gemini-desk` MVP — a Linux-first Tauri v2 desktop app wrapping Google Gemini Web (`gemini.google.com`) behind a Claude Code Desktop / Codex / Antigravity-inspired coding UI, powered by a pure Rust local MCP `2025-11-25` Custom Connector server exposing 1 unified tool (`gemini_desk`).

**Architecture:** Tauri v2 hosts two WebViews: the main React/TypeScript/Tailwind UI (`windows: ["main"]`) and an isolated per-account hidden `gemini.google.com` WebView (`windows: ["gemini-*"]`) bridged via a restricted single-command remote capability (`bridge_emit`) and `webview.eval()` (Approach A), with Rust `on_navigation`/`on_page_load` hooks detecting Google auth redirects. Inside the same Rust process, an Axum HTTP server (`127.0.0.1:7676`) serves OAuth 2.1 + `/mcp` Streamable HTTP over `tailscale funnel` or `cloudflared`, executes the unified `gemini_desk` tool (files, `portable-pty`, skills/`AGENTS.md`, external MCP aggregator, `batch_json`), and streams live tool/diff/PTY events to the desktop HUD.

**Tech Stack:** Rust (Tauri v2, `tauri-build` v2, Axum 0.8, Tokio, `rusqlite` bundled behind `Arc<Mutex<_>>` WAL, `portable-pty`, `nix`, `similar`, `ignore`, `regex`, `async-trait`, `reqwest`, `sha2`, `subtle`, `base64`, `rand`, `uuid`, `thiserror`), React 19, TypeScript (strict), Zustand, Vite, Tailwind CSS, GitHub Actions (`tauri-apps/tauri-action`).

**Spec:** [docs/superpowers/specs/2026-12-01-gemini-desk-mvp-design.md](../docs/superpowers/specs/2026-12-01-gemini-desk-mvp-design.md)

## Global Constraints

- Working repository/app name: `gemini-desk` (MIT license, public GitHub repo).
- Target OS (MVP): Linux (`AppImage` + `.deb`) built in GitHub Actions.
- Backend runtime: Pure Rust inside Tauri v2 (zero Node.js runtime dependency in production).
- WebView bridge: Approach A — `capabilities/default.json` scoped strictly to `"windows": ["main"]`; `capabilities/gemini-remote.json` scoped strictly to `"windows": ["gemini-*"]` and `https://gemini.google.com/*` permitting ONLY `bridge_emit` (registered via `tauri_build::AppManifest`); DOM selectors externalized in `~/.config/gemini-desk/selectors.json`; on-demand visible WebView toggle for login/CAPTCHA/fallback.
- MCP protocol: `2025-11-25` Streamable HTTP (`/mcp`), OAuth 2.1 + PKCE (`S256`) + RFC 9728 (both `/.well-known/oauth-protected-resource` and `/.well-known/oauth-protected-resource/mcp`) + RFC 8414 + RFC 7591 + 300-second refresh-token rotation grace window, 45-second smart hold on non-daemon shell calls.
- Single tool surface: Expose ONLY `gemini_desk` in `tools/list`, passed through `sanitize_gemini_schema()`.
- UI Design Gate: Task 9 MUST produce visual mockups via `figcraft` MCP (referencing **Claude Code Desktop**, **Codex**, and **Antigravity**) and receive explicit user approval before Task 10 begins.
- Strict code rules: Follow `AGENTS.md` (zero `unwrap()`/`expect()` in prod, zero `unsafe`, zero `any`, `cargo clippy --all-targets -- -D warnings`, `pnpm typecheck`).

## Review Focus

1. **Concurrent Gemini Task subagent refresh-token race** — Two parallel subagents exchanging the same refresh token within 300s must both succeed instead of triggering `401`, without persisting plaintext tokens to SQLite (pinned in Task 3 `test_refresh_token_300s_grace_window`).
2. **Symlink, `..`, and non-existent target path traversal escape** — `WorkspaceGuard::resolve` must reject `../secret`, `../new_escape.txt`, and symlinks escaping the active workspace when `unrestricted_access == false`, while permitting new files inside the workspace (pinned in Task 5 `test_workspace_guard_blocks_traversal_and_symlink_escape`).
3. **Gemini Web strict JSON Schema rejection** — Any schema containing `$schema`, `additionalProperties`, `$defs`, `definitions`, `propertyNames`, `$id`, `const`, uppercase types, or out-of-range 32-bit int bounds (`< i32::MIN` or `> i32::MAX`) must be sanitized cleanly (pinned in Task 4 `test_sanitize_gemini_schema_strips_forbidden_keywords`).
4. **Stale `Mcp-Session-Id` after local app restart** — Requests carrying a session ID created before restart must transparently re-hydrate a session instead of returning `404` (pinned in Task 4 `test_soft_session_rehydrates_unknown_id`).
5. **Unhandled Gemini Web auth redirect / CAPTCHA state** — Redirects to `accounts.google.com` cannot call `bridge_emit` (blocked by remote ACL); Rust `on_navigation`/`on_page_load` must detect them via `classify_url_state` and emit `bridge:needs_attention` immediately rather than hanging (pinned in Task 8 `test_bridge_emits_needs_attention_on_auth_redirect`).

---

## File Structure

```text
.github/workflows/
  ci.yml                           # Push/PR: pnpm typecheck, build, cargo fmt, clippy, cargo test
  release.yml                      # Tag v* (GitHub Release) / workflow_dispatch (upload-artifact)
LICENSE                            # MIT license
package.json                       # React 19, Zustand, Vite, Tailwind, TS, @tauri-apps/api
tsconfig.json                      # Strict TypeScript config
vite.config.ts                     # Vite + React + Tailwind
src-tauri/
  Cargo.toml                       # Tauri v2 + build-deps + Axum + rusqlite + portable-pty + nix
  build.rs                         # tauri_build::try_build with AppManifest for bridge_emit
  tauri.conf.json                  # App metadata, Linux bundle targets, icon paths
  icons/                           # Valid placeholder RGBA PNG icons (32x32, 128x128, icon.png)
  capabilities/
    default.json                   # Main window capabilities (scoped strictly to windows: ["main"])
    gemini-remote.json             # Remote capability: ONLY allow-bridge-emit for gemini.google.com/*
  src/
    main.rs                        # Tauri bootstrap, state wiring, IPC commands, RunEvent::Exit cleanup
    error.rs                       # AppError (thiserror) -> serializable IPC/HTTP errors
    config.rs                      # Paths, settings.json, auth.json (0600 Owner Password), accounts.json
    db.rs                          # Clone+Send+Sync StateDb (Arc<Mutex<Connection>> WAL + busy_timeout)
    mcp_server/
      mod.rs                       # Axum router: /mcp (POST/GET/DELETE), /.well-known/*, /oauth/*
      oauth.rs                     # OAuthService: OAuth 2.1 + PKCE + DCR + Owner Password HTML + 300s grace
      schema.rs                    # sanitize_gemini_schema() + gemini_desk tool definition
      session.rs                   # Soft Mcp-Session-Id router + per-session notice queues
    tools/
      mod.rs                       # UnifiedToolDispatcher + McpAggregatorClient trait + batch_json
      guard.rs                     # WorkspaceGuard canonical + non-existent path & symlink checker
      files.rs                     # read_file, write_file, edit_file (LCS diff), list_dir, search_text
      pty.rs                       # portable-pty 80x24 runner (spawn_blocking), 45s hold, nix killpg
      skills.rs                    # AGENTS.md, GEMINI.md, local SKILL.md scanner & reader
    aggregator/
      mod.rs                       # ~/.config/gemini-desk/mcp.json loader, stdio/http McpAggregatorClient
    tunnel/
      mod.rs                       # tailscale funnel & cloudflared CLI lifecycle manager
    bridge/
      mod.rs                       # Per-account WebView manager, on_navigation auth hook, bridge_emit, eval()
      bridge.js                    # Injected MutationObserver + permission card & prompt controller
      selectors.json               # Default externalized Gemini Web DOM selectors
src/
  main.tsx                         # React entry
  App.tsx                          # Top-level layout & drawer routing
  index.css                        # Tailwind entry + design tokens from Figcraft
  lib/
    ipc.ts                         # Typed Tauri invoke/listen wrappers (sole @tauri-apps/api boundary)
  stores/
    appStore.ts                    # Zustand store for accounts, chat, HUD, MCPs, tunnel, settings
  components/
    Sidebar.tsx                    # Workspaces, conversations, multi-account switcher, status pills
    ChatPane.tsx                   # Chat stream, model selector, prompt input, inline tool cards
    PermissionCard.tsx             # Native Allow / Always Allow / Deny card bridged to Gemini Web
    CodingHud.tsx                  # Live tool timeline, streaming PTY output, unified file diffs
    McpDrawer.tsx                  # External MCP aggregator config, toggles, connect & tool list
    TunnelWizard.tsx               # Tailscale/Cloudflare controls + 1-click Gemini Connector setup
```

---

### Task 1: Project Scaffold, Tauri v2 Capabilities & GitHub Actions CI/Release

**Files:**
- Create: `LICENSE`
- Create: `package.json`, `tsconfig.json`, `vite.config.ts`, `index.html`, `src/main.tsx`, `src/App.tsx`, `src/index.css`
- Create: `src-tauri/Cargo.toml`, `src-tauri/build.rs`, `src-tauri/tauri.conf.json`, `src-tauri/src/main.rs`
- Create: `src-tauri/icons/32x32.png`, `src-tauri/icons/128x128.png`, `src-tauri/icons/icon.png` (valid RGBA PNG placeholders so `tauri::generate_context!()` compiles cleanly)
- Create: `src-tauri/capabilities/default.json`, `src-tauri/capabilities/gemini-remote.json`
- Create: `.github/workflows/ci.yml`, `.github/workflows/release.yml`

**Interfaces:**
- Produces: Compiling Tauri v2 + React/TS/Tailwind/Zustand skeleton, `build.rs` `AppManifest` registering `bridge_emit` (`allow-bridge-emit`), `default.json` locked to `["main"]`, `gemini-remote.json` locked to `["gemini-*"]` + `https://gemini.google.com/*`, and automated Linux CI + release workflows.

- [ ] **Step 1: Initialize git repository and add MIT `LICENSE`**

```bash
git init -b main
```
Ensure `.gitignore` already excludes `private.md`, `target/`, `node_modules/`, `dist/`.

- [ ] **Step 2: Create frontend scaffold (`package.json`, `tsconfig.json`, `vite.config.ts`, `index.html`, `src/main.tsx`, `src/App.tsx`, `src/index.css`)**

`package.json` includes `react`, `react-dom`, `zustand`, `@tauri-apps/api`, `lucide-react`, `tailwindcss`, `@tailwindcss/vite`, `typescript`, `vite`, with scripts:
- `"dev": "vite"`
- `"typecheck": "tsc --noEmit"`
- `"build": "tsc --noEmit && vite build"`

- [ ] **Step 3: Create `src-tauri/Cargo.toml`, `src-tauri/build.rs`, `src-tauri/tauri.conf.json`, placeholder RGBA PNGs in `src-tauri/icons/`, and minimal `src-tauri/src/main.rs`**

`[dependencies]` in `Cargo.toml`:
`tauri = "2"`, `serde = { version = "1", features = ["derive"] }`, `serde_json = "1"`, `tokio = { version = "1", features = ["full"] }`, `axum = "0.8"`, `rusqlite = { version = "0.32", features = ["bundled"] }`, `portable-pty = "0.8"`, `nix = { version = "0.29", features = ["signal"] }`, `similar = "2"`, `ignore = "0.4"`, `regex = "1"`, `async-trait = "0.1"`, `reqwest = { version = "0.12", features = ["json", "rustls-tls"], default-features = false }`, `sha2 = "0.10"`, `subtle = "2"`, `base64 = "0.22"`, `rand = "0.8"`, `uuid = { version = "1", features = ["v4"] }`, `thiserror = "2"`, `dirs = "6"`, `tracing = "0.1"`, `tracing-subscriber = "0.3"`.

`[build-dependencies]` in `Cargo.toml`:
`tauri-build = { version = "2", features = [] }`

`src-tauri/build.rs`:
```rust
fn main() {
    let manifest = tauri_build::AppManifest::new().commands(&["bridge_emit"]);
    let attrs = tauri_build::Attributes::new().app_manifest(manifest);
    if let Err(err) = tauri_build::try_build(attrs) {
        panic!("failed to run tauri-build: {err}");
    }
}
```

- [ ] **Step 4: Create `src-tauri/capabilities/default.json` and `src-tauri/capabilities/gemini-remote.json`**

`src-tauri/capabilities/default.json` MUST scope `"windows": ["main"]` ONLY (never `"*"`).

`src-tauri/capabilities/gemini-remote.json`:
```json
{
  "$schema": "../gen/schemas/desktop-schema.json",
  "identifier": "gemini-remote",
  "description": "Allow only bridge_emit from gemini.google.com WebViews",
  "windows": ["gemini-*"],
  "remote": {
    "urls": ["https://gemini.google.com/*"]
  },
  "permissions": ["allow-bridge-emit"]
}
```

- [ ] **Step 5: Create `.github/workflows/ci.yml` and `.github/workflows/release.yml`**

`ci.yml` installs Linux WebKitGTK deps (`libwebkit2gtk-4.1-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`, `libssl-dev`, `libxdo-dev`, `patchelf`), Node 22 + pnpm, Rust stable, and runs:
1. `pnpm install && pnpm typecheck && pnpm build` (no `--frozen-lockfile` until `pnpm-lock.yaml` is committed)
2. `cargo fmt --manifest-path src-tauri/Cargo.toml --check`
3. `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`
4. `cargo test --manifest-path src-tauri/Cargo.toml`

`release.yml` runs on `v*` tags (using `tauri-apps/tauri-action@v0` to publish a GitHub Release with `.AppImage` + `.deb`) AND supports `workflow_dispatch` (uploading `src-tauri/target/release/bundle/**/*.{AppImage,deb}` via `actions/upload-artifact@v4` without requiring a git tag).

- [ ] **Step 6: Commit and verify via GitHub Actions**

```bash
git status --short # verify private.md is NOT listed
git add .gitignore LICENSE AGENTS.md docs/ Plan/ package.json tsconfig.json vite.config.ts index.html src/ src-tauri/ .github/
git commit -m "chore: scaffold Tauri v2 app, remote capability, and Linux CI/release workflows"
```
Push to GitHub and verify `ci.yml` passes green.

---

### Task 2: Core Error Types, Config Paths & Thread-Safe SQLite State Store

**Files:**
- Create: `src-tauri/src/error.rs`
- Create: `src-tauri/src/config.rs`
- Create: `src-tauri/src/db.rs`
- Modify: `src-tauri/src/main.rs` (declare modules)

**Interfaces:**
- Produces:
  - `AppError` enum (`Io`, `Db`, `Auth`, `WorkspaceDenied`, `InvalidInput`, `Tunnel`, `Bridge`, `Mcp`) implementing `serde::Serialize` and `axum::response::IntoResponse`.
  - `AppConfig` (`port: u16`, `active_workspace: Option<PathBuf>`, `unrestricted_access: bool`, `auto_approve_connector: bool`, `tunnel_mode: TunnelMode`, `public_url: Option<String>`), `AuthConfig` (`owner_password: String` created atomically with `OpenOptionsExt::mode(0o600)` on Unix at `~/.config/gemini-desk/auth.json`), `AccountProfile` (`id: String`, `label: String`, `data_dir: PathBuf`).
  - `StateDb` (`#[derive(Clone)]` wrapping `Arc<std::sync::Mutex<rusqlite::Connection>>` so it is `Clone + Send + Sync` across Axum handlers and tool dispatchers; enables WAL mode + `busy_timeout(5000ms)`; drops lock before returning). Tables: `oauth_clients`, `oauth_codes`, `oauth_tokens` (`token_hash`, `refresh_hash`, `prev_refresh_hash`, `prev_refresh_expires_at`), and `tool_audit_log`.

- [ ] **Step 1: Write failing unit tests in `src-tauri/src/config.rs` and `src-tauri/src/db.rs`**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_owner_password_generated_and_persisted() {
        let dir = std::env::temp_dir().join(format!("gd-cfg-{}", uuid::Uuid::new_v4()));
        let auth = AuthConfig::load_or_create(&dir.join("auth.json")).expect("create auth");
        assert!(auth.owner_password.len() >= 24);
        let auth2 = AuthConfig::load_or_create(&dir.join("auth.json")).expect("reload auth");
        assert_eq!(auth.owner_password, auth2.owner_password);
    }

    #[test]
    fn test_db_migrations_and_audit_log_roundtrip() {
        let db = StateDb::open_in_memory().expect("open db");
        db.log_tool_call("sess-1", "read_file", "{\"path\":\"a.txt\"}", "ok", 12)
            .expect("insert audit");
        let rows = db.recent_audit_logs(10).expect("query audit");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].action, "read_file");
    }
}
```

- [ ] **Step 2: Implement `error.rs`, `config.rs`, and `db.rs` with zero `unwrap()` in prod**
- [ ] **Step 3: Commit and verify via GitHub Actions `ci.yml`**

```bash
git add src-tauri/src/error.rs src-tauri/src/config.rs src-tauri/src/db.rs src-tauri/src/main.rs
git commit -m "feat: add AppError, config/auth persistence, and thread-safe SQLite state store"
```

---

### Task 3: `OAuthService` — OAuth 2.1 + PKCE + DCR + 300s Refresh Grace

**Files:**
- Create: `src-tauri/src/mcp_server/oauth.rs`
- Modify: `src-tauri/src/db.rs` (add OAuth CRUD methods)

**Interfaces:**
- Consumes: `StateDb`, `AuthConfig`, `Arc<RwLock<AppConfig>>` (reads live `public_url`, falling back to `X-Forwarded-Proto`/`Host` headers)
- Produces:
  - `OAuthService` + Axum routes:
    - `GET /.well-known/oauth-protected-resource` AND `GET /.well-known/oauth-protected-resource/mcp` (RFC 9728 §3.1)
    - `GET /.well-known/oauth-authorization-server` (RFC 8414)
    - `POST /oauth/register` (RFC 7591 Dynamic Client Registration)
    - `GET /oauth/authorize` & `POST /oauth/authorize` (Owner Password HTML approval form with constant-time comparison via `subtle::ConstantTimeEq`, `Cache-Control: no-store`, `X-Frame-Options: DENY`, PKCE `S256` code issuance)
    - `POST /oauth/token` (`application/x-www-form-urlencoded`, supporting `authorization_code` + `refresh_token`, both `none` public PKCE and `client_secret_post`, with 300s refresh-token rotation grace backed by an **in-memory-only** 300s TTL cache keyed by `prev_refresh_hash` while SQLite stores only SHA-256 hashes)
  - `OAuthService::verify_bearer(&self, auth_header: Option<&str>) -> Result<String, AppError>`

- [ ] **Step 1: Write failing unit tests in `src-tauri/src/mcp_server/oauth.rs` (including Review Focus #1)**

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pkce_s256_verification() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let challenge = compute_s256_challenge(verifier);
        assert!(verify_pkce_s256(verifier, &challenge));
        assert!(!verify_pkce_s256("wrong-verifier", &challenge));
    }

    #[test]
    fn test_refresh_token_300s_grace_window() {
        let db = StateDb::open_in_memory().expect("db");
        let cfg = Arc::new(std::sync::RwLock::new(AppConfig::with_public_url("https://example.ts.net")));
        let oauth = OAuthService::new(db, "owner-secret".into(), cfg);
        let client_id = oauth
            .register_client("Gemini", vec!["https://gemini.google.com/callback".into()])
            .expect("dcr");
        let pair1 = oauth.issue_tokens_for_test(&client_id).expect("pair1");
        // First subagent rotates refresh_token
        let pair2 = oauth
            .exchange_refresh_token(&client_id, &pair1.refresh_token, 1_000)
            .expect("rotate 1");
        // Second parallel subagent submits old refresh_token 10s later (within 300s in-memory grace cache)
        let pair3 = oauth
            .exchange_refresh_token(&client_id, &pair1.refresh_token, 1_010)
            .expect("grace hit");
        assert_eq!(pair3.access_token, pair2.access_token);
        assert!(oauth.verify_bearer(Some(&format!("Bearer {}", pair3.access_token))).is_ok());
        // After 301s grace expires, old refresh token must fail
        let expired = oauth.exchange_refresh_token(&client_id, &pair1.refresh_token, 1_301);
        assert!(expired.is_err());
    }
}
```

- [ ] **Step 2: Implement `oauth.rs`**
- [ ] **Step 3: Commit and verify via GitHub Actions `ci.yml`**

```bash
git add src-tauri/src/mcp_server/oauth.rs src-tauri/src/db.rs
git commit -m "feat: implement OAuthService with PKCE, DCR, RFC 9728, and 300s refresh grace"
```

---

### Task 4: Gemini Schema Sanitizer, Soft `Mcp-Session-Id` Router & `/mcp` Streamable HTTP

**Files:**
- Create: `src-tauri/src/mcp_server/schema.rs`
- Create: `src-tauri/src/mcp_server/session.rs`
- Create: `src-tauri/src/mcp_server/mod.rs`

**Interfaces:**
- Consumes: `OAuthService`, `Arc<RwLock<AppConfig>>`, `Arc<dyn McpToolBackend>`
- Produces:
  - `#[async_trait] pub trait McpToolBackend: Send + Sync { async fn build_instructions(&self) -> String; async fn call_tool(&self, session_id: &str, name: &str, args: serde_json::Value) -> Result<serde_json::Value, AppError>; }`
  - `sanitize_gemini_schema(value: serde_json::Value) -> serde_json::Value` (strips `$schema`, `additionalProperties`, `$defs`, `definitions`, `propertyNames`, `$id`, converts `const` to single-element `enum`, lowercases uppercase types, clamps `minimum`/`maximum` to `[i32::MIN, i32::MAX]`)
  - `gemini_desk_tool_definition() -> serde_json::Value`
  - `SessionManager::get_or_rehydrate(&self, header_id: Option<&str>) -> SessionHandle`
  - `build_router(state: Arc<McpServerState>) -> axum::Router` serving `POST /mcp`, `GET /mcp`, `DELETE /mcp`, plus OAuth routes.

- [ ] **Step 1: Write failing tests in `schema.rs` and `session.rs` (including Review Focus #3 and #4)**

```rust
#[test]
fn test_sanitize_gemini_schema_strips_forbidden_keywords() {
    let raw = serde_json::json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": "urn:test",
        "type": "OBJECT",
        "additionalProperties": false,
        "$defs": { "x": {} },
        "definitions": { "y": {} },
        "propertyNames": { "type": "string" },
        "properties": {
            "count": { "type": "INTEGER", "minimum": -9_999_999_999_i64, "maximum": 9_999_999_999_i64 },
            "mode": { "type": "STRING", "const": "fast" }
        }
    });
    let clean = sanitize_gemini_schema(raw);
    for forbidden in ["$schema", "$id", "additionalProperties", "$defs", "definitions", "propertyNames"] {
        assert!(clean.get(forbidden).is_none(), "expected {forbidden} stripped");
    }
    assert_eq!(clean["type"], "object");
    assert_eq!(clean["properties"]["count"]["type"], "integer");
    assert_eq!(clean["properties"]["count"]["minimum"], i32::MIN as i64);
    assert_eq!(clean["properties"]["count"]["maximum"], i32::MAX as i64);
    assert!(clean["properties"]["mode"].get("const").is_none());
    assert_eq!(clean["properties"]["mode"]["enum"], serde_json::json!(["fast"]));
}

#[test]
fn test_soft_session_rehydrates_unknown_id() {
    let mgr = SessionManager::new();
    let s = mgr.get_or_rehydrate(Some("stale-session-from-before-restart"));
    assert_eq!(s.id, "stale-session-from-before-restart");
    assert!(mgr.exists("stale-session-from-before-restart"));
}
```

- [ ] **Step 2: Implement `schema.rs`, `session.rs`, and `mcp_server/mod.rs`**
  - Handle JSON-RPC `initialize` (protocol `2025-11-25`, `Mcp-Session-Id` header, dynamic `instructions` from `backend.build_instructions()`), `notifications/initialized` (`202 Accepted`), `tools/list` (returns ONLY sanitized `gemini_desk`), `tools/call`, and `ping`.
  - Enforce Bearer token check via `OAuthService::verify_bearer`, returning `401` with `WWW-Authenticate: Bearer resource_metadata="<live_public_url>/.well-known/oauth-protected-resource/mcp"`.

- [ ] **Step 3: Commit and verify via GitHub Actions `ci.yml`**

```bash
git add src-tauri/src/mcp_server/
git commit -m "feat: add Gemini schema sanitizer, soft session router, and /mcp Streamable HTTP server"
```

---

### Task 5: Workspace Path Guard, File Tools & Unified LCS Diffs

**Files:**
- Create: `src-tauri/src/tools/guard.rs`
- Create: `src-tauri/src/tools/files.rs`

**Interfaces:**
- Consumes: `AppError`
- Produces:
  - `WorkspaceGuard::new(root: PathBuf, unrestricted: bool)` and `WorkspaceGuard::resolve(&self, raw_path: &str) -> Result<PathBuf, AppError>` (walks up to nearest existing ancestor, canonicalizes it, verifies `starts_with(&canonical_root)`, appends remaining components while rejecting `ParentDir`/`RootDir`/`Prefix` so new files inside workspace succeed while `../new_escape.txt` fails).
  - `read_file_tool`, `write_file_tool`, `edit_file_tool` (EOL-normalized + unified LCS diff via `similar`), `list_dir_tool`, `search_text_tool` (literal + `regex`, respects `.gitignore` via `ignore`).

- [ ] **Step 1: Write failing tests in `guard.rs` and `files.rs` (including Review Focus #2)**

```rust
#[test]
fn test_workspace_guard_blocks_traversal_and_symlink_escape() {
    let base = std::env::temp_dir().join(format!("gd-ws-{}", uuid::Uuid::new_v4()));
    let ws = base.join("project");
    let outside = base.join("outside.txt");
    std::fs::create_dir_all(&ws).expect("mkdir");
    std::fs::write(&outside, "secret").expect("write outside");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, ws.join("escape_link")).expect("symlink");

    let guard = WorkspaceGuard::new(ws.clone(), false);
    assert!(guard.resolve("../outside.txt").is_err());
    assert!(guard.resolve("../new_escape.txt").is_err());
    #[cfg(unix)]
    assert!(guard.resolve("escape_link").is_err());
    assert!(guard.resolve("nested/new_file.rs").is_ok());

    let unrestricted = WorkspaceGuard::new(ws, true);
    assert!(unrestricted.resolve("../outside.txt").is_ok());
}

#[test]
fn test_edit_file_returns_unified_diff() {
    let ws = std::env::temp_dir().join(format!("gd-edit-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&ws).expect("mkdir");
    let file = ws.join("hello.rs");
    std::fs::write(&file, "fn main() {\n    println!(\"old\");\n}\n").expect("write");
    let guard = WorkspaceGuard::new(ws, false);
    let res = edit_file_tool(&guard, "hello.rs", "old", "new").expect("edit");
    assert!(res.unified_diff.contains("-    println!(\"old\");"));
    assert!(res.unified_diff.contains("+    println!(\"new\");"));
}
```

- [ ] **Step 2: Implement `guard.rs` and `files.rs`**
- [ ] **Step 3: Commit and verify via GitHub Actions `ci.yml`**

```bash
git add src-tauri/src/tools/guard.rs src-tauri/src/tools/files.rs
git commit -m "feat: add workspace path guard, file tools, and unified LCS diffs"
```

---

### Task 6: `portable-pty` Runner, 45s Smart Hold, Skills Discovery & Unified `gemini_desk` Dispatcher

**Files:**
- Create: `src-tauri/src/tools/pty.rs`
- Create: `src-tauri/src/tools/skills.rs`
- Create: `src-tauri/src/tools/mod.rs`

**Interfaces:**
- Consumes: `WorkspaceGuard`, `files::*`, `StateDb` (writes `tool_audit_log`), `Arc<RwLock<AppConfig>>`, `ToolEventSink`
- Produces:
  - `#[async_trait] pub trait McpAggregatorClient: Send + Sync` (`list_servers`, `list_tools`, `call_tool`) — implemented by Task 7.
  - `PtyTaskManager` (`run_command` with 80x24 PTY reading master stream on `std::thread::spawn` / `spawn_blocking`, 45s hold for non-daemon, 10 KiB head/tail cap + spill file; `manage_task` supporting `list`, `status` with 45s hold, `send_input`, `kill` via `nix::sys::signal::killpg` with zero `unsafe`; `kill_all` for shutdown).
  - `discover_workspace_context(workspace: &Path) -> WorkspaceContext` (reads `AGENTS.md`, `GEMINI.md`, scans `~/.agents/skills`, `~/.gemini/config/skills`, `<workspace>/.agents/skills`).
  - `UnifiedToolDispatcher` implementing `McpToolBackend` (`build_instructions()` + `call_tool()` including `batch` action executing `batch_json` sequentially within a 45s budget).

- [ ] **Step 1: Write failing tests in `pty.rs`, `skills.rs`, and `tools/mod.rs`**

```rust
#[tokio::test]
async fn test_pty_short_command_completes_within_hold() {
    let ws = std::env::temp_dir().join(format!("gd-pty-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&ws).expect("mkdir");
    let mgr = PtyTaskManager::new();
    let res = mgr
        .run_command("sess-1", "echo hello_gemini", &ws, false, Duration::from_secs(5), None)
        .await
        .expect("run");
    assert_eq!(res.status, "exited");
    assert_eq!(res.exit_code, Some(0));
    assert!(res.output.contains("hello_gemini"));
}

#[tokio::test]
async fn test_batch_action_executes_sequentially_and_stops_on_error() {
    let ws = std::env::temp_dir().join(format!("gd-batch-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&ws).expect("mkdir");
    let dispatcher = UnifiedToolDispatcher::for_test(ws);
    let batch = serde_json::json!([
        { "action": "write_file", "path": "a.txt", "content": "hi", "overwrite": true },
        { "action": "read_file", "path": "a.txt" }
    ]);
    let out = dispatcher
        .call_tool(
            "sess-1",
            "gemini_desk",
            serde_json::json!({ "action": "batch", "batch_json": batch.to_string() }),
        )
        .await
        .expect("batch");
    assert_eq!(out["steps"].as_array().expect("steps").len(), 2);
}
```

- [ ] **Step 2: Implement `pty.rs`, `skills.rs`, and `tools/mod.rs`**
- [ ] **Step 3: Commit and verify via GitHub Actions `ci.yml`**

```bash
git add src-tauri/src/tools/
git commit -m "feat: add portable-pty 45s hold runner, skills discovery, and unified gemini_desk dispatcher"
```

---

### Task 7: Built-in MCP Aggregator & Managed Tunnel CLI Wrapper

**Files:**
- Create: `src-tauri/src/aggregator/mod.rs`
- Create: `src-tauri/src/tunnel/mod.rs`

**Interfaces:**
- Consumes: `McpAggregatorClient` trait from Task 6
- Produces:
  - `McpAggregator` implementing `McpAggregatorClient` (`load(config_path)`, `save_config`, `connect_server`, `set_enabled`, `list_servers`, `list_tools`, `call_tool`, `shutdown_all`) supporting `stdio` and `http` MCP servers.
  - `TunnelManager` (`detect_binaries() -> TunnelAvailability`, `start(mode: TunnelMode, port: u16) -> Result<TunnelStatus, AppError>`, `stop()`, `status()`) supporting `TailscaleFunnel`, `CloudflareNamed { token, hostname }`, and `CloudflareQuick`.

- [ ] **Step 1: Write failing tests in `aggregator/mod.rs` and `tunnel/mod.rs`**

```rust
#[test]
fn test_parse_cloudflared_quick_tunnel_url() {
    let line = "2026-12-01T10:00:00Z INF |  https://lucky-otter-1234.trycloudflare.com  |";
    assert_eq!(
        parse_trycloudflare_url(line),
        Some("https://lucky-otter-1234.trycloudflare.com".to_string())
    );
}

#[test]
fn test_parse_mcp_json_config() {
    let raw = r#"{"mcpServers":{"demo":{"command":"echo","args":["hi"]}}}"#;
    let cfg: McpConfigFile = serde_json::from_str(raw).expect("parse");
    assert!(cfg.mcp_servers.contains_key("demo"));
}
```

- [ ] **Step 2: Implement `aggregator/mod.rs` and `tunnel/mod.rs`**
- [ ] **Step 3: Commit and verify via GitHub Actions `ci.yml`**

```bash
git add src-tauri/src/aggregator/ src-tauri/src/tunnel/
git commit -m "feat: add external MCP aggregator and Tailscale/Cloudflare tunnel manager"
```

---

### Task 8: Hidden Gemini WebView Bridge, Multi-Account Manager & Tauri IPC Wiring

**Files:**
- Create: `src-tauri/src/bridge/selectors.json`
- Create: `src-tauri/src/bridge/bridge.js`
- Create: `src-tauri/src/bridge/mod.rs`
- Modify: `src-tauri/src/main.rs` (spawn Axum server, wire all Tauri commands, event emissions, and `RunEvent::Exit` cleanup calling `aggregator.shutdown_all()`, `tunnel.stop()`, and `pty.kill_all()`)

**Interfaces:**
- Consumes: `AppConfig`, `AuthConfig`, `StateDb`, `McpServerState`, `UnifiedToolDispatcher`, `McpAggregator`, `TunnelManager`
- Produces:
  - Remote-accessible Tauri command (ONLY command exposed to `gemini.google.com/*`): `bridge_emit(event_type: String, payload_json: String)`
  - Main-window Tauri commands: `get_app_state`, `set_workspace`, `set_unrestricted_access`, `set_auto_approve_connector`, `send_prompt`, `new_chat`, `select_conversation`, `select_model`, `stop_generation`, `respond_permission`, `toggle_gemini_webview`, `open_gemini_connectors`, `list_accounts`, `add_account`, `switch_account`, `tunnel_start`, `tunnel_stop`, `mcp_list_servers`, `mcp_connect_server`, `mcp_toggle_server`, `mcp_list_tools`, `mcp_save_config`, `kill_task`
  - Tauri events emitted to main UI: `bridge:turn_delta`, `bridge:turn_complete`, `bridge:permission_prompt`, `bridge:needs_attention`, `bridge:conversations`, `hud:tool_started`, `hud:tool_stdout`, `hud:tool_diff`, `hud:tool_finished`, `tunnel:status`

- [ ] **Step 1: Create `selectors.json` (externalized Gemini Web selectors with fallbacks) and `bridge.js`**
  - `bridge.js` observes `model-response` streaming updates, `rich-textarea [contenteditable="true"]` input, `button[aria-label*="Send"]`, Custom Connector approval cards (`Allow` / `Always allow` / `Deny`), and conversation list items.
  - Exposes `window.__geminiDeskBridge = { sendPrompt, newChat, selectConversation, selectModel, clickPermissionAction, stopGeneration }`.
  - Auth/CAPTCHA URL detection runs in **Rust** via `WebviewWindowBuilder::on_navigation` / `on_page_load` calling `classify_url_state(&url)` (so redirects to `accounts.google.com` emit `bridge:needs_attention` without needing `bridge_emit` on Google's login origin).

- [ ] **Step 2: Write unit tests in `src-tauri/src/bridge/mod.rs` (including Review Focus #5)**

```rust
#[test]
fn test_bridge_emits_needs_attention_on_auth_redirect() {
    let event = classify_url_state("https://accounts.google.com/v3/signin/identifier");
    assert_eq!(event, Some(BridgeAttentionReason::GoogleSignInRequired));
    assert_eq!(classify_url_state("https://gemini.google.com/app"), None);
}
```

- [ ] **Step 3: Implement `bridge/mod.rs` (per-account `WebviewWindowBuilder::data_directory`, `initialization_script`, `on_navigation` auth detector, `eval()` dispatcher) and wire `src-tauri/src/main.rs` with `RunEvent::Exit` shutdown cleanup**
- [ ] **Step 4: Commit and verify via GitHub Actions `ci.yml`**

```bash
git add src-tauri/src/bridge/ src-tauri/src/main.rs
git commit -m "feat: add hidden Gemini WebView bridge, multi-account profiles, and Tauri IPC wiring"
```

---

### Task 9: Figcraft MCP UI Design Gate (STOP for User Approval)

> **Design References**: Combine **Claude Code Desktop** (clean chat + inline collapsible tool/diff cards + workspace selector), **Codex** (crisp execution timeline + minimal developer chrome), and **Antigravity** (compact agent progress HUD, status pills, multi-pane clarity).

**Files:**
- Create: `docs/ui/figcraft-design-notes.md` (records approved layout tokens, palette, component hierarchy, and exported preview paths)

- [ ] **Step 1: Launch/open Figcraft canvas via `figcraft` MCP and design 3 core screens**
  1. **Main Workspace View**: Left sidebar (workspace picker, conversation list, multi-account switcher, Tunnel/MCP status pills, Settings toggles for `unrestricted_access` and `auto_approve_connector`) + Center Chat Pane (model selector, streaming responses, inline collapsible tool-call cards, native Gemini Web Tool Permission Card `[Allow Once] [Always Allow] [Deny]`, `needs_attention` banner + `Show Gemini Web` button, Stop button) + Right/Bottom **Live Coding HUD** (tool timeline, streaming PTY terminal output, unified diff viewer, active task Kill button).
  2. **MCP Aggregator Drawer**: Server cards (`stdio`/`http`), live status dots, Connect button, enable/disable switches, discovered tool list preview, JSON editor.
  3. **Tunnel & 1-Click Connector Wizard**: Tailscale Funnel / Cloudflare Named / Quick Tunnel selector, live HTTPS `/mcp` URL copy box, Owner Password copy box, and 1-click "Open Gemini Connectors" button.

- [ ] **Step 2: Export screenshots/previews from Figcraft and present them to the user**
- [ ] **Step 3: HARD GATE — Wait for explicit user approval (or iterate on feedback) before starting Task 10**
- [ ] **Step 4: Commit `docs/ui/figcraft-design-notes.md`**

```bash
git add docs/ui/figcraft-design-notes.md
git commit -m "docs: record approved Figcraft UI design tokens and layout specs"
```

---

### Task 10: React Frontend — Typed IPC Client, Zustand Store, Layout Shell & Sidebar

**Files:**
- Create: `src/lib/ipc.ts`
- Create: `src/stores/appStore.ts`
- Create: `src/components/Sidebar.tsx`
- Modify: `src/index.css` (apply Figcraft design tokens)

**Interfaces:**
- Consumes: All Tauri IPC commands & events defined in Task 8
- Produces: Strongly-typed `ipc.*` functions, `useAppStore` (Zustand), and `Sidebar` component (workspace switcher, clickable conversation list calling `select_conversation`, multi-account switcher, security/auto-approve toggles, Tunnel/MCP status pills, "Show Gemini Web" toggle).

- [ ] **Step 1: Implement `src/lib/ipc.ts` (zero `any`, strict discriminated unions for bridge & HUD events)**
- [ ] **Step 2: Implement `src/stores/appStore.ts` subscribing to Tauri events once on mount**
- [ ] **Step 3: Implement `src/components/Sidebar.tsx` matching approved Figcraft design**
- [ ] **Step 4: Commit and verify `pnpm typecheck` + `pnpm build` in GitHub Actions `ci.yml`**

```bash
git add src/lib/ipc.ts src/stores/appStore.ts src/components/Sidebar.tsx src/index.css
git commit -m "feat(ui): add typed IPC client, Zustand store, and sidebar with account switcher"
```

---

### Task 11: React Frontend — Chat Stream, Native Permission Cards & Live Coding HUD

**Files:**
- Create: `src/components/PermissionCard.tsx`
- Create: `src/components/ChatPane.tsx`
- Create: `src/components/CodingHud.tsx`

**Interfaces:**
- Consumes: `useAppStore`, `ipc.sendPrompt`, `ipc.stopGeneration`, `ipc.respondPermission`, `ipc.toggleGeminiWebview`, `ipc.killTask`
- Produces:
  - `ChatPane`: Streaming Gemini responses, inline collapsible tool-call summaries, model selector, `needs_attention` banner, prompt composer with Stop button.
  - `PermissionCard`: Native `[Allow Once]`, `[Always Allow]`, `[Deny]` controls wired to `ipc.respondPermission`.
  - `CodingHud`: Live tool timeline, ANSI-clean streaming PTY log viewer, unified diff viewer (`+`/`-` line highlighting), and running background tasks with Kill controls.

- [ ] **Step 1: Implement `PermissionCard.tsx` and `ChatPane.tsx` matching approved Figcraft design**
- [ ] **Step 2: Implement `CodingHud.tsx` with tabbed Timeline / Diffs / Terminal views**
- [ ] **Step 3: Commit and verify via GitHub Actions `ci.yml`**

```bash
git add src/components/PermissionCard.tsx src/components/ChatPane.tsx src/components/CodingHud.tsx
git commit -m "feat(ui): add chat pane, Gemini tool permission cards, and live coding HUD"
```

---

### Task 12: React Frontend — MCP Aggregator Drawer, Tunnel Wizard & Release Verification

**Files:**
- Create: `src/components/McpDrawer.tsx`
- Create: `src/components/TunnelWizard.tsx`
- Modify: `src/App.tsx` (assemble full layout, keyboard shortcuts, drawers)

**Interfaces:**
- Consumes: `useAppStore`, `ipc.mcp*`, `ipc.tunnel*`, `ipc.openGeminiConnectors`
- Produces: Complete MVP desktop UI wired end-to-end.

- [ ] **Step 1: Implement `McpDrawer.tsx` (list/connect/toggle external MCP servers, inspect discovered tools, edit `~/.config/gemini-desk/mcp.json`)**
- [ ] **Step 2: Implement `TunnelWizard.tsx` (Tailscale Funnel / Cloudflare Named / Quick Tunnel controls, copy `/mcp` URL & Owner Password, 1-click "Open Gemini Connectors")**
- [ ] **Step 3: Wire `src/App.tsx` with `Sidebar`, `ChatPane`, `CodingHud`, and drawers**
- [ ] **Step 4: Commit, push, and trigger GitHub Actions `ci.yml` + `release.yml` (`workflow_dispatch`)**

```bash
git add src/components/McpDrawer.tsx src/components/TunnelWizard.tsx src/App.tsx
git commit -m "feat(ui): add MCP aggregator drawer, tunnel wizard, and complete MVP layout"
```
Verify:
1. `ci.yml` passes all checks (`pnpm typecheck`, `pnpm build`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`).
2. `release.yml` produces downloadable Linux `.AppImage` and `.deb` artifacts.
3. Manual smoke test on downloaded artifact: Google login -> tunnel start -> link Custom Connector -> click "Always allow" -> run coding prompt -> verify live HUD diffs + PTY -> switch Google account.
