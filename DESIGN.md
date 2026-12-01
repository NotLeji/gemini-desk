# `gemini-desk` DESIGN.md

## Phase 0: Brief
- **Product**: `gemini-desk`, a Linux-first Tauri v2 desktop coding workbench that pairs a hidden Google Gemini Web session (`gemini.google.com`) with a local Rust MCP `2025-11-25` Custom Connector (`127.0.0.1:7676/mcp`).
- **Audience**: Linux software engineers coding locally with Gemini Web quota.
- **References**: **T3 Code** (pure obsidian calm, hairline dividers, uncluttered sidebar, centered prompt composer, four-corner status restraint) + **Claude Code Desktop** (inline collapsible tool/diff cards, crisp permission confirmation, live tool/terminal inspector).
- **Stack**: Tauri v2 + React 19 + TypeScript + Tailwind CSS v4 (CSS custom properties + CSS `@keyframes` / transitions; zero heavy WebGL or GSAP runtime needed for a native desktop tool).

## Phase 1: Concept Exploration

| Territory | Idea | Anchor | O / F / Fe / P |
| :--- | :--- | :--- | :--- |
| **A. Material (The Airlock Ledger)** | The UI is a precision **airlock** between Google's remote Gemini Web session and local workspace tools: quiet obsidian prose on the left, live verified filesystem/PTY proof on the right, bridged by a single 1px hairline that pulses only when `gemini_desk` crosses the boundary. | `gemini-desk` literally bridges an isolated remote WebView (`gemini.google.com`) and local Rust `WorkspaceGuard` + `portable-pty` over a tunnel. | **4 / 5 / 5 / 2** |
| **B. Process (Transcript & Proof)** | Every turn alternates human intent and verifiable machine evidence (diff hunks, exit codes, spill logs) inline. | Coding assistants require inspectable proof before trust. | 3 / 4 / 5 / 3 |
| **C. Formal (Four-Corner Obsidian)** | An empty pure-dark canvas where workspace, account, tunnel, and task telemetry sit quietly in the four corners until invoked. | T3 Code's negative-space discipline keeps long coding sessions fatigue-free. | 4 / 4 / 5 / 2 |

**Chosen Concept**: **A (The Airlock Ledger)**, adopting **C**'s four-corner empty-canvas calm when starting a new thread.

### Concept Card
```text
Idea:        An obsidian airlock bridging cloud Gemini Web and local Rust workspace tools across one live 1px boundary.
Metaphor:    Cleanroom airlock / precision telemetry bench.
Signature:   The 1px airlock divider pulses with a #3DF5A8 relay trace during active MCP tool calls, while inline tool rows unfold unified diffs in place or dock into the right HUD.
Emotion:     Immediate calm, sharp legibility, total control over what runs locally.
Motion verb: "Snap like a relay" (160ms cubic-bezier(0.16, 1, 0.3, 1), crisp state transitions, zero bounce).
Screenshot:  Centered T3-style composer and Claude-style inline diff/permission row against deep obsidian, flanked by a quiet 256px rail and collapsible diff/PTY inspector.
```

## Phase 2: Art Direction System

### Palette (6 Named Roles)
- `ground`: `#050506` (main reading & empty-state canvas)
- `chrome`: `#0B0B0D` (sidebar rail, top bar, inspector HUD, drawer)
- `surface`: `#131316` (composer, permission card, modals, active thread highlight `#18181C`)
- `ink`: `#F2F2F4` (primary prose & headings; `#EDEDED` primary CTA fill with `#050506` text)
- `muted`: `#94949E` (secondary metadata, timestamps, labels; >= 6.4:1 contrast on `#050506` and `#0B0B0D`)
- `line`: `#1E1E22` (1px structural hairline rules; `#2A2A30` on interactive control borders)
- `accent`: `#3DF5A8` (`signal` mint-emerald used **sparingly** for the live airlock relay pulse, connected tunnel/MCP dot, and diff additions)
- Semantic alerts only: `#FBBF24` (attention / sign-in banner) and `#F87171` (Stop / Kill / Deny / diff deletions)

### Typography
- **UI & Display (`--font-sans`)**: `'Instrument Sans', 'Plus Jakarta Sans', system-ui, sans-serif` (distinct condensed-editorial technical voice, avoiding AI-default `Inter`; negative tracking `-0.025em` on headings).
- **Code, Paths, Diffs & Telemetry (`--font-mono`)**: `'JetBrains Mono', ui-monospace, monospace` with `font-variant-numeric: tabular-nums`.
- **Scale**:
  - Empty-state hero prompt: `26px` (`1.625rem`, line-height `1.2`, tracking `-0.025em`, weight `600`)
  - Body / chat prose: `14px` (`0.875rem`, line-height `1.55`)
  - Compact UI / sidebar / controls: `12.5px` (`0.78rem`)
  - Telemetry / metadata / diffs: `11.5px` (`0.72rem`, tabular-nums)

### Grid, Rhythm & Shape
- **Rhythm**: Asymmetric 3-zone desktop workbench (`256px` quiet rail / fluid `max-w-[740px]` centered stream / `400px` toggleable right inspector). At narrow widths (`< 960px`), inspector collapses to a slide-over and sidebar toggles cleanly with zero horizontal overflow.
- **Radius Rule**: Outer window/modal containers `12px`, composer `14px`, cards/inputs `8px`, compact buttons `6px`, send action & status dots `999px` (no pill-everything bloat).
- **Motion Language**: `160ms cubic-bezier(0.16, 1, 0.3, 1)` on transforms/opacity/border-color only. Primary targets shift (`translateY(-1px)` or inner glyph nudge / fill inversion); utility links shift color only. Zero animation under `prefers-reduced-motion: reduce`.

### Genericness Test
- *Question*: Would a generic model land here? *Audit*: Initial draft used generic zinc boxes + blue pills + `Inter` + tracked uppercase headers (`ACTIVE WORKSPACE`, `LIVE CODING HUD`). Replaced with: `#050506` airlock ground, `Instrument Sans` + `JetBrains Mono`, single `#3DF5A8` signal accent tied strictly to the live bridge boundary, T3 Code uncluttered empty-state hero + circular send composer, and Claude Code inline expandable tool/permission sheets.

### Composition Wireframes
```text
[Sidebar 256px] | [Center Stream / Empty Hero]              | [Collapsible HUD 400px]
gemini-desk     | Gemini Tauri / Thread    Web · Inspector | Timeline | Diffs | Terminal | Audit · Kill
Search  + New   |                                          | --------------------------------------
> Thread A      |   (Empty: "What should we build in X?")  | ✓ read_file oauth.rs 6ms
  Thread B      |   (Active: User -> Tool Diff -> Perm)    | ✓ edit_file oauth.rs 12ms
                |                                          | ● run_command cargo test running
----------------|   [ Composer: Ask anything...  Model ↑ ] | [ 80x24 PTY Output      ]
Tasks  1 run    |   ~/Main/Gemini Tauri  Workspace · mcp   |
Set · Tun · MCP |                                          |

### Categorized Modals & Overlays (`#050506BF` Dimmed Airlock Scrim)
- **Settings (`740x520`)**: Left category rail (`Workspace & Security`, `Google Accounts (N)`, `Local MCP & Selectors`) paired with a clean right form pane (`Browse...` + `Apply`, pill toggle switches, and local MCP URL copy strip). Audit records live on the Inspector `Audit` tab so Settings stays uncluttered.
- **MCP Drawer (`560px` slide-over)**: Configured external server list synced with `mcp.json`, per-server pill toggle, `[Reconnect]` / `[Connect]`, status/stderr line, and `[Cancel]` + `[Save & Reload]`.
- **Tunnel & Connector Wizard (`580px`)**: Numbered 3-step guide (`1. Select tunnel mode`, `2. Copy endpoint and Owner Password`, `3. Register in Gemini Web Custom Connectors`).
```
