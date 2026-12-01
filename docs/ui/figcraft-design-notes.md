# `gemini-desk` UI Design Notes (Awwwards + T3 Code + Claude Code Desktop)

See root [DESIGN.md](../../DESIGN.md) for the full Phase 0-2 brief, concept exploration ("The Airlock Ledger"), palette roles, typography, and motion system.

## Exported Previews (Pass 3)
- [screen-1-workspace.png](screen-1-workspace.png) : Active Airlock Workspace (256px rail, `[Show Gemini Web]` + `[● Inspector]` header, Claude-style inline expanded diff + permission card with high-contrast crimson `[Deny]`/`[Kill task]`, active `[■ Stop]`, 4-tab Inspector `Timeline | Diffs | Terminal | Audit`, and compact `52x24` PTY output)
- [screen-2-new-thread.png](screen-2-new-thread.png) : New Thread Empty State (T3 Code obsidian void, matching 3-thread sidebar, centered hero + live Airlock bridge strip, centered rounded composer with circular `↑` send button, starter chips, and pinned bottom workspace bar)
- [screen-3-mcp-drawer.png](screen-3-mcp-drawer.png) : MCP Aggregator Slide-Over Drawer (live `#050506BF` dimmed workspace scrim, 3 synced `mcp.json` rows with amber `enabled (idle)` indicator for `context7` and `crashed (disabled)` clarity, 2-space monospace `mcp.json`, `[Cancel]` + `[Save & Reload]`)
- [screen-4-tunnel-wizard.png](screen-4-tunnel-wizard.png) : Tunnel & Gemini Connector Modal (live dimmed workspace scrim, numbered 3-step setup with `[Stop Tunnel]` docked in Step 1 active card, HTTPS endpoint + Owner Password controls in Step 2, clean `[Open Gemini Connectors]` in Step 3)
- [screen-5-settings.png](screen-5-settings.png) : Categorized Settings Modal (content-fitted 352px height, left category rail `Workspace & Security | Google Accounts (2) | Local MCP & Selectors`, `Browse...` + `Apply` workspace picker, consistent `Auto-approve` OFF toggle, and local MCP endpoint strip)

## Key Visual & Interaction Rules
- **Ground & Chrome**: `#050506` void canvas, `#0B0B0D` sidebar/HUD/drawer, `#131316` composer/surfaces, `#1E1E22` 1px structural hairlines (no nested card-in-card clutter or glow borders).
- **Typography**: `Instrument Sans` (UI & headings, negative tracking on hero) + `JetBrains Mono` (`tabular-nums`, paths, diffs, PTY, JSON).
- **Single Signal Accent**: `#3DF5A8` strictly for live airlock relay trace, connected server/tunnel status, and diff additions; `#EDEDED` primary CTA fill (`#050506` ink).
- **Motion Verb ("Snap like a relay")**: `160ms cubic-bezier(0.16, 1, 0.3, 1)` on transforms/opacity/borders, distinct hover elevation/fill treatment on primary targets, full `prefers-reduced-motion: reduce` fallback, visible `#3DF5A8` `focus-visible` ring.
