# Repository Guidelines (`gemini-desk`)

## Project Overview
`gemini-desk` is an open-source Tauri v2 desktop application (Pure Rust backend + React/TypeScript/Tailwind frontend) that wraps Google Gemini Web (`gemini.google.com`) behind a desktop coding interface and hosts a local MCP `2025-11-25` Custom Connector server.

## Architecture & Module Boundaries
Keep each module focused on a single responsibility with explicit typed interfaces:
- `src-tauri/src/bridge/` — Per-account WebView lifecycle (`data_directory`), `bridge.js` injection, externalized `selectors.json`, `bridge_emit` event handling, `eval()` commands.
- `src-tauri/src/mcp_server/` — Axum HTTP server (`127.0.0.1:7676`), OAuth 2.1 (RFC 9728 / RFC 8414 / RFC 7591 + 300s refresh grace), `/mcp` Streamable HTTP, soft `Mcp-Session-Id` routing, Gemini Schema Sanitizer, 45s smart hold.
- `src-tauri/src/tools/` — Single unified `gemini_desk` tool dispatcher, workspace path guard, file operations + LCS diffs, `portable-pty` command runner + task manager, skills/`AGENTS.md` discovery, `batch_json` runner.
- `src-tauri/src/aggregator/` — External `stdio`/`http` MCP server manager (`~/.config/gemini-desk/mcp.json`) and `mcp_call` proxy.
- `src-tauri/src/tunnel/` — Managed CLI wrapper for `tailscale funnel` and `cloudflared`.
- `src/` — React + TypeScript + Tailwind UI communicating strictly through typed Tauri IPC wrappers (`src/lib/ipc.ts`).

## Strict Coding Standards

### Rust (`src-tauri/`)
- **Zero `unwrap()` / `expect()` in production paths**: Return `Result<T, AppError>` using `thiserror`. Only allow `expect()` in tests with a clear message.
- **Zero `unsafe` blocks** unless strictly unavoidable and documented with a `// SAFETY:` invariant comment.
- **Formatting & Lints**: Code must pass `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings`.
- **Security Invariants**:
  - Never expose filesystem, shell, or config IPC commands to remote origins. The `https://gemini.google.com/*` capability may ONLY permit `bridge_emit`.
  - Every file/command path in `tools/` must pass through `WorkspaceGuard::resolve()` before any I/O unless `unrestricted_access` is explicitly enabled.
  - Never log raw OAuth tokens, Owner Passwords, or authorization codes; store only SHA-256 hashes in SQLite.
  - All tool schemas returned by `tools/list` must pass through `sanitize_gemini_schema()` (no `$schema`, `additionalProperties`, `$defs`, `definitions`, `propertyNames`, `$id`, `const`, or >32-bit integers).

### TypeScript / React (`src/`)
- **Strict TypeScript**: `"strict": true`, `"noUnusedLocals": true`, `"noUnusedParameters": true`. No `any` (use `unknown` + narrowing or explicit interfaces).
- **IPC Isolation**: Components must never call `@tauri-apps/api` directly; route all invokes and event listeners through `src/lib/ipc.ts`.
- **Small Focused Components**: Keep components under ~250 lines; extract hooks (`src/hooks/`) and pure formatters (`src/lib/`) when logic grows.
- **Formatting & Typecheck**: Must pass `pnpm typecheck` (`tsc --noEmit`) and `pnpm build`.

### Testing & Commits
- Every backend subsystem (`mcp_server`, `tools`, `aggregator`, `tunnel`, `bridge`) must have deterministic unit tests covering both happy paths and security/failure modes (path traversal, OAuth refresh-token race, schema sanitizer, 45s timeout hold).
- Use Conventional Commits (`feat:`, `fix:`, `refactor:`, `test:`, `docs:`, `ci:`).
- Keep commits atomic and scoped to a single task. Never commit secrets, personal information, or build artifacts.
