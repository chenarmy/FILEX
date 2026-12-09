# FILEX verification evidence

## 2026-12-09 — Fix MCP stdio bridge discovery path and loopback proxy bypass

- Scope: updated `docs/adr/ADR-0033-mcp-terminal-diagnostics.md` and `docs/ROADMAP.md`; updated `src-tauri/src/mcp_diagnostics.rs` so `filex --mcp` prioritizes the active Tauri bundle identifier (`dev.filex.workbench`, with legacy `com.filex.desktop` and `FILEX` fallbacks) when locating `mcp-runtime.json`, ignores blank discovery entries, and builds its loopback HTTP forwarding client with `.no_proxy()`; added 3 Rust unit tests covering `tauri.conf.json` identifier parity, discovery precedence/blank-entry skipping, and proxy-disabled client construction.
- Scope limits preserved honestly: no release build, version bump, or tag was produced per request; live stdio bridge invocation against a newly built binary and cross-platform macOS/Linux discovery paths were not exercised in this pass.

| Check | Command | Result |
| --- | --- | --- |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Rust workspace tests | `cargo test --workspace --locked` | Passed, 149 tests (including 3 new MCP bridge tests) |
| Rust Clippy | `cargo clippy --workspace --all-targets -- -D warnings` | Passed (0 warnings) |
| Diff hygiene | `git diff --check` | Passed |

## 2026-12-08 — Persistent MCP Bearer token and bounded SFTP file upload tool (v0.1.34)

- Scope: updated `docs/adr/ADR-0033-mcp-terminal-diagnostics.md` and `docs/ROADMAP.md` before implementation; added `CredentialKind::McpAuthToken` (`mcp-auth-token:<uuid>`) and `SecretLease::new` in `crates/filex-credentials/src/lib.rs` and implemented `McpTokenPersistence` in `src-tauri/src/mcp_diagnostics.rs` so the MCP Bearer token is lazily loaded/persisted in the OS credential store (with only an opaque reference in SQLite `app_settings`, never in `SafeSettings` or logs), stays stable across restarts, upgrades, port/mode changes, and MCP disable/re-enable cycles, and rotates only on explicit `regenerate_mcp_token` (failing closed if an existing persisted reference cannot be rotated); implemented `SessionRuntime::upload_local_file_for_mcp` (`src-tauri/src/session_runtime.rs`) and exposed `upload_remote_file` in `non_destructive` and `full_access` MCP modes (`src-tauri/src/mcp_diagnostics.rs`) with 256 MiB / 300 s bounds, 64 KiB streaming, atomic staging + rename commit, `overwrite: false` default, traversal/sensitive-path validation, and a 315 s per-request timeout in the `filex --mcp` stdio bridge; updated zh-CN / en-US Settings descriptions (`src/i18n/locales/zh-CN.ts`, `src/i18n/locales/en-US.ts`), `CHANGELOG.md`, synchronized workspace manifests and `Cargo.lock` to `0.1.34`, and built the local Windows NSIS installer.
- Artifact: `D:\FILEX\target\release\bundle\nsis\FILEX_0.1.34_x64-setup.exe` (`19,609,424` bytes / `18.70 MiB`, SHA-256 `65A3D9CAC16E9EDDC3A855170B7AFB9A11E572D014500D38DAD4761177714905`, unsigned local NSIS build).
- Scope limits preserved honestly: live SSH/SFTP file upload against an external SSH host and live external MCP client interoperability were not exercised in this pass; cross-platform signed installers and `latest.json` verification run inside `.github/workflows/release.yml` upon pushing tag `v0.1.34`.

| Check | Command | Result |
| --- | --- | --- |
| Version sync | `pnpm.cmd version:check` | Passed (`0.1.34`) |
| Release notes | `node scripts/release-notes.mjs v0.1.34` | Passed |
| Windows NSIS bundle | `pnpm.cmd tauri build --bundles nsis` | Passed (`FILEX_0.1.34_x64-setup.exe`, 18.70 MiB) |
| TypeScript | `pnpm.cmd typecheck` | Passed (0 errors) |
| ESLint | `pnpm.cmd lint` | Passed (0 warnings) |
| Frontend unit tests | `pnpm.cmd test` | Passed, 43 files and 191 tests |
| Production bundle | `pnpm.cmd build` | Passed |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Rust locked check | `cargo check --workspace --locked` | Passed |
| Rust workspace tests | `cargo test --workspace --locked` | Passed, 146 tests |
| Rust Clippy | `cargo clippy --workspace --all-targets -- -D warnings` | Passed (0 warnings) |
| Diff hygiene | `git diff --check` | Passed |

## 2026-12-08 — Prompt-guarded periodic idle keepalive input and left-click selection copy (v0.1.33)

- Scope: upgraded `SafeSettings.terminalAntiIdleSeconds` to default to `180` seconds (`60 / 120 / 180 / 300` seconds or `Off`) and send a safe empty Enter (`\r`) to reset remote GNU Bash `TMOUT` while preserving working directory and shell state without disconnecting; implemented three safety guards in `src-tauri/src/session_runtime.rs` (`TerminalPromptState` tracking split-chunk alternate-screen TUI escape sequences and clean shell prompt endings, plus `update_unsubmitted_input` tracking pending user input) wired via `observe_terminal_output` in `src-tauri/src/lib.rs`; added strict in-selection left-click copy (`isCellInsideSelection` and `isPointerClickWithinThreshold` in `src/domain/terminalInteractions.ts`, capture-phase `pointerdown` + `pointerup` in `src/components/terminal/TerminalPane.vue`) so clicking inside selected terminal text copies while clicking outside only clears selection; updated `CHANGELOG.md`, synchronized workspace manifests and `Cargo.lock` to `0.1.33`, and built the local Windows NSIS installer.
- Artifact: `D:\FILEX\target\release\bundle\nsis\FILEX_0.1.33_x64-setup.exe` (`19,583,026` bytes / `18.68 MiB`, SHA-256 `0497AE9EAD85D8782A9D906DEAD7E2F79C719FA868E760745C4CD5A2C7B6958F`, unsigned local NSIS build).
- Scope limits preserved honestly: cross-platform signed installers and `latest.json` verification run inside `.github/workflows/release.yml` upon pushing tag `v0.1.33`.

| Check | Command | Result |
| --- | --- | --- |
| Version sync | `pnpm.cmd version:check` | Passed (`0.1.33`) |
| Release notes | `node scripts/release-notes.mjs v0.1.33` | Passed |
| Windows NSIS bundle | `pnpm.cmd tauri build --bundles nsis` | Passed (`FILEX_0.1.33_x64-setup.exe`, 18.68 MiB) |
| TypeScript | `pnpm.cmd typecheck` | Passed (0 errors) |
| ESLint | `pnpm.cmd lint` | Passed (0 warnings) |
| Frontend unit tests | `pnpm.cmd test` | Passed, 43 files and 191 tests |
| Production bundle | `pnpm.cmd build` | Passed |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Rust locked check | `cargo check --workspace --locked` | Passed |
| Rust workspace tests | `cargo test --workspace --locked` | Passed, 142 tests |
| Rust Clippy | `cargo clippy --workspace --all-targets -- -D warnings` | Passed (0 warnings) |
| Diff hygiene | `git diff --check` | Passed |

## 2026-12-07 — SSH idle keepalive, OS TCP keepalive, terminal anti-idle, and auto-reconnect reliability (v0.1.32)

- Scope: removed hardcoded 60-second client-side `inactivity_timeout` and relaxed `keepalive_max` to `0` in `crates/filex-ssh/src/lib.rs`, enabled OS-level TCP `SO_KEEPALIVE` (`socket2`) and `TCP_NODELAY` on direct and proxied SSH sockets (`crates/filex-ssh/src/lib.rs`, `crates/filex-ssh/src/proxy.rs`), added optional `SafeSettings.terminalAntiIdleSeconds` (`0 / 60 / 180 / 300` seconds) with immediate live-session effect and RAII cleanup on disconnect (`crates/filex-contracts`, `crates/filex-core`, `src-tauri/src/session_runtime.rs`), synced SSH keepalive settings immediately on startup and `save_safe_settings` (`src-tauri/src/lib.rs`, `src-tauri/src/external_launch.rs`), exposed `15s` keepalive, terminal anti-idle, and up to `10` bounded reconnect attempts in `SettingsDialog.vue`, fixed `autoReconnect` retry loops on `failed` state and concurrent `busy` disconnects (`src/stores/sessions.ts`), updated `CHANGELOG.md`, synchronized workspace manifests and `Cargo.lock` to `0.1.32`, and built the local Windows NSIS installer.
- Artifact: `D:\FILEX\target\release\bundle\nsis\FILEX_0.1.32_x64-setup.exe` (`19,596,704` bytes / `18.69 MiB`, SHA-256 `50639D10C5D91BD97890309AC12A3642B17AEE274A016BFE5C00D9DB18646C29`, unsigned local NSIS build).
- Scope limits preserved honestly: cross-platform signed installers and `latest.json` verification run inside `.github/workflows/release.yml` upon pushing tag `v0.1.32`.

| Check | Command | Result |
| --- | --- | --- |
| Version sync | `pnpm.cmd version:check` | Passed (`0.1.32`) |
| Release notes | `node scripts/release-notes.mjs v0.1.32` | Passed |
| Windows NSIS bundle | `pnpm.cmd tauri build --bundles nsis` | Passed (`FILEX_0.1.32_x64-setup.exe`, 18.69 MiB) |
| TypeScript | `pnpm.cmd typecheck` | Passed (0 errors) |
| ESLint | `pnpm.cmd lint` | Passed (0 warnings) |
| Frontend unit tests | `pnpm.cmd test` | Passed, 43 files and 189 tests |
| Production bundle | `pnpm.cmd build` | Passed |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Rust locked check | `cargo check --workspace --locked` | Passed |
| Rust workspace tests | `cargo test --workspace --locked` | Passed, 140 tests |
| Rust Clippy | `cargo clippy --workspace --all-targets -- -D warnings` | Passed (0 warnings) |
| Diff hygiene | `git diff --check` | Passed |

## 2026-12-06 — Unified multi-protocol Add/Edit Connection dialog, sidebar type filters, and protocol icons (v0.1.31)

- Scope: consolidated `SSH`, `VNC`, `RDP`, `FTPS / FTP`, `Telnet`, `Serial`, and saved `Local Terminal` presets (`src/stores/localTerminals.ts`) into the single unified `AddProfileDialog.vue` (with a pinned 4-column protocol selector bar, `640px` dialog width, `14px 16px` form grid spacing, and scoped `:hover:not(:disabled):not(.active)` pill highlight), unified all connection types in `ConnectionsPane.vue` (`src/domain/unifiedConnections.ts`, `ConnectionContextMenu.vue`) with `22×22` color-coded protocol icons, protocol badges, wrapping connection-type filter chips (`All`, `SSH`, `VNC`, `RDP`, `FTPS / FTP`, `Telnet`, `Serial`, `Local`), and `ProtocolConnectDialog.vue` for VNC/RDP/FTPS TLS verification & password entry; retired redundant `RemoteDesktopDialog.vue` and `ProtocolsDialog.vue`; updated `docs/PRODUCT_DESIGN.md`, `docs/ROADMAP.md`, and `CHANGELOG.md`; synchronized workspace manifests and `Cargo.lock` to `0.1.31` and built the local Windows NSIS installer.
- Artifacts inspected: `test-results/unified-add-ssh-1440.png`, `test-results/unified-add-vnc-1440.png`, `test-results/unified-add-ftp-1440.png`, `test-results/unified-add-telnet-1440.png`, `test-results/unified-add-serial-1440.png`, `test-results/unified-add-local-1440.png`, `test-results/unified-sidebar-filters-1440.png`, and `test-results/unified-add-dark-960x640.png` (pinned protocol selector bar, clean form margins, visible footers, zero sidebar horizontal overflow, crisp protocol icons and wrapping filter chips across `1440×900` and `960×640`).
- Artifact: `C:\Users\Administrator\.cache\filex-codex-target\release\bundle\nsis\FILEX_0.1.31_x64-setup.exe` (`19,593,113` bytes / `18.69 MiB`, SHA-256 `3FA846C11C7AD6269A8D481773B3CB93B95D46CFDE590C8E9ACC214C7457DE6A`, unsigned local NSIS build using external target cache).
- Scope limits preserved honestly: cross-platform signed installers and `latest.json` verification run inside `.github/workflows/release.yml` upon pushing tag `v0.1.31`.

| Check | Command | Result |
| --- | --- | --- |
| Version sync | `pnpm.cmd version:check` | Passed (`0.1.31`) |
| Release notes | `node scripts/release-notes.mjs v0.1.31` | Passed |
| Windows NSIS bundle | `CARGO_TARGET_DIR=... pnpm.cmd tauri build --bundles nsis -- --offline` | Passed (`FILEX_0.1.31_x64-setup.exe`, 18.69 MiB) |
| TypeScript | `pnpm.cmd typecheck` | Passed (0 errors) |
| ESLint | `pnpm.cmd lint` | Passed (0 warnings) |
| Frontend unit tests | `pnpm.cmd test` | Passed, 43 files and 188 tests (`tests/multiProtocolAndForwarding.test.ts`: 4 tests) |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Rust locked check | `cargo check --workspace --locked --offline` | Passed |
| Rust workspace tests | `cargo test --workspace --locked --offline` | Passed, 137 tests |
| Rust Clippy | `cargo clippy --workspace --all-targets --offline -- -D warnings` | Passed (0 warnings) |
| Targeted Playwright E2E | `pnpm.cmd exec playwright test e2e/workbench.spec.ts -g "exposes unified multi-protocol\|creates and restores a safe connection profile\|local terminal"` | Passed, 4 tests (including sidebar width and compact 960×640 bounds) |
| Diff hygiene | `git diff --check` | Passed |

## 2026-12-06 — Dialog layout, spacing, and HSL theme-token fixes (v0.1.30)

- Scope: fixed CSS Grid row definitions (`grid-template-rows`), outer body padding, independent column scrolling, `dialog-footer` action bars, responsive narrow-viewport (`<= 760px`) stacking, and unwrapped HSL color tokens (`hsl(var(--...))`) across `RemoteDesktopDialog.vue`, `ProtocolsDialog.vue`, `RemoteDesktopWorkspace.vue`, and `FtpWorkspace.vue`; added dedicated `protocols.emptyList` copy (`en-US.ts`, `zh-CN.ts`), full-width VNC username alignment, cleaner X11 checkbox alignment in `AddProfileDialog.vue`, and fixed the `TunnelDialog.vue` submit-button guard for `http_connect` rules. Synchronized workspace manifests and `Cargo.lock` to `0.1.30`, updated `CHANGELOG.md`, and built the local Windows NSIS installer.
- Artifacts inspected: `test-results/remote-desktop-dialog-1440.png`, `test-results/remote-desktop-dialog-960x640.png`, `test-results/protocols-ftp-dialog-1440.png`, `test-results/protocols-telnet-dialog-1440.png`, `test-results/protocols-serial-dialog-1440.png`, `test-results/protocols-serial-dialog-960x640.png`, and `test-results/profile-x11-dialog-1440.png` (all dialogs render unclipped with balanced margins and visible footers across `1440×900` and `960×640`).
- Artifact: `C:\Users\Administrator\.cache\filex-codex-target\release\bundle\nsis\FILEX_0.1.30_x64-setup.exe` (`19,591,201` bytes / `18.68 MiB`, SHA-256 `5E93E8575707D4E81A17A6801E3940E05B599459D365E4995DF4867E33FEE7A5`, unsigned local NSIS build using external target cache).
- Scope limits preserved honestly: cross-platform signed installers and `latest.json` verification run inside `.github/workflows/release.yml` upon pushing tag `v0.1.30`.

| Check | Command | Result |
| --- | --- | --- |
| Version sync | `pnpm.cmd version:check` | Passed (`0.1.30`) |
| Release notes | `node scripts/release-notes.mjs v0.1.30` | Passed |
| Windows NSIS bundle | `CARGO_TARGET_DIR=... pnpm.cmd tauri build --bundles nsis -- --offline` | Passed (`FILEX_0.1.30_x64-setup.exe`, 18.68 MiB) |
| TypeScript | `pnpm.cmd typecheck` | Passed (0 errors) |
| ESLint | `pnpm.cmd lint` | Passed (0 warnings) |
| Frontend unit tests | `pnpm.cmd test` | Passed, 43 files and 187 tests |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Rust locked check | `cargo check --workspace --locked --offline` | Passed |
| Rust workspace tests | `cargo test --workspace --locked --offline` | Passed, 137 tests |
| Rust Clippy | `cargo clippy --workspace --all-targets --offline -- -D warnings` | Passed (0 warnings) |
| Targeted Playwright E2E | `pnpm.cmd exec playwright test e2e/workbench.spec.ts -g "exposes X11 forwarding"` | Passed, 1 test (1440×900 + 960×640 geometry assertions) |
| Diff hygiene | `git diff --check` | Passed |

## 2026-12-06 — Phase 7 (HTTP CONNECT, X11, unified trust ledger, VNC & RDP tabs) and Phase 8 (FTPS/FTP, Telnet, Serial) (v0.1.29)

- Scope: documented design decisions in `docs/PRODUCT_DESIGN.md`, `docs/ROADMAP.md`, and ADRs `ADR-0035` through `ADR-0038`, implemented the approved Phase 7 & Phase 8 vertical slices across 6 new pure-Rust workspace crates (zero new external crate dependencies beyond existing `Cargo.lock`) plus Tauri runtime commands and Vue workbench surfaces, synchronized workspace manifests and `Cargo.lock` to `0.1.29`, and updated `CHANGELOG.md`:
  - **Phase 7A — HTTP CONNECT port-forwarding rules & opt-in SSH X11 forwarding (`ADR-0035`)**: added `TunnelKind::HttpConnect` persisted rules and bounded local HTTP CONNECT listener (`CONNECT host:port HTTP/1.x`, 16 KiB header cap, 64-connection cap, non-loopback confirmation, loopback auto-start), plus opt-in `X11ForwardingConfig` (`crates/filex-ssh/src/x11.rs`) with per-session random spoofed `MIT-MAGIC-COOKIE-1` isolation, `.Xauthority` rewriting, Unix/TCP local display bridging, and disconnect cleanup.
  - **Phase 7B–7C — Unified multi-protocol host trust ledger & VNC tabs (`ADR-0036`)**: applied SQLite Migration v13 extending `host_trust_records` across `ssh`, `vnc_tls`, `rdp_tls`, and `ftps_tls` (`cert_subject`, `cert_not_after`), added `crates/filex-tls` SHA-256 certificate pinning verifier, and added `crates/filex-vnc` (RFB 3.8 + VeNCrypt TLS pinning, DES VncAuth, zero-local-port SSH `direct-tcpip` relay for loopback-only servers, bounded 4096×4096 RGBA framebuffer + dirty-rect PNG backpressure, tabbed `<canvas>` workspace in `RemoteDesktopWorkspace.vue`).
  - **Phase 7D — RDP remote desktop tabs (`ADR-0037`)**: added `crates/filex-rdp` (X.224 + TLS certificate pinning via `filex-tls`, MCS/GCC/ClientInfo/DemandActive/ConfirmActive, Fast-Path/Slow-Path bitmap decoding and scancode/pointer input, special combos such as `Ctrl+Alt+Del`, OS-credential-store passwords, scale modes, optional SSH relay).
  - **Phase 8 — Non-SSH protocols: FTPS/FTP, Telnet & Serial (`ADR-0038`)**: added `crates/filex-ftp` (Explicit FTPS default with unified TLS pinning, Implicit FTPS, explicit plaintext warning for plain FTP, dedicated `FtpWorkspace.vue` file-only workspace), `crates/filex-telnet` (RFC 854 IAC/SGA/ECHO/TTYPE/NAWS resize, outbound proxy, explicit unencrypted warning), and `crates/filex-serial` (cross-platform COM / `termios` enumeration & terminal transport with zero `libudev` system dependency).
- Scope limits preserved honestly: loopback mock servers and unit tests verify protocol handshakes, X11 spoofed cookie isolation, HTTP CONNECT parsing, SQLite Migration v13 persistence, unified trust ledger blocking, and mocked-IPC UI dialogs (`e2e/workbench.spec.ts`), whereas live external VNC/RDP/FTPS/Telnet/X11 servers, physical USB serial hardware, and cross-platform signed installers / `latest.json` verification run against external environments and inside `.github/workflows/release.yml` upon pushing tag `v0.1.29`.

| Check | Command | Result |
| --- | --- | --- |
| Version sync | `pnpm.cmd version:check` | Passed (`0.1.29`) |
| Release notes | `node scripts/release-notes.mjs v0.1.29` | Passed |
| TypeScript | `pnpm.cmd typecheck` | Passed (0 errors) |
| ESLint | `pnpm.cmd lint` | Passed (0 warnings) |
| Frontend unit tests | `pnpm.cmd test` | Passed, 43 files and 187 tests (`tests/multiProtocolAndForwarding.test.ts`: 3 tests) |
| Production bundle | `pnpm.cmd build` | Passed (existing Vite >500 kB chunk-size warning retained) |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Rust locked check | `cargo check --workspace --locked --offline` | Passed |
| Rust workspace tests | `cargo test --workspace --locked --offline` | Passed, 137 tests (`filex_core`: 28, `filex_credentials`: 3, `filex_desktop_lib`: 66, `filex_ftp`: 2, `filex_local_terminal`: 4, `filex_rdp`: 3, `filex_serial`: 2, `filex_ssh`: 12, `filex_storage`: 13, `filex_telnet`: 1, `filex_tls`: 1, `filex_vnc`: 2) |
| Rust Clippy | `cargo clippy --workspace --all-targets --offline -- -D warnings` | Passed (0 warnings) |
| Targeted Playwright E2E | `pnpm.cmd exec playwright test e2e/workbench.spec.ts -g "exposes X11 forwarding\|creates and restores a safe connection profile"` | Passed, 2 tests |
| Diff hygiene | `git diff --check` | Passed |

## 2026-12-05 — 3-tier execution policies for built-in AI chat and local MCP server

- Scope: introduced a consistent, independently persisted 3-tier execution policy (`read_only` default, `non_destructive`, `full_access`) for both the built-in AI chat Diagnose mode (`SafeSettings.assistantExecPolicy` / `AssistantExecPolicy`) and the local MCP server (`SafeSettings.mcpAccessMode` / `McpAccessMode`), updating design documentation (`docs/AI_ASSISTANT_DESIGN.md`, `docs/adr/ADR-0033-mcp-terminal-diagnostics.md`, `docs/PRODUCT_DESIGN.md`, `docs/UX_DESIGN.md`, `docs/ROADMAP.md`) before implementation.
  - **Built-in AI chat (`assistant_exec.rs`, `lib.rs`, `assistantExec.ts`, `assistant.ts`, `AssistantPanel.vue`, `AssistantSettingsPanel.vue`, `SettingsDialog.vue`)**: Rust `execute_assistant_command` enforces the persisted `SettingsService` policy (`ReadOnly`, `NonDestructive` permitting `ReadOnly` + `RequiresConfirmation` while still requiring approval for `Destructive`, `FullAccess` permitting all non-`Blocked` commands; `Blocked` always rejected). Both the AI chat panel and Settings → AI expose the 3-tier selector, require explicit confirmation on upgrades (danger confirmation for `full_access`), persist immediately, record `ASSISTANT_EXEC_POLICY_CHANGED` audit events, annotate auto-executed command cards by policy, and display a persistent amber (`non_destructive`) or rose/red `role="alert"` (`full_access`) warning banner with one-click reset to `read_only`.
  - **Local MCP server (`mcp_diagnostics.rs`, `SettingsDialog.vue`)**: expanded `McpAccessMode` to `read_only`, `non_destructive`, and `full_access`. `non_destructive` exposes `run_command` while blocking `Destructive` and `Blocked` commands at the Rust boundary; `full_access` permits all non-`Blocked` commands; `read_only` omits `run_command`; disabling MCP automatically resets the edited mode to `read_only`.
- Artifacts inspected: `test-results/mcp-full-access-warning-light-1440.png`, `test-results/mcp-full-access-warning-dark-1440.png`, and `test-results/mcp-full-access-warning-dark-960x640.png` (all 3 access cards and persistent warning banners render cleanly with clear contrast and zero overflow across dark/light themes and 1440×900 / 960×640 viewports).
- Artifact: `C:\Users\Administrator\.cache\filex-codex-target\release\bundle\nsis\FILEX_0.1.28_x64-setup.exe` (`19,037,675` bytes / `18.16 MiB`, SHA-256 `90A99692FEF27A361B9DCA8564528D56C01EB62C556BE2B3DC8485D4517C94AD`, unsigned local NSIS build using external target cache due to low free space on `I:`).
- Scope limits preserved honestly: live SSH remote execution under `non_destructive` / `full_access` against external SSH hosts and live external MCP client interoperability were not exercised in this pass; cross-platform signed installers and `latest.json` verification run inside `.github/workflows/release.yml` upon pushing tag `v0.1.28`.

| Check | Command | Result |
| --- | --- | --- |
| Version sync | `pnpm.cmd version:check` | Passed (`0.1.28`) |
| Release notes | `node scripts/release-notes.mjs v0.1.28` | Passed |
| Rust locked check | `CARGO_TARGET_DIR=... cargo check --workspace --locked` | Passed |
| Windows NSIS bundle | `CARGO_TARGET_DIR=... pnpm.cmd tauri build --bundles nsis` | Passed (`FILEX_0.1.28_x64-setup.exe`, 18.16 MiB) |
| ESLint | `pnpm.cmd lint` | Passed (0 warnings) |
| TypeScript | `pnpm.cmd typecheck` | Passed |
| Frontend unit tests | `pnpm.cmd test` | Passed, 42 files and 184 tests |
| Production bundle | `pnpm.cmd build` | Passed (existing Vite >500 kB chunk-size warning retained) |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Rust workspace tests | `CARGO_TARGET_DIR=... cargo test --workspace` | Passed, 119 tests (`filex_core`: 28, `filex_credentials`: 3, `filex_desktop_lib`: 65, `filex_local_terminal`: 4, `filex_ssh`: 7, `filex_storage`: 12) |
| Rust Clippy | `CARGO_TARGET_DIR=... cargo clippy --workspace --all-targets -- -D warnings` | Passed (0 warnings) |
| Targeted Playwright E2E | `pnpm.cmd exec playwright test e2e/workbench.spec.ts -g "keeps MCP read-only\|supports 3-tier persisted execution policy"` | Passed, 2 tests |
| Diff hygiene | `git diff --check` | Passed |

## 2026-12-04 — unified connection status and opt-in MCP execution mode

- Scope: unified the connection tree and session tabs on one live-session state projection (`src/domain/connectionStatus.ts`), stopped reading the persisted profile status as the navigation source, and added a regression Playwright fixture that verifies a connected/disconnected state changes in both surfaces together.
- Scope: added explicit `read_only` / `full_access` MCP access modes. Read-only remains the default and reset target; full access requires the shared danger confirmation and a persistent rose/red warning. The backend exposes `run_command` only in full access, binds execution to the connected SSH session generation, caps commands at 2,000 bytes, output at 32 KiB and execution at 15 seconds, blocks empty/control-character input and applies best-effort output redaction. Disabling MCP resets the edited mode to read-only.
- Artifacts inspected: `test-results/connection-status-parity.png`, `test-results/mcp-full-access-confirm-1440.png`, `test-results/mcp-full-access-warning-light-1440.png`, `test-results/mcp-full-access-warning-dark-1440.png`, and `test-results/mcp-full-access-warning-dark-960x640.png`.
- Scope limits preserved honestly: the MCP policy/schema and settings persistence are unit-tested, but no live SSH command was executed through full-access MCP in this pass. Cross-platform runtime and external MCP-client interoperability remain pending.

| Check | Command | Result |
| --- | --- | --- |
| TypeScript | `pnpm typecheck` | Passed |
| ESLint | `pnpm lint` | Passed (0 warnings) |
| Frontend unit tests | `pnpm test` | Passed, 42 files and 183 tests |
| Production bundle | `pnpm build` | Passed (existing Vite >500 kB chunk-size warning retained) |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Rust workspace check | `cargo check --workspace` | Passed |
| Settings tests | `cargo test -p filex-core safe_settings` | Passed, 4 tests |
| MCP tests | `cargo test --target-dir C:\Users\Administrator\.cache\filex-codex-target -p filex-desktop mcp` | Passed, 7 tests (read-only schema, full-access schema, command policy, token comparison and output bounds) |
| Rust workspace tests | `cargo test --workspace --target-dir C:\Users\Administrator\.cache\filex-codex-target` | Passed, 117 tests |
| Rust Clippy | `cargo clippy --workspace --all-targets --target-dir C:\Users\Administrator\.cache\filex-codex-target -- -D warnings` | Passed (0 warnings) |
| Targeted workbench E2E | `pnpm exec playwright test e2e/workbench.spec.ts -g "keeps (MCP|connection-tree)"` | Passed, 2 tests |
| Diff hygiene | `git diff --check` | Passed |

## 2026-11-25 — File browser symlink navigation/download, sticky multi-selection, `du` directory usage, drag/context move & auto-rename copy, and v0.1.21 release

- Scope: added `docs/adr/ADR-0034-symlink-navigation-download-selection-and-directory-usage.md` and updated `docs/PRODUCT_DESIGN.md` and `docs/ROADMAP.md` (`Phase 3`), implemented full-stack enhancements and regression tests, synchronized manifests and `Cargo.lock` to `0.1.21`, updated `CHANGELOG.md` (`## [0.1.21] - 2026-11-25`), and built the local Windows NSIS installer:
  - **Symlink navigation & dereferenced folder downloads**: added `LinkTargetKind`, `ResolvedLinkTarget`, and optional `symlinkTarget` (`crates/filex-contracts/src/lib.rs`, `src/types/contracts.ts`); added `resolve_remote_link_target`, `elevated_resolve_link_target`, `resolve_local_link_target`, and bounded `scan_remote_download_tree` with symlink dereferencing, canonical ancestor cycle detection, and broken-link/special-entry skipping for folder & archive downloads (`src-tauri/src/session_runtime.rs`, `src-tauri/src/elevated_access.rs`, `src-tauri/src/lib.rs`); updated `useSftpStore`, `useLocalFilesStore`, `FileBrowserPanel.vue`, `InspectorPane.vue`, and `TransferDialog.vue` so double-clicking/opening symlinks jumps to resolved targets (and explicit editor opens target the resolved file).
  - **Sticky multi-selection across remote & local panes**: widened checkbox hit targets (`.file-header-check-hit`, `.file-row-check-hit` inside column 1), added header select-all/indeterminate checkbox, pointer drag-sweep across checkboxes, toolbar `多选` mode toggle (`toggleMultiSelectMode`), `Escape` clear selection, double-click guard during sticky multi-select, and full `useLocalFilesStore` parity.
  - **`du -ah --max-depth=1` directory totals & folder sizes**: omitted SFTP inode `size` on directories (`size: None` in `list_remote_directory`), added cancellable `calculate_remote_directory_usage` / `elevated_directory_usage` executing POSIX `du -ah --max-depth=1` with NUL/newline parsing and partial-result handling, and rendered the directory total badge and child directory size column from `sftp.directoryUsage`.
  - **Same-pane drag-move, context copy/cut/paste/duplicate/move, and automatic conflict-free rename**: added shared conflict-free naming helpers (`next_copy_candidate_name` in `crates/filex-core/src/lib.rs`, `resolveUniqueCopyName` & `isSameOrDescendantPath` in `src/domain/fileSelection.ts`), `auto_rename` / `copy_suffix` support in `copy_remote_entry` and `copy_local_entry_sync` returning the created filename, `elevated_move_entry`, `DirectoryTree` / row drop targets in `FileBrowserPanel.vue`, compact `.file-context-menu` row height keeping 960×640 viewport height within bounds, and `FileContextMenu.vue` copy/cut/paste/duplicate/move/copy-to actions while preserving clipboard-upload and cross-pane download drag flows.
- Artifact: `target/release/bundle/nsis/FILEX_0.1.21_x64-setup.exe` (`19,007,856` bytes / `18.13 MiB`, SHA-256 `3AEE8CFE367DC2367008EA1A0BA334CE28E839ADC9D13CF30B4DEB59E8191647`, unsigned local NSIS build).
- Scope limits preserved honestly:
  - Cross-platform signed installers and `latest.json` verification run inside `.github/workflows/release.yml` upon pushing tag `v0.1.21`.
  - Playwright `e2e/workbench.spec.ts` ran against locally installed `ms-playwright/chromium-1243` with mocked Tauri IPC (`__TAURI_INTERNALS__`) because `chromium_headless_shell-1248` is not installed on this Windows host; `e2e/live-ssh.spec.ts`, live SSH/SFTP/`du` execution, and interactive installer runs require live hosts/WebView2 CDP.
  - Updated `e2e/workbench.spec.ts` (`supports Ctrl+C and Ctrl+V upload from local pane and desktop clipboard`) to click `活动中心` before asserting `.task-drawer` visibility (matching `cbb54c4`), and constrained `getByRole('button', { name: '终端', exact: true })` at line 1853 so `MCP 终端诊断` does not cause a strict-mode collision.

| Check | Command | Result |
| --- | --- | --- |
| Version sync | `pnpm.cmd version:check` | Passed (`0.1.21`) |
| Release notes | `node scripts/release-notes.mjs v0.1.21` | Passed |
| TypeScript | `pnpm.cmd typecheck` | Passed (0 errors) |
| ESLint | `pnpm.cmd lint` | Passed (0 warnings) |
| Frontend unit tests | `pnpm.cmd test` | Passed, 36 files and 157 tests (`tests/fileBrowserEnhancements.test.ts`: 5 tests) |
| Production bundle & Windows NSIS installer | `pnpm tauri build --bundles nsis` | Passed (`FILEX_0.1.21_x64-setup.exe`, 18.13 MiB; existing Vite >500 kB chunk-size warning retained) |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Rust locked check | `cargo check --workspace --locked` | Passed |
| Rust Clippy | `cargo clippy --workspace --all-targets -- -D warnings` | Passed (0 warnings) |
| Rust workspace tests | `cargo test --workspace --locked` | Passed, 110 tests (`filex_contracts`: 0, `filex_core`: 27, `filex_credentials`: 3, `filex_desktop_lib`: 57, `filex_desktop`: 0, `filex_local_terminal`: 4, `filex_ssh`: 7, `filex_storage`: 12) |
| Workbench Playwright E2E | `pnpm.cmd exec playwright test -c ".../scratch/playwright-local.config.mjs" workbench.spec.ts` | Passed, 34 tests (using local Chromium 1243 and mocked Tauri IPC) |
| Diff hygiene | `git diff --check` | Passed |

## 2026-11-23 — AI Diagnose 4-tier command risk classifier and session-scoped approval (v0.1.17)

- Scope: synchronized local `main` with `origin/main` (`b161fe6`, v0.1.16), updated `docs/PRODUCT_DESIGN.md`, `docs/AI_ASSISTANT_DESIGN.md`, and `docs/ROADMAP.md`, implemented the 4-tier `AssistantCommandRisk` model (`read_only`, `requires_confirmation`, `destructive`, `blocked`), closed read-only classifier bypasses (`sed`, `awk`, `systemctl`, `service`, `hostname`, `date`, `dmesg`, `sar`, `pidstat`, `sort`, `uniq`, `ulimit`, `ss`, `dig`, `nslookup`, `journalctl`, `find`, `ip`, `sysctl`, `ping`, `docker`/`podman`), expanded allowlisted read-only diagnostic commands, added session-generation-scoped exact-command approval memory and `Ctrl+Enter`/`Cmd+Enter` keyboard approval for `requires_confirmation` commands, enforced shared target-rich confirmation for `destructive` commands, synchronized manifests to `0.1.17`, updated `CHANGELOG.md`, and built the local Windows NSIS installer.
- Artifact: `target/release/bundle/nsis/FILEX_0.1.17_x64-setup.exe` (`18,780,025` bytes / `17.91 MiB`, SHA-256 `71F8026C6AD7810D4A63530294099D98BDCE657D0D33759F0B6E77619AECA3D1`, unsigned local NSIS build).
- Scope limits preserved honestly: cross-platform signed installers and `latest.json` verification run inside `.github/workflows/release.yml` on tag `v0.1.17` push; Playwright E2E, live remote SSH execution, and interactive installer runs were not executed locally in this pass.

| Check | Command | Result |
| --- | --- | --- |
| Version sync | `pnpm.cmd version:check` | Passed (`0.1.17`) |
| Release notes | `node scripts/release-notes.mjs v0.1.17` | Passed |
| TypeScript | `pnpm.cmd typecheck` | Passed |
| ESLint | `pnpm.cmd lint` | Passed (0 warnings) |
| Frontend unit tests | `pnpm.cmd test` | Passed, 33 files and 136 tests (`tests/assistantExec.test.ts`: 5 tests) |
| Production bundle | `pnpm.cmd build` | Passed (existing Vite >500 kB chunk-size warning retained) |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Rust locked check | `cargo check --workspace --locked` | Passed |
| Rust workspace tests | `CARGO_PROFILE_DEV_DEBUG=0 cargo test --workspace` | Passed, 99 tests (`filex_contracts`: 0, `filex_core`: 25, `filex_credentials`: 3, `filex_desktop_lib`: 48, `filex_desktop`: 0, `filex_local_terminal`: 4, `filex_ssh`: 7, `filex_storage`: 12) |
| Rust Clippy | `CARGO_PROFILE_DEV_DEBUG=0 cargo clippy --workspace --all-targets -- -D warnings` | Passed (0 warnings) |
| Windows NSIS bundle | `pnpm.cmd tauri build --bundles nsis` | Passed (`FILEX_0.1.17_x64-setup.exe`, 17.91 MiB) |
| Diff hygiene | `git diff --check` | Passed |

## 2026-11-17 — v0.1.9 release preparation

- Scope: prepared release `0.1.9` on top of pulled `origin/main` (`e2f3206` brand/taskbar icon alignment and `b9d1aae` `KeyAndProxyLibraryDialog` layout/button-spacing fix):
  - Synchronized workspace manifests (`package.json`, `Cargo.toml`, `src-tauri/tauri.conf.json`, `Cargo.lock`) to `0.1.9`, updated `CHANGELOG.md` with `## [0.1.9] - 2026-11-17`, and verified `node scripts/release-notes.mjs v0.1.9`.
- Scope limits preserved honestly: cross-platform signed installers and `latest.json` verification run inside `.github/workflows/release.yml` upon pushing tag `v0.1.9`; `e2e/live-ssh.spec.ts` remains excluded without a running WebView2 CDP runtime on `127.0.0.1:9222`.

| Check | Command | Result |
| --- | --- | --- |
| Version sync | `pnpm version:check` | Passed (`0.1.9`) |
| Release notes | `node scripts/release-notes.mjs v0.1.9` | Passed |
| ESLint | `pnpm lint` | Passed (0 warnings) |
| TypeScript | `pnpm typecheck` | Passed |
| Frontend unit tests | `pnpm test` | Passed, 30 files and 115 tests |
| Production bundle | `pnpm build` | Passed (existing Vite >500 kB chunk-size warning retained) |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Rust locked check | `cargo check --workspace --locked` | Passed |
| Rust Clippy | `cargo clippy --workspace --all-targets -- -D warnings` | Passed (0 warnings) |
| Rust workspace tests | `cargo test --workspace --offline` | Passed, 76 tests (`filex_contracts`: 0, `filex_core`: 17, `filex_credentials`: 3, `filex_desktop_lib`: 34, `filex_desktop`: 0, `filex_local_terminal`: 4, `filex_ssh`: 6, `filex_storage`: 12) |
| Workbench Playwright E2E | `pnpm exec playwright test e2e/workbench.spec.ts` | Passed, 32 tests (`e2e/live-ssh.spec.ts` excluded without live WebView2 CDP on `127.0.0.1:9222`) |
| Diff hygiene | `git diff --check` | Passed |

## 2026-11-16 — v0.1.8 release preparation and Windows packaging

- Scope: prepared release `0.1.8` consolidating Phases B1–B4, C1–C4, D (`Phase 5.7`), clipboard upload and typeahead navigation (`Phase 5.8` / `ADR-0031`), and session-switch / duplicate-session state preservation:
  - Updated `scripts/sync-version.mjs` to also enforce `filex-local-terminal` version synchronization in `Cargo.lock`.
  - Synchronized workspace manifests (`package.json`, `Cargo.toml`, `src-tauri/tauri.conf.json`, `Cargo.lock`) to `0.1.8`, updated `CHANGELOG.md` with the `## [0.1.8] - 2026-11-16` section, and verified `node scripts/release-notes.mjs v0.1.8`.
  - Built local unsigned Windows bundles via `pnpm tauri build --bundles nsis --bundles msi` (`FILEX_0.1.8_x64-setup.exe` at `17.72 MiB` and `FILEX_0.1.8_x64_en-US.msi` at `22.02 MiB` under the external Cargo target cache).
- Scope limits preserved honestly: local `tauri build` exercises unsigned Windows x64 bundling without updater signing secrets (`TAURI_SIGNING_PRIVATE_KEY` and `FILEX_UPDATER_PUBLIC_KEY` embed into signed multi-OS installers and `latest.json` verification inside `.github/workflows/release.yml` on tag push); `e2e/live-ssh.spec.ts` requires a running WebView2 CDP desktop session on `127.0.0.1:9222` and fails with `ECONNREFUSED` when run without a live desktop CDP instance.

| Check | Command | Result |
| --- | --- | --- |
| Version sync | `pnpm version:check` | Passed (`0.1.8`) |
| Release notes | `node scripts/release-notes.mjs v0.1.8` | Passed |
| ESLint | `pnpm lint` | Passed (0 warnings) |
| TypeScript | `pnpm typecheck` | Passed |
| Frontend unit tests | `pnpm test` | Passed, 30 files and 115 tests |
| Production bundle | `pnpm build` | Passed (existing Vite >500 kB chunk-size warning retained) |
| Windows Tauri bundles | `pnpm tauri build --bundles nsis --bundles msi` | Passed (`FILEX_0.1.8_x64-setup.exe` 17.72 MiB, `FILEX_0.1.8_x64_en-US.msi` 22.02 MiB) |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Rust locked check | `cargo check --workspace --locked` | Passed |
| Rust Clippy | `cargo clippy --workspace --all-targets -- -D warnings` | Passed (0 warnings) |
| Rust workspace tests | `cargo test --workspace --offline` | Passed, 76 tests (`filex_contracts`: 0, `filex_core`: 17, `filex_credentials`: 3, `filex_desktop_lib`: 34, `filex_desktop`: 0, `filex_local_terminal`: 4, `filex_ssh`: 6, `filex_storage`: 12) |
| Workbench Playwright E2E | `pnpm exec playwright test e2e/workbench.spec.ts` | Passed, 32 tests (`e2e/live-ssh.spec.ts` excluded without live WebView2 CDP on `127.0.0.1:9222`) |
| Diff hygiene | `git diff --check` | Passed |

## 2026-11-16 — Session-switch & duplicate-session UI/state preservation

- Scope: eliminated unnecessary terminal, file browser, composer, and telemetry refreshes when duplicating a session or switching across any open session tabs while strictly preserving per-session data isolation:
  - **Bounded per-session state LRU**: added `src/domain/sessionStateCache.ts` (`createSessionStateCache`) so cached per-session UI and domain snapshots remain bounded and are pruned via `dropSession` when tabs close.
  - **Persistent terminal workspaces**: updated `src/components/terminal/TerminalWorkspace.vue` to mount one `<TerminalPane>` per open session keyed by `:key="session.id"` with `v-show` visibility and per-session `searchOpenSessionIds`; updated `src/components/terminal/TerminalPane.vue` so tab switches refresh the existing `XTerm` DOM without calling `replaySession()`, resetting buffers, or triggering spurious `resizeSession` calls when dimensions are unchanged (`v-if="visible"` guards `TerminalQuickOpsBar` and `.terminal-search` against duplicate hidden controls). Updated `src/components/terminal/CommandInputBar.vue` to preserve unsent drafts per active session.
  - **File browser, inspector, and telemetry cache restoration**: updated `src/stores/sftp.ts` (`sessionCaches`, `hasSessionState`, `activateSession`, `dropSession`, `setExpandedTreePaths`, `expandedTreePaths`), `src/stores/bookmarks.ts`, `src/components/files/FileBrowserPanel.vue`, and `src/components/inspector/InspectorPane.vue` to restore per-session directory path, entries, selection, tree expansion, active inspector subview, and follow-terminal/elevation watchers without resetting or leaking across sessions. Updated `src/stores/monitor.ts`, `src/stores/processes.ts`, `src/stores/network.ts`, `src/stores/docker.ts`, `src/stores/ops.ts`, `src/composables/useMonitorPolling.ts`, `src/components/layout/WorkbenchShell.vue`, and `src/components/connections/ConnectionsPane.vue` (`openProfile`) to switch snapshots via `activateSession` instead of clearing cached host telemetry.
  - **Regression tests**: added `tests/sessionStatePersistence.test.ts` (4 unit tests covering LRU eviction, SFTP cache isolation, and monitor/process/network/docker/ops state restoration) and `e2e/workbench.spec.ts` (`preserves terminal, SFTP, composer draft, and monitor state when duplicating and switching sessions`).
- Scope limits preserved honestly: `e2e/workbench.spec.ts` runs against Chromium with controlled Pinia fixtures and mocked `__TAURI_INTERNALS__` handlers; live SSH end-to-end verification in `e2e/live-ssh.spec.ts` requires a running WebView2 CDP desktop session and live SSH target.

| Check | Command | Result |
| --- | --- | --- |
| Version sync | `pnpm version:check` | Passed (`0.1.7`) |
| ESLint | `pnpm lint` | Passed (0 warnings) |
| TypeScript | `pnpm typecheck` | Passed |
| Frontend unit tests | `pnpm test` | Passed, 30 files and 115 tests (`tests/sessionStatePersistence.test.ts`: 4) |
| Production bundle | `pnpm build` | Passed (existing Vite >500 kB chunk-size warning retained) |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Rust Clippy | `cargo clippy --workspace --all-targets -- -D warnings` | Passed (0 warnings) |
| Rust workspace tests | `cargo test --workspace --offline` | Passed, 76 tests (`filex_contracts`: 0, `filex_core`: 17, `filex_credentials`: 3, `filex_desktop_lib`: 34, `filex_desktop`: 0, `filex_local_terminal`: 4, `filex_ssh`: 6, `filex_storage`: 12) |
| Workbench Playwright E2E | `pnpm exec playwright test e2e/workbench.spec.ts` | Passed, 32 tests (`e2e/live-ssh.spec.ts` excluded without live WebView2 CDP) |
| Diff hygiene | `git diff --check` | Passed |

## 2026-11-16 — Clipboard file copy/paste upload & folder letter typeahead navigation

- Scope: added `docs/adr/ADR-0031-clipboard-upload-and-typeahead-navigation.md` and updated `docs/PRODUCT_DESIGN.md`, `docs/UX_DESIGN.md`, and `docs/ROADMAP.md` (`Phase 5.8`):
  - **Clipboard File Copy/Paste Upload (`Ctrl+C` / `Ctrl+V`)**: added `ClipboardFileSnapshot` and `ClipboardFileWriteResult` contracts (`crates/filex-contracts/src/lib.rs`, `src/types/contracts.ts`), native OS file-list clipboard backend (`src-tauri/src/clipboard_files.rs`, registered in `src-tauri/src/lib.rs` with Windows `CF_HDROP`, macOS `NSPasteboard`, and Linux Wayland/X11 URI list handlers plus `canonical_local_entry` validation and clipboard sequence arbitration), typed `src/api/domain/clipboardFilesApi.ts`, pure domain helpers `src/domain/fileClipboard.ts`, `src/stores/fileClipboard.ts`, shared `src/composables/useFileUploadQueue.ts`, `FileContextMenu.vue` copy/paste upload menu items, and `zh-CN`/`en-US` localization across `FileBrowserPanel.vue` and `InspectorPane.vue`.
  - **Folder Letter/Prefix Typeahead & Keyboard Navigation**: added `src/domain/fileTypeahead.ts` and shared `src/composables/useFilePaneKeyboard.ts` (case-insensitive prefix matching, repeated single-letter cycling across directories and files, rapid multi-letter refinement, input-focus guards, Up/Down row selection, virtualized scroll-into-view via `VirtualList.vue` `scrollToIndex`, and live `.file-typeahead-pill` status feedback).
- Visual review: inspected `test-results/file-typeahead-1440-dark.png` (1440 × 900 dark theme) and `test-results/file-clipboard-upload-960-light.png` (960 × 640 light theme) showing clean `.file-typeahead-pill` placement over scrolled virtualized rows, visible paste-upload toast and transfer drawer queue items, and zero horizontal page overflow (`scrollWidth <= viewportWidth`).
- Scope limits preserved honestly: Windows `CF_HDROP` wide-layout encoding, URI list parsing, and path normalization were verified via Rust unit tests on Windows, while live macOS `NSPasteboard` and Linux `wl-paste`/`xclip` desktop runtime execution require native macOS/Linux verification hosts; Playwright E2E tests ran with controlled Pinia fixtures and mocked `__TAURI_INTERNALS__` handlers (`e2e/live-ssh.spec.ts` requires a live WebView2 CDP session, and a pre-existing concurrent WIP test on remote tree paths was outside the targeted filter).

| Check | Command | Result |
| --- | --- | --- |
| ESLint | `pnpm lint` | Passed (0 warnings) |
| TypeScript | `pnpm typecheck` | Passed |
| Frontend unit tests | `pnpm test` | Passed, 30 files and 115 tests (`tests/fileClipboardUpload.test.ts`: 3, `tests/fileTypeahead.test.ts`: 5) |
| Production bundle | `pnpm build` | Passed (`18.73s`; existing Vite >500 kB chunk-size warning retained) |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Rust Clippy | `cargo clippy --workspace --all-targets -- -D warnings` | Passed (0 warnings) |
| Rust workspace tests | `cargo test --workspace` | Passed, 76 tests (`filex_core`: 17, `filex_credentials`: 3, `filex_desktop_lib`: 34 incl. 5 `clipboard_files` tests, `filex_local_terminal`: 4, `filex_ssh`: 6, `filex_storage`: 12; `filex_contracts`: 0, `filex_desktop`: 0) |
| Targeted Playwright E2E | `npx playwright test e2e/workbench.spec.ts -g "locates folders and files\|supports Ctrl\+C and Ctrl\+V\|exposes the keyboard-accessible file menu"` | Passed, 3 tests |
| Diff hygiene | `git diff --check` | Passed |

## 2026-11-15 — Phases B1–B4, C1–C4 & D implementation and acceptance

- Scope: completed the sequenced capability additions from `docs/FILETERM_FEATURE_REVIEW_AND_FILEX_PLAN.md`:
  - **B1 (Local Terminal)**: added `crates/filex-local-terminal` + `src-tauri/src/local_terminal.rs` + `localTerminalApi.ts` + `LocalTerminalDialog.vue` for allowlisted local PTY shells (`sessionKind: 'local'`), separated from SSH credentials and remote monitoring collectors.
  - **B2 (Explicit Elevated File Access)**: added `src-tauri/src/elevated_access.rs` + `privilegeApi.ts` + `src/stores/privilege.ts` + `ElevatedAccessDialog.vue` with zeroized secret lease memory, per-operation session revalidation, TTL countdown, amber elevated indicator badges, and manual/disconnect revocation.
  - **B3 (Central Key & Proxy Libraries)**: added `src-tauri/src/key_proxy_library.rs` + `keysApi.ts` / `proxiesApi.ts` + `src/stores/{keys,proxies}.ts` + `KeyAndProxyLibraryDialog.vue` with OpenSSH key metadata/fingerprint inspection, profile reference binding/rotation, validated SOCKS5 / HTTP CONNECT proxy profiles, and OS-credential-only secret references.
  - **B4 (Per-Profile Command History & Optional Composer)**: added `src-tauri/src/command_history.rs` + `commandHistoryApi.ts` + `CommandInputBar.vue` with bounded 200-entry SQLite persistence per profile, credential/secret exclusion filters, and a compact composer hidden by default.
  - **C1 (Remote Content Encoding)**: added `encoding_rs`-backed `src-tauri/src/text_encoding.rs` supporting UTF-8, UTF-16LE/BE, GBK/GB18030, Big5, Shift-JIS, EUC-JP, EUC-KR, and Windows-1252 with strict unmappable character rejection.
  - **C2 (Remote-to-Remote SFTP Relay)**: added `src-tauri/src/remote_relay.rs` + updated `TransferDialog.vue` & `FileBrowserPanel.vue` for two-endpoint `remote_to_remote` transfers streaming through local workstation memory without local disk staging or server-to-server claims, with explicit endpoint confirmation.
  - **C3 (Restart-Safe Resume)**: added `src-tauri/src/transfer_resume.rs` and SQLite checkpoint columns distinguishing `safe_to_resume`, `restart_from_beginning`, `identity_changed`, and `not_applicable` states.
  - **C4 (Path Bookmarks & Transfer History)**: added `src-tauri/src/path_bookmarks.rs` + `bookmarksApi.ts` + `src/stores/bookmarks.ts` + `FileBrowserPanel.vue` + active-vs-history transfer filtering in `TaskDrawer.vue`.
  - **D (Workbench Overview, Unified Activity Center & Bounded Remote Jobs)**: added `crates/filex-ssh` streaming exec (`open_exec_stream` + `ExecControl`), `src-tauri/src/remote_jobs.rs` (fixed preset jobs, 4 active jobs/session limit, 256 KiB UTF-8 ring buffer, distinct `SIGINT` cancel vs `SIGTERM`/`SIGKILL` terminate, `outcome_uncertain` on session loss, shutdown cleanup), `remoteJobsApi.ts`, `src/stores/remoteJobs.ts`, `OverviewDialog.vue`, and unified `TaskDrawer.vue` activity center (`all`, `transfers`, `jobs`, `tunnels`, `events`) with an inline detail/output pane preserving the active terminal.
- Visual review: inspected `test-results/remote-relay-dialog-1440.png`, `test-results/overview-1440-dark.png`, `test-results/activity-960-light.png`, and `test-results/overview-960-light.png` across 1440 × 900 dark and 960 × 640 light viewports with zero clipping, readable contrast, clear two-endpoint disclosure, and zero horizontal overflow (`scrollWidth <= viewportWidth`).
- Scope limits preserved honestly: live remote multi-OS SSH targets (real Linux/macOS/Windows hosts for private-key/Agent auth, ProxyJump routes, tunnels, relay transfers, and remote jobs), `e2e/live-ssh.spec.ts` (requires live WebView2 CDP), Phase E (read-only CLI/MCP bridge), and Phase F (non-SSH protocols) remain separate gated verification or future delivery phases.

| Check | Command | Result |
| --- | --- | --- |
| Version sync | `pnpm version:check` | Passed (`0.1.7`) |
| ESLint | `pnpm lint` | Passed (0 warnings) |
| TypeScript | `pnpm typecheck` | Passed |
| Frontend unit tests | `pnpm test` | Passed, 27 files and 103 tests |
| Production bundle | `pnpm build` | Passed (existing Vite >500 kB chunk-size warning retained) |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Rust Clippy | `cargo clippy --workspace --all-targets -- -D warnings` | Passed (0 warnings) |
| Rust workspace tests | `cargo test --workspace --offline` | Passed, 71 tests (`filex-core`: 17, `filex-credentials`: 3, `filex-desktop-lib`: 29, `filex-local-terminal`: 4, `filex-ssh`: 6, `filex-storage`: 12; `filex-contracts`: 0, `filex-desktop`: 0) |
| Workbench Playwright E2E | `pnpm exec playwright test e2e/workbench.spec.ts` | Passed, 29 tests (controlled fixture & mock stores; `e2e/live-ssh.spec.ts` excluded without live WebView2 CDP) |
| Diff hygiene | `git diff --check` | Passed |

## 2026-11-14 — v0.1.7 release preparation

- Scope: adapted `St0ff3l/fileterm` terminal adapters for `@xterm/xterm@5.5.0`: added `TerminalLogColorizer` (`src/domain/terminalLogColorizer.ts`) for normal-buffer semantic log highlighting while skipping alternate-screen TUIs and preserving explicit remote ANSI colors, added `registerTerminalSelectionRenderer` / `registerTerminalForegroundAdapter` / `registerTerminalBufferRenderRecovery` / `pulseTerminalFontMetrics` (`src/domain/terminalAdapters.ts`) so `.xterm-decoration-top` inline selection backgrounds no longer hide adjacent characters, wired `document.fonts` `loadingdone` metric refresh and `连接主机...` / `连接主机成功` banner lifecycle in `TerminalPane.vue`, migrated legacy monospace font defaults in TypeScript and Rust (`crates/filex-core/src/lib.rs`), and synchronized workspace manifests and `Cargo.lock` to `0.1.7`.
- Visual review: inspected `test-results/terminal-color-and-selection-1440.png` and `test-results/terminal-selection-and-tree-1440.png` at 1440 × 900 in light theme, verifying `Last login` semantic coloring, strict `docker ps` column alignment, and unobstructed `:v4` rendering next to selected `.1.0`.

| Check | Command | Result |
| --- | --- | --- |
| Version sync | `pnpm version:check` | Passed (`0.1.7`) |
| Release notes | `node scripts/release-notes.mjs v0.1.7` | Passed |
| ESLint | `pnpm lint` | Passed (0 warnings) |
| TypeScript | `pnpm typecheck` | Passed |
| Frontend unit tests | `pnpm test` | Passed, 18 files and 80 tests |
| Production bundle | `pnpm build` | Passed (`11.80s`; existing Vite >500 kB chunk-size warning retained) |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Rust locked check | `cargo check --workspace --locked` | Passed |
| Rust Clippy | `cargo clippy --workspace --all-targets -- -D warnings` | Passed |
| Rust workspace tests | `cargo test --workspace --locked` | Passed, 37 tests (`filex-core`: 10, `filex-credentials`: 2, `filex-desktop-lib`: 15, `filex-ssh`: 4, `filex-storage`: 6; `filex-contracts`: 0; `filex-desktop`: 0) |
| Workbench Playwright E2E | `pnpm exec playwright test e2e/workbench.spec.ts` | Passed, 22 tests (`35.9s`) |
| Diff hygiene | `git diff --check` | Passed |

## 2026-11-14 — v0.1.6 release preparation

- Scope: fixed terminal drag-selection UX (stopped auto-opening the context menu on left `pointerup`, suppressed click reticle on active selections, added `Ctrl+Shift+C`/`Ctrl+Shift+V` and selection-aware `Ctrl+C`, aligned `.xterm` ligature/kerning rules, and removed stale `20 px` footer height clipping on `.terminal-pane-status`), fixed empty initial remote/local `DirectoryTree` ancestors via `missingAncestorDirectories` and `syncTreePath`, added Vitest + Playwright regression coverage, and synchronized workspace manifests and `Cargo.lock` to `0.1.6`.
- Visual review: inspected `test-results/terminal-selection-and-tree-1440.png` at 1440 × 900 in light theme, confirming unobstructed terminal text selection, crisp cursor visibility, unclipped quick-ops buttons, and populated `/` -> `/root` directory tree entries on first connect.

| Check | Command | Result |
| --- | --- | --- |
| Version sync | `pnpm version:check` | Passed (`0.1.6`) |
| Release notes | `node scripts/release-notes.mjs v0.1.6` | Passed |
| ESLint | `pnpm lint` | Passed (0 warnings) |
| TypeScript | `pnpm typecheck` | Passed |
| Frontend unit tests | `pnpm test` | Passed, 17 files and 78 tests |
| Production bundle | `pnpm build` | Passed (existing Vite >500 kB chunk-size warning retained) |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Rust locked check | `cargo check --workspace --locked` | Passed |
| Rust Clippy | `cargo clippy --workspace --all-targets -- -D warnings` | Passed |
| Rust workspace tests | `cargo test --workspace --locked` | Passed, 37 tests (`filex-core`: 10, `filex-credentials`: 2, `filex-desktop-lib`: 15, `filex-ssh`: 4, `filex-storage`: 6; `filex-contracts`: 0; `filex-desktop`: 0) |
| Workbench Playwright E2E | `pnpm exec playwright test e2e/workbench.spec.ts` | Passed, 21 tests |
| Diff hygiene | `git diff --check` | Passed |

## 2026-11-14 — v0.1.5 release preparation

- Scope: completed Phase 5.6 terminal formatting/CSP fidelity (`dangerousDisableAssetCspModification: ["style-src"]`, static `.xterm-rows` formatting fallback, `COLORTERM=truecolor` / `LANG=C.UTF-8` PTY env, clicked-cell cursor/selection indicators, unselected right-click Paste/Select All), removed `CommandInputBar`, collapsed the monitoring sidebar (`hostPanelOpen: false`) into an expanded footer strip with clickable popups (`MonitorDetailsDialog` including Overview & Disks plus Process right-click signal actions, `DockerDialog`, `OpsDetailsDialog`), updated `e2e/workbench.spec.ts` / `e2e/live-ssh.spec.ts`, and synchronized workspace manifests and `Cargo.lock` to `0.1.5`.
- Visual review: inspected `docker-modal-dark-1440.png`, `ops-modal-light-960-font20.png`, `terminal-context-menu-1440.png`, and `monitor-details-process-1440.png` across 1440 × 900 dark and 960 × 640 light (`uiFontSize: 20`) viewports with zero horizontal/viewport overflow.

| Check | Command | Result |
| --- | --- | --- |
| Version sync | `pnpm version:check` | Passed (`0.1.5`) |
| Release notes | `node scripts/release-notes.mjs v0.1.5` | Passed |
| ESLint | `pnpm lint` | Passed (0 warnings) |
| TypeScript | `pnpm typecheck` | Passed |
| Frontend unit tests | `pnpm test` | Passed, 17 files and 77 tests (`3.74s`) |
| Production bundle | `pnpm build` | Passed (`11.38s`; existing Vite >500 kB chunk-size warning retained) |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Rust locked check | `cargo check --workspace` | Passed |
| Rust Clippy | `cargo clippy --workspace --all-targets -- -D warnings` | Passed |
| Rust workspace tests | `cargo test --workspace --locked` | Passed, 37 tests (`filex-core`: 10, `filex-credentials`: 2, `filex-desktop-lib`: 15, `filex-ssh`: 4, `filex-storage`: 6; `filex-contracts`: 0; `filex-desktop`: 0) |
| Workbench Playwright E2E | `pnpm exec playwright test e2e/workbench.spec.ts` | Passed, 20 tests (`30.9s`); `e2e/live-ssh.spec.ts` updated & typechecked, excluded in standalone Chromium (requires live WebView2 CDP on `127.0.0.1:9222`) |
| Diff hygiene | `git diff --check` | Passed |

## 2026-11-14 — v0.1.4 release preparation

- Scope: synchronized workspace manifests and `Cargo.lock` to `0.1.4`, updated `CHANGELOG.md` release notes, and verified all pending pre-release changes (`follow-terminal` default selection, file-entry icon visual hierarchy, and the Arco Design workbench visual system refresh).

| Check | Command | Result |
| --- | --- | --- |
| Version sync | `pnpm version:check` | Passed (`0.1.4`) |
| Release notes | `node scripts/release-notes.mjs v0.1.4` | Passed |
| ESLint | `pnpm lint` | Passed (0 warnings) |
| TypeScript | `pnpm typecheck` | Passed |
| Frontend unit tests | `pnpm test` | Passed, 17 files and 73 tests |
| Production bundle | `pnpm build` | Passed (existing Vite >500 kB chunk-size warning retained) |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Rust locked check | `cargo check --workspace --locked` | Passed |
| Rust workspace tests | `cargo test --workspace --locked` | Passed, 34 tests (`filex-core`: 10, `filex-credentials`: 2, `filex-desktop-lib`: 12, `filex-ssh`: 4, `filex-storage`: 6; `filex-contracts`: 0) |
| Rust Clippy | `cargo clippy --workspace --all-targets -- -D warnings` | Passed |
| Workbench Playwright E2E | `pnpm exec playwright test e2e/workbench.spec.ts` | Passed, 19 tests (28.6s); `e2e/live-ssh.spec.ts` excluded in standalone Chromium |
| Diff hygiene | `git diff --check` | Passed |

## 2026-11-14 — Arco Design workbench visual system refresh

- Scope: unified Arco Design dark/light tokens (`src/styles/theme.css`), workbench layout/control/tab/table/form/dialog/popover/toast/context-menu styling (`src/styles/workbench.css`), button & header-icon standardization and close-button cleanup across dialogs, settings, terminal tabs/menus, file dialogs, inspector panels, and sidebar panes (`src/components/dialogs/`, `src/components/settings/`, `src/components/terminal/`, `src/components/files/FileBrowserPanel.vue`, `src/components/inspector/InspectorPane.vue`, `src/components/connections/`), and UX token specification updates (`docs/UX_DESIGN.md`).
- Visual fixes verified during inspection: removed dialog entry `transform` from `arco-dialog-in` to prevent mid-animation bounding-box drift, eliminated `opacity: 0` fade bleed-through on popovers/context menus/toasts, added `border: 0; padding: 0;` to `.terminal-tab-close` / `.editor-tab-close` and `appearance: none;` to `.monitor-details-tabs button`, disambiguated `PermissionDialog` header close (`settings.close`) vs footer cancel `aria-label`, and tuned light-mode `--fill-subtle` contrast (`220 14% 95%`).

| Check | Command | Result |
| --- | --- | --- |
| ESLint | `pnpm lint` | Passed (0 warnings) |
| TypeScript | `pnpm typecheck` | Passed |
| Version sync | `pnpm version:check` | Passed (`0.1.3`) |
| Unit test suite | `pnpm test` | Passed, 17 files and 73 tests |
| Production build | `pnpm build` | Passed (existing Vite >500 kB chunk-size warning retained) |
| Workbench Playwright E2E | `pnpm exec playwright test e2e/workbench.spec.ts` | Passed, 19 tests (30.4s); `e2e/live-ssh.spec.ts` not run in standalone Chromium (requires live WebView2 CDP on `127.0.0.1:9222`) |
| Diff hygiene | `git diff --check` | Passed |
| Screenshot review | `test-results/*.png` after final CSS/UI edit | Inspected `quick-connection-recent-1440.png`, `terminal-context-menu-1440.png`, `file-context-menu-1440.png`, `file-context-permission-1440.png`, `monitor-details-process-1440.png`, `monitor-details-network-light-960-font20.png`, `assistant-settings-light-960-font20.png`, `assistant-panel-light-960-font20.png`, `terminal-theme-picker-light-960.png`, and `update-available-dark-1440.png` |

## 2026-11-14 — file-entry icon visual hierarchy

- Scope: shared file/folder icon classification and theme-aware category color treatment in the bottom local/remote file browser, directory tree and legacy inspector file view.
- Design boundary: retains the existing dense row geometry and Lucide outline language; categories remain distinguishable by icon shape, adjacent filename and Type text rather than color alone.
- Automated evidence: `tests/fileVisualKind.test.ts` covers folders, symlinks, compound archives, extensionless configuration files, source/data/media/document/database/key/executable categories and case-insensitive matching.
- `pnpm typecheck`, `pnpm lint` and `pnpm build` passed. The production build retains the existing large-chunk advisory.
- `pnpm test` passed 17 files and 73 tests, including the new file-visual classifier cases. The existing Playwright file-menu workflow passed unchanged at 1440 × 900 and 960 × 640.
- A temporary 15-entry visual fixture was inspected at 1440 × 900 in dark and light themes. Folder, symlink, code, structured data, configuration, archive, image, audio, video, document, spreadsheet, database, key, executable and generic treatments remained legible with the existing 26 px row density; the fixture was removed after capture.

## 2026-11-14 — follow-terminal default selection

Aligned the safe-settings defaults and missing-field migration on both the TypeScript/browser and Rust/SQLite paths so Follow terminal is selected for new installations and legacy settings that never recorded a preference. An explicitly saved `false` remains unchanged.

| Check | Command | Result |
| --- | --- | --- |
| Targeted settings unit test | `pnpm exec vitest run tests/settings.test.ts` | Passed, 8 tests |
| Full frontend unit suite | `pnpm test` | Passed, 17 files and 71 tests |
| TypeScript | `pnpm typecheck` | Passed |
| Lint | `pnpm lint` | Passed with zero warnings |
| Production build | `pnpm build` | Passed; existing large-chunk advisory only |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Rust core tests | `cargo test -p filex-core` | Passed, 10 tests plus doc tests |

## 2026-11-13 — v0.1.3 directory navigation, terminal focus and update prompting

Added directory-only lazy trees for local and remote file panes, canonical remote listing paths, editable path fields, explicit terminal input focus/cursor states and bounded simple-POSIX-`cd` fallback tracking. Automatic signed-update checks now open the highest in-app modal for every unsuppressed version and best-effort restore/show/focus the desktop window. Close, Escape, outside-click, Cancel and Skip persist only the displayed version; a later version clears the suppression and prompts again.

| Check | Command | Result |
| --- | --- | --- |
| Version consistency | `pnpm version:check` | Passed at `0.1.3` |
| TypeScript | `pnpm typecheck` | Passed |
| Lint | `pnpm lint` | Passed with zero warnings |
| Unit tests | `pnpm test` | 16 files, 56 tests passed |
| Production build | `pnpm build` | Passed; existing large-chunk advisory only |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Rust compile | `cargo check --workspace` | Passed |
| Rust tests | `cargo test --workspace` | 39 tests passed plus doc tests |
| Rust Clippy | `cargo clippy --workspace --all-targets -- -D warnings` | Passed |
| Browser E2E | `pnpm exec playwright test e2e/workbench.spec.ts` | 19/19 passed |

The update E2E inspected the modal at 1440 × 900 dark theme and 960 × 640 light theme with enlarged text, verified focus trapping, bounded layout, progress rendering, Cancel suppression and persisted skipped-version state. The live SSH/WebView2 test remains host-gated and was not claimed because no CDP endpoint was available at `127.0.0.1:9222`.

## 2026-11-12 — v0.1.2 signed GitHub and CNB release published

Published FILEX `v0.1.2` from tag commit `997bdd4eb2f168a21e2fdcd1a34e2b54d237cf35`. The tag-triggered [Release workflow](https://github.com/chenarmy/FILEX/actions/runs/43058030675) completed every job successfully:

| Check | Result |
| --- | --- |
| Windows build | Signed NSIS and MSI assets passed |
| Linux build | Signed AppImage and DEB assets passed |
| macOS build | ARM64 DMG and signed updater app bundle passed |
| Updater key proof | Private/public key pairing challenge passed before packaging |
| GitHub publication | Public, non-draft, non-prerelease, marked Latest |
| GitHub asset gate | Exact 12 assets, detached signatures and signed version passed |
| CNB mirror | All 12 assets, tag and mirrored updater feed passed verification |

The first release attempts exposed a GitHub Ubuntu runner dependency-source problem: the default `azure.archive.ubuntu.com` download stalled, while switching to `archive.ubuntu.com` failed DNS in the runner. The release workflow now probes three trusted Ubuntu mirrors over bounded requests, writes the first reachable mirror, and enforces 300-second update and 600-second install limits. The final run used that fix and completed all Linux packaging and verification.

Independent post-publication checks:

- GitHub release contains exactly 12 assets and `latest.json`.
- GitHub and CNB manifests both report version `0.1.2` and identical eight-platform signatures and release notes.
- Every GitHub platform URL uses `github.com/chenarmy/FILEX/releases/download/v0.1.2/`.
- Every CNB platform URL uses `cnb.cool/chenarmy/FILEX/-/releases/download/v0.1.2/`.
- The repository working tree was clean after the release commit and tag push.

Packaged installation of `0.1.2` over the previously installed signed `0.1.1` build remains a separate cross-platform acceptance step and is not claimed by this publication record.

## 2026-11-11 — file context menu, recursive permissions and managed external editing

Expanded the bottom file browser with a keyboard-accessible context menu, native multi-file/folder upload selection, new file and folder creation, recursive owner/group/other permissions, bounded recursive quick delete, and file-open/editing preferences. The fixed 480 px browser-height ceiling was removed; pointer and keyboard resizing now use the available center-column height, and the persisted height may exceed the old limit.

Successful quick connections now remain visible in both the Connections view and Recent view for the lifetime of their transient session. They are grouped as “Quick connections,” update last-connected time after password authentication, select the matching terminal tab, and are cleared with the in-memory quick profile; no profile or credential metadata is newly persisted.

Opening a remote file with the OS association or a selected external executable now creates a 32 MiB-bounded app-owned copy and a server-side managed edit session. FILEX watches stable local saves, verifies the expected remote SHA-256 revision, writes a sibling temporary remote file, preserves permissions, and atomically replaces the original. A concurrent remote writer changes the state to a visible conflict and prevents automatic upload. Quick delete and recursive permission edits pre-scan at most 5,000 entries and 16 levels and do not follow symbolic links.

| Check | Command | Result |
| --- | --- | --- |
| TypeScript | `pnpm typecheck` | Passed |
| Lint | `pnpm lint` | Passed with zero warnings |
| Unit tests | `pnpm test` | Passed: 14 files, 51 tests |
| Front-end build | `pnpm build` | Passed; existing Monaco/main chunk-size warnings remain |
| Browser E2E | `pnpm exec playwright test e2e/workbench.spec.ts` | Passed: 19 scenarios with no page, console or failed-request errors |
| Real SSH E2E | dedicated WebView2 CDP run | Passed: quick connect, terminal search, SFTP, monitor, new file, recursive chmod, external-editor auto-upload, remote-conflict protection and recursive delete |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Rust workspace tests | `cargo test --workspace --locked` | Passed: 33 tests, including permission-scope and tall-browser settings coverage |
| Rust lint | `cargo clippy --workspace --all-targets -- -D warnings` | Passed |

The real SSH pass finished with 13 named stages: `workbench-visible`, `quick-connect-submitted`, `password-submitted`, `ssh-connected`, `quick-connection-visible-in-navigation`, `terminal-marker-search-pass`, `terminal-accessibility-pass`, `sftp-listing-pass`, `monitor-sampled`, `file-create-and-recursive-permissions-pass`, `external-editor-conflict-pass`, `external-editor-autosync-pass`, and `quick-recursive-delete-pass`. It recorded zero page errors, console errors or failed requests.

Evidence frames:

- `test-results/file-context-menu-1440.png`
- `test-results/file-context-menu-960x640.png`
- `test-results/file-context-permission-1440.png`
- `test-results/quick-connection-recent-1440.png`
- `test-results/live-ssh-connected-files-monitor-1280x800.png`

The native file/folder picker itself is a system modal and was not driven by this automated pass; its typed desktop boundary, menu triggers and selected-path upload queue were covered by compile/unit checks and the existing transfer path. External-editor launch and automatic upload were verified on Windows against the live SSH target; macOS/Linux executable launch still requires platform acceptance.

## 2026-11-11 — automatic signed update discovery

Adapted the GITBX update cadence to FILEX without importing GITBX endpoints, storage keys, copy or transport logic. The workbench now shares one update state across startup scheduling, the context-bar update entry, Settings → Updates and the update dialog.

The implementation adds a non-blocking 3.5-second startup check, 30-minute periodic checks and foreground-return throttling. The first discovery opens a bounded, keyboard-contained update dialog; later discoveries expose a persistent update button. A skipped version and the last successful check time use the FILEX-specific `filex.update-preferences.v1` local preference. Background failures do not show notifications or advance the success timestamp. Download progress, cancellation, version revalidation and explicit installation continue through the typed maintenance facade and Rust updater commands.

| Check | Command | Result |
| --- | --- | --- |
| TypeScript | `pnpm typecheck` | Passed |
| Lint | `pnpm lint` | Passed with zero warnings |
| Unit tests | `pnpm test` | Passed: 14 files, 50 tests |
| Front-end build | `pnpm build` | Passed; existing Monaco/main chunk-size warnings remain |
| Browser E2E | `pnpm test:e2e -- e2e/workbench.spec.ts` | Passed: 15 scenarios with no page, console or failed-request errors |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Rust tests | `cargo test --workspace` | Passed: 30 tests |
| Rust lint | `cargo clippy --workspace --all-targets -- -D warnings` | Passed |

The controlled browser scenario verified the persistent update entry, first-discovery dialog, initial close-button focus, Shift+Tab focus containment, release notes, Later focus restoration, 50% download state, 960 × 640 light theme with 20 px text, no page overflow, Skip this version and persisted skip state.

Evidence frames:

- `test-results/update-available-dark-1440.png`
- `test-results/update-download-light-960-font20.png`

The currently installed FILEX 0.1.0 predates this logic, so it still requires one manual update to a build containing this slice. Live automatic discovery and installation against a separately published newer signed version remain packaged-release acceptance work and are not claimed here.

## 2026-11-11 — v0.1.1 signed GitHub and CNB release published

Published FILEX `v0.1.1` from commit `c09e0543d5b129ac50ef57fda82b95f7389d9444`. The unpublished local `v0.1.1` tag from the interrupted prior attempt was moved to the final verified commit only after confirming that no remote tag existed.

The tag-triggered release workflow completed successfully:

| Check | Result |
| --- | --- |
| Release workflow | [Run 42852029839](https://github.com/chenarmy/FILEX/actions/runs/42852029839) completed with every job successful |
| Windows build | Signed NSIS and MSI build passed |
| Linux build | Signed AppImage and DEB build passed |
| macOS build | Signed ARM64 DMG and updater app bundle build passed |
| Updater key proof | Private/public key pairing challenge passed before packaging |
| GitHub asset gate | Detached signatures and signed versions passed for the exact 12-asset set |
| GitHub release | [FILEX v0.1.1](https://github.com/chenarmy/FILEX/releases/tag/v0.1.1) is public, not a draft or prerelease, and marked Latest |
| CNB mirror | All 12 assets, CNB release tag and mirrored updater feed passed verification |

Observed update-source state:

| Feed | Version | Platforms | URL result |
| --- | --- | --- | --- |
| GitHub latest | `0.1.1` | Linux AppImage/DEB, macOS ARM64 app/DMG, Windows NSIS/MSI | GitHub release-download URLs verified |
| CNB latest | `0.1.1` | Same eight update targets | All asset URLs rewritten to `https://cnb.cool/chenarmy/FILEX/-/releases/download/v0.1.1/`; no GitHub asset URLs remained |

The published assets are:

- `FILEX_0.1.1_amd64.AppImage` and `.sig`
- `FILEX_0.1.1_amd64.deb` and `.sig`
- `FILEX_0.1.1_aarch64.app.tar.gz` and `.sig`
- `FILEX_0.1.1_aarch64.dmg`
- `FILEX_0.1.1_x64-setup.exe` and `.sig`
- `FILEX_0.1.1_x64_en-US.msi` and `.sig`
- `latest.json`

Signed installation over an older installed FILEX build remains a separate packaged-update acceptance step and is not claimed by this publication entry.

## 2026-11-11 — complete monitoring views and session isolation

Completed the monitoring-detail continuation with an explicit All interfaces view, per-interface endpoint narrowing, safe POSIX process start times, and active-session isolation. Network data now opens unfiltered, while selecting an interface adds its state, addresses, MTU and cumulative counters and retains wildcard listeners. Process and network stores clear when their owning session changes and discard late responses from the previous session; the dialog also closes immediately when the active session changes.

The controlled browser fixture opened Network from a connected session, verified all three fixture endpoints in All interfaces mode, switched to `eth1`, selected a network record for details, opened the route table, switched to Processes and verified safe metadata including start time, then repeated the network workflow at 960 × 640 in light theme with a 20 px UI font. It also switched the active session and verified that the dialog closed.

| Check | Command | Result |
| --- | --- | --- |
| TypeScript | `pnpm typecheck` | Passed |
| Lint | `pnpm lint` | Passed with zero warnings |
| Unit tests | `pnpm test` | Passed: 12 files, 39 tests |
| Front-end build | `pnpm build` | Passed; existing Monaco/main chunk-size warnings remain |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Rust tests | `cargo test --workspace` | Passed: 30 tests |
| Rust lint | `cargo clippy --workspace --all-targets -- -D warnings` | Passed |
| Browser E2E | `pnpm test:e2e -- e2e/workbench.spec.ts` | Passed: 14 scenarios with no page, console or failed-request errors |

Evidence frames:

- `test-results/monitor-details-network-all-1440.png`
- `test-results/monitor-details-network-detail-1440.png`
- `test-results/monitor-details-routes-1440.png`
- `test-results/monitor-details-process-1440.png`
- `test-results/monitor-details-network-light-960-font20.png`

The browser fixture replaces typed store actions with deterministic session data and therefore does not claim live SSH transport accuracy. Live Linux and Windows collector verification and macOS network inspection remain pending.

## 2026-11-10 — terminal interaction and full-screen layout hardening

Added a terminal-local selection/context menu for copy, copy-and-input, in-terminal search and local display clearing. The bounded in-memory command history now opens on a plain Alt double-tap and gives every row explicit insert, execute, copy and delete actions. Clipboard failures use the existing local notification surface, multiline copy-and-input retains paste protection, and neither selections nor history entries gain a persistence path.

The xterm pane now rejects an effectively proportional font at render time, retries after browser fonts settle, and re-fits through two animation frames before synchronizing the final columns and rows to the existing typed PTY resize facade. Session, connection-state, pane and font changes invalidate the previous resize signature so full-screen TTY programs receive the current geometry.

| Check | Command | Result |
| --- | --- | --- |
| TypeScript | `pnpm typecheck` | Passed |
| Lint | `pnpm lint` | Passed with zero warnings |
| Unit tests | `pnpm test` | Passed: 10 files, 35 tests; includes Alt double-tap bounds, proportional-font fallback and menu clamping |
| Front-end build | `pnpm build` | Passed with the existing large-chunk warnings |
| Browser E2E regression | `pnpm test:e2e -- e2e/workbench.spec.ts` | Passed: 13 scenarios, including the terminal context-menu flow, with no page, console or failed-request errors |
| Terminal-menu E2E | `pnpm exec playwright test e2e/workbench.spec.ts --grep "local terminal context menu"` | Passed; right-click menu was keyboard-focused, cleared locally and closed without page/console/request errors |
| Native debug build | `pnpm tauri build --debug --no-bundle` | Passed; produced `target/debug/filex-desktop.exe` |

Evidence frame: `test-results/terminal-context-menu-1440.png`.

Live SSH acceptance for selection actions and an interactive `top` resize remains pending on a disposable test host; this entry does not claim remote-platform visual parity.

## 2026-11-10 — v0.1.0 signed GitHub release published

Published the first signed FILEX release from tag `v0.1.0` at commit `f34822a6d4971c1be3a0b95427a6ca7198f731fa`:

- Generated a FILEX-specific Tauri updater key pair and proved the configured private key and `FILEX_UPDATER_PUBLIC_KEY` variable match with the workflow's signed-version challenge. The private key remains outside the repository.
- Embedded the validated public key into release-only Tauri configuration before packaging; ordinary source configuration still contains no private key material.
- Built and signed Windows NSIS/MSI, Linux AppImage/DEB and macOS updater artifacts. All three platform build jobs passed.
- Normalized draft updater URLs to immutable `v0.1.0` GitHub download URLs, then passed the exact 12-asset, detached-signature and signed-version gate before publishing.
- Published [FILEX v0.1.0](https://github.com/chenarmy/FILEX/releases/tag/v0.1.0) as a non-draft, non-prerelease GitHub release. The release contains the expected 12 assets: five signed updater artifacts, five detached signatures, the macOS DMG and `latest.json`.

Remote evidence:

| Check | Result |
| --- | --- |
| Release workflow | [Run 42651574217](https://github.com/chenarmy/FILEX/actions/runs/42651574217) built all three platforms and published the GitHub release |
| Windows package job | Passed |
| Linux package job | Passed |
| macOS package job | Passed |
| GitHub verification/publish job | Passed the asset, signature, manifest and version gates |
| Published release | `draft=false`, `prerelease=false`, published at `2026-11-09T16:13:56Z` |
| Published assets | 12 assets with canonical `https://github.com/chenarmy/FILEX/releases/download/v0.1.0/` URLs |
| CNB mirror workflow | [Run 42825338121](https://github.com/chenarmy/FILEX/actions/runs/42825338121) pushed the tag, published 12 assets and passed the mirrored feed verification |

The first CNB mirror attempts exposed invalid credential material and then a token without the required `repo-code:rw` scope. After the repository secret was replaced with a correctly scoped CNB access token, the dedicated mirror workflow pushed `v0.1.0`, uploaded the same 12 release assets, rewrote the updater URLs to the CNB release, and verified the mirrored manifest, detached signatures and signed version. Packaged install/update behavior on each platform remains pending and is not claimed by this entry.

## 2026-11-08 — release and updater delivery pipeline (implementation, publication pending)

Added a tag-driven release pipeline based on the GITBX delivery discipline without inheriting its identity, URLs or signing key:

- Synchronized package, Cargo workspace, Tauri and `Cargo.lock` versions with `pnpm version:check` / `pnpm version:set`.
- Added a versioned `CHANGELOG.md` release-note source and stable-tag version enforcement.
- Split manual installer drafts out of CI and added a release workflow that builds Windows NSIS/MSI, Linux AppImage/DEB and macOS DMG/updater artifacts as a draft.
- Added an exact 12-asset gate and Node-only Minisign verification of every updater asset, detached signature, trusted comment and signed version before the GitHub draft can become public.
- Added a pre-build challenge signature that proves the configured private key, public-key variable and Tauri signed-version behavior match before spending three-platform build time.
- Added a CNB release mirror that rewrites updater URLs, publishes the same signed bytes and verifies the mirrored feed.
- Added ordered GitHub/CNB stable update endpoints to the Rust updater builder and kept beta fail-closed until separately configured.
- Split update download from installer execution. The update check is bounded to 30 seconds, downloads report cumulative bytes and optional total size, only one download can run, and cancellation is available until signature verification completes and installation begins.
- Pinned workflow actions and added Windows Rust checks. Removed an unused Unix-only import that made the existing Linux Clippy gate fail.

Local evidence:

| Check | Result |
| --- | --- |
| Release script syntax | `node --check` passed for release, version, key, manifest and CNB scripts |
| Signed-fixture self-test | A temporary Tauri key pair signed a 12-asset synthetic release manifest; the key-pair challenge and full asset/signature verifier both passed, and the private key was deleted |
| Version gate | `pnpm version:check` passed at `0.1.0` |
| TypeScript | `pnpm typecheck` passed |
| Lint | `pnpm lint` passed with zero warnings |
| Unit tests | `pnpm test` passed: 9 files, 32 tests, including three Ed25519/Minisign verifier tests |
| Front-end build | `pnpm build` passed with the existing large-chunk warnings |
| Browser E2E | `pnpm test:e2e` passed 12 tests and skipped the credential-gated live SSH test |
| Rust workspace | `cargo test --workspace --locked` passed 28 tests, including updater endpoint, single-download and cancellation-state validation, using the alternate target directory |
| Rust lint | `cargo clippy --workspace --all-targets -- -D warnings` passed |
| Workflow syntax | `actionlint` passed for CI, release and both CNB mirror workflows |

This entry records the implementation-time state. The GitHub publication, key-pair checks and CNB mirroring were completed later and are recorded in the 2026-11-10 entry above. Packaged cross-platform update installation remains pending.

## 2026-11-08 — AI provider settings and conversation workbench

Implemented a GITBX-aligned assistant workbench without importing GITBX branding, repository context or autonomous execution:

- Settings → AI now owns provider presets, endpoint, model and API-key entry. OpenAI, DeepSeek, Gemini, Kimi, Qwen, Zhipu, MiniMax, OpenRouter, Ollama and custom OpenAI-compatible endpoints are available; model IDs remain manually editable.
- Provider tokens continue to use the OS credential store. Remote endpoints require a token; only `http` endpoints on `localhost`, `127.0.0.1` or `::1` can run keyless. A model-only request preserves the endpoint and credential reference, rejects active requests and resets external-data consent.
- The assistant panel now has a 360 px default width with a 300–520 px persisted, pointer- and keyboard-resizable range. It includes a conversation menu, provider/model picker, external-data disclosure, opt-in context drawer, empty-state prompts and a composer that sends on Enter and inserts a newline on Shift+Enter.
- Provider text is parsed into escaped Vue structures for headings, paragraphs, lists, emphasis, inline code and fenced code. No model text is injected as HTML. Code and command drafts expose copy-only actions and never expose Run, terminal-send or approval.
- The panel remains inside the viewport at 960×640 with the maximum 20 px UI font. The workbench flex container now prevents child min-content from pushing the right pane beyond the window.

Evidence frames:

- `test-results/assistant-panel-dark-1440.png`
- `test-results/assistant-settings-dark.png`
- `test-results/assistant-panel-light-960-font20.png`
- `test-results/assistant-settings-light-960-font20.png`

Final gates:

| Check | Command | Result |
| --- | --- | --- |
| Front-end unit tests | `pnpm test` | 8 files, 29 tests passed |
| Browser E2E | `pnpm test:e2e` | 12 passed; live-SSH fixture skipped without host credentials |
| Lint | `pnpm lint` | Passed with zero warnings |
| TypeScript | `pnpm typecheck` | Passed in strict mode |
| Production build | `pnpm build` | Passed; existing large-chunk warnings remain |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Rust workspace tests | `cargo test --workspace` with `CARGO_TARGET_DIR=C:\Users\Administrator\AppData\Local\Temp\filex-cargo-target` | 26 tests passed, including loopback-keyless policy, redaction and provider transport fixtures |
| Clippy | `cargo clippy --workspace --all-targets -- -D warnings` with the alternate target directory | Passed |

The repository `I:` volume reached zero bytes during the first Rust test link. Resolved absolute paths confirmed `I:\FILEX\target` as the generated cache; `cargo clean` removed 5.5 GiB, and remaining Rust checks used the `C:` temporary target above. No source files were removed.

Still open: a live request through a configured packaged Tauri WebView, retention behavior at each external provider, fixture coverage for streaming Markdown under high output, and macOS/Linux visual acceptance. Browser E2E verifies the settings surface, conversation controls, provider preset behavior, disclosure UI and responsive layout; Rust fixtures verify the keyless transport and sanitized payload boundary.

## 2026-11-08 — hidden Windows startup console

The reported startup terminal was the Windows console allocated for the release executable. PE inspection confirmed that `F:\FILEX\filex-desktop.exe` used `IMAGE_SUBSYSTEM_WINDOWS_CUI` (value `3`). This was a binary subsystem mismatch rather than a terminal session created by FILEX.

The desktop entry point now applies the standard Tauri release-only attribute:

```rust
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
```

Development builds retain console output for diagnostics, while release builds link as a Windows GUI executable and do not receive an automatically allocated console.

Validation:

| Check | Observation |
| --- | --- |
| Formatting | `cargo fmt --all -- --check` passed |
| Release build | `$env:CARGO_TARGET_DIR='C:\Users\Administrator\.cache\filex-target'; cargo build --release -p filex-desktop` passed in 1m54s |
| Previous executable | `F:\FILEX\filex-desktop.exe`, subsystem `3` (`Windows Console`), SHA-256 `3F59F5849E176E155873BF9CDDF247A4818BEC28636DAFAF4A746DFC6DE3D27F` |
| Fixed executable | `C:\Users\Administrator\.cache\filex-target\release\filex-desktop.exe`, subsystem `2` (`Windows GUI`), SHA-256 `27B263FF414CA125E27AC0045047EE0AC0CA709751DDD7E9A0942A5233683494` |
| Runnable copy | `F:\FILEX\filex-desktop-gui.exe`, byte-for-byte copy of the fixed executable; SHA-256 matched |

The existing `filex-desktop.exe` process was still running from the previous single-instance launch, so the fixed executable was not interactively relaunched during this check. The PE subsystem is the loader-level value that determines console allocation.

## 2026-11-08 — terminal palette browser, preview and explicit save

Implemented a 14-theme terminal palette catalog with one typed resolver shared by xterm, the settings preview and the Monaco light/dark choice. Each definition supplies background, foreground, cursor, selection and all 16 normal/bright ANSI colors. Existing `dark`/`light` terminal preferences migrate to `filex-dark`/`filex-light`; unknown identifiers remain fail-safe on `match`.

Settings → Terminal now presents a compact search-free palette list and a live sample of prompt text, output, ANSI colors, cursor and selection. Palette clicks update only the dialog draft. Cancel or closing the dialog discards the draft, while “应用并保存 / Apply and save” performs the backend/browser save before changing the global settings store and closing. A failed save leaves the dialog open with the existing structured error path.

Behavior evidence:

| Check | Observation |
| --- | --- |
| Preview | Selecting Dracula changed only the sample preview background to `rgb(40, 42, 54)`; the prior persisted theme remained unchanged |
| Cancel | Closing after preview left `filex.safe-settings.v1` unchanged |
| Explicit commit | Selecting Nord followed by Apply and save persisted `terminalTheme: "nord"` |
| Restart persistence | Reloading the browser runtime reopened Settings with the Nord option selected |
| Minimum layout | 960×640, light application theme, 20 px UI font: list and preview remained inside the dialog; no page-level horizontal overflow |
| Legacy migration | Front-end normalization maps `dark`/`light`; Rust Settings load rewrites them to `filex-dark`/`filex-light`; unsupported IDs are rejected on save |

Evidence frames:

- `test-results/terminal-theme-picker-dark.png`
- `test-results/terminal-theme-picker-light-960.png`

Final gates:

| Check | Command | Result |
| --- | --- | --- |
| Front-end unit tests | `pnpm test` | 6 files, 23 tests passed |
| Browser E2E | `pnpm test:e2e` | 10 passed, 1 live-SSH test skipped without credentials |
| Lint | `pnpm lint` | Passed with zero warnings |
| TypeScript | `pnpm typecheck` | Passed in strict mode |
| Production build | `pnpm build` | Passed; existing large-chunk warnings remain |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Rust tests | `cargo test --workspace` with `CARGO_TARGET_DIR=C:\Users\Administrator\.cache\filex-target` | 24 tests passed |
| Clippy | `cargo clippy --workspace --all-targets -- -D warnings` with the alternate target directory | Passed |

The first workspace Rust test attempt used the repository target on `I:` and stopped at the desktop crate with `rustc-LLVM ERROR: IO failure on output stream: no space on device`. The rerun used the existing cache target above without deleting repository artifacts.

Still open: native Tauri visual verification of an already-open xterm instance after committing a palette, packaged-WebView restart persistence and macOS/Linux palette rendering. Browser E2E verifies the settings preview, confirmation semantics and safe-settings persistence, not desktop xterm rendering.

## 2026-11-08 — borderless window chrome and black-startup fix

The legacy `F:\FILEX\filex-desktop.exe` was launched with WebView2 debugging and inspected after load. The Vue shell eventually rendered correctly, so the reported full-black window was the initial WebView surface rather than a crashed renderer. It also retained the duplicate native Windows title bar requested for removal.

Implemented:

- The Tauri main window now starts hidden and is shown only after `PageLoadEvent::Finished`, preventing an empty black window from becoming visible.
- The native window background is `#15171b`, and `index.html` supplies critical pre-CSS dimensions, overflow and background declarations.
- Native decorations are disabled.
- The existing context bar is the drag region. Non-interactive title-bar pointer input starts native dragging; double-click toggles maximize.
- App-owned minimize, maximize/restore and close buttons use the typed `windowApi` facade. Only matching Tauri window permissions were added.
- The global search shrinks at narrow widths so all three controls remain inside a 960 px window.

Window-control verification:

| Check | Observation |
| --- | --- |
| Maximize | `1280×800 → 2560×1040`; button label changed to restore |
| Restore | `2560×1040 → 1280×800`; button label changed back to maximize |
| Double-click title bar | Brand-area double click changed maximize state |
| Minimize | Windows `IsIconic` returned `true`; process remained alive |
| Close | Process and WebView2 debugging listener exited normally |
| Minimum layout | 960×640 emulation kept header at 960 px with all three controls inside the viewport |
| Release startup | First targetable window appeared in about 385 ms with the rendered shell present; no black-only page state was observed |

Single-instance and visual refinement:

- Window controls were changed from individual outlined squares to borderless 32×30 px icon buttons behind a single subtle divider; close retains a destructive hover state.
- `tauri-plugin-single-instance` 2.4.5 is registered before other plugins.
- With the release executable minimized, launching a second copy produced no second persistent process (`BeforeCount=1`, `SecondStillRunning=false`, `AfterCount=1`).
- The second launch restored the existing window (`IsIconic` changed from `true` to `false`) and focused it.
- Saved connection rows now support single-click selection, double-click connection and Enter-to-connect while guarding against duplicate connection attempts. Browser E2E verifies both activation paths reach the desktop connection boundary.
- The add-profile form's host and authentication columns are top-aligned. The previous stretched grid rows inserted a large label/input gap in the host field whenever the authentication hint expanded the row. At 960×640 and 20 px, both controls now start at `y=211` with a `29 px` height.
- Completed transfer tasks now trigger a bounded, coalesced listing refresh: uploads refresh the affected remote directory, downloads refresh the affected local directory, and unrelated sessions/directories are ignored. Path behavior is covered by four unit tests, including Windows drive paths and directory subtree targets.

Automated gates after the change: front-end lint/typecheck, 15 unit tests, 6 standard browser E2E tests, the live SSH E2E test, Rust workspace compile, 24 Rust tests and Clippy all passed.

Windows release artifact:

- `C:\Users\Administrator\.cache\filex-target\release\bundle\nsis\FILEX_0.1.0_x64-setup.exe`
- Size: 17,877,586 bytes (17.05 MiB)
- SHA-256: `4059f47393037a32127186c590b22df2c8f0e333b9c22d048a5bc6ff5c409aa2`
- Authenticode: `NotSigned`
- Release executable SHA-256: `3f59f5849e176e155873bf9cddf247a4818bec28636dafaf4a746dfc6de3d27f`

The fixed executable was copied to `F:\FILEX\filex-desktop.exe`; the previous file is retained as `F:\FILEX\filex-desktop.pre-custom-titlebar.exe.bak`.

## 2026-11-08 — per-region text-overflow audit

Audited every visible workbench region at 1440×900, 1280×800 and 960×640, with zh-CN/en-US, dark/light themes, default 14 px and maximum 20 px UI fonts. The audit checked direct text-node clipping against hidden/scroll ancestors, element scroll dimensions, region bounds, page overflow and screenshots. Connection rows were populated with deliberately long names, hosts, usernames, groups and tags; the live SSH session supplied real terminal, process, network, disk-mount and file-list content.

Confirmed and fixed:

- At 960×640 and 20 px, the file-browser empty state was pushed below its clipped panel. The file-browser slot now has a font-aware minimum height and the table header no longer wraps into multiple rows.
- The file browser outer panel reported 754 px of content inside a 262 px panel with no internal scrolling. The pane now uses a bounded grid, the table body scrolls internally, and rows use 27 px instead of each row inheriting the full viewport height.
- The host monitor's disk table expanded to about 793 px inside a 264 px content width. The table now uses a fixed layout, wraps usage values when necessary, and keeps long mount paths as titled ellipses.
- Host OS/hostname values could paint outside the monitor column. They now truncate within the column and expose their full value through the title.
- At 20 px, host load values were clipped; they now wrap within the value column.
- At 20 px, the final file-table header was 1 px wider than its cell. The shared table column ratios were adjusted, and all six headers fit without ellipsis.
- Intentionally truncated connection names/endpoints, recent rows and terminal-tab names now expose their complete value through hover titles.

Final DOM results:

| State | Unexpected text clipping | Page overflow | Result |
| --- | ---: | ---: | --- |
| 1440×900, dark, zh-CN, 14 px | 0 | No | Pass |
| 960×640, dark, zh-CN, 20 px | 0 | No | Pass |
| Live SSH, 1280×800, 14 px | 0 | No | Pass |
| Live SSH, 1280×800, 20 px | 0 | No | Pass |

The live file-browser panel now reports `scrollWidth/clientWidth = 745/745` and `scrollHeight/clientHeight = 262/262`; its 22-row table body owns the vertical scroll. The host monitor reports `scrollWidth/clientWidth = 264/264`. Remaining ellipses are deliberate long-value truncation with titles, not paint-outside-clip failures.

Evidence:

- `test-results/audit-text-1440-dark-zh-14-final.png`
- `test-results/audit-text-960-dark-zh-20-final-2.png`
- `test-results/audit-text-live-connected-1280-final-3.png`
- `test-results/audit-text-live-connected-1280-20px-final-2.png`

Regression after fixes: front-end lint/typecheck, 15 unit tests, 6 standard E2E tests and the live SSH Playwright test all passed. The live run retained terminal search, accessibility-tree output, SFTP, monitoring, 14 px default and HarmonyOS font assertions with zero runtime errors or failed requests.

Windows package rebuilt after the text-overflow fixes:

- `C:\Users\Administrator\.cache\filex-target\release\bundle\nsis\FILEX_0.1.0_x64-setup.exe`
- Size: 17,871,625 bytes (17.04 MiB)
- SHA-256: `8eca4933d1653f612b8bee9e90c74c555b91a7bab3bd932d280baf678d1f515b`
- Authenticode: `NotSigned`

## 2026-11-07 — live SSH end-to-end, HarmonyOS typography and final gates

This pass used machine-scoped `SSH_TEST_HOST` and `SSH_TEST_PASSWORD` without printing, logging or persisting their values. No `SSH_TEST_USER` was configured, so the live runner used its documented `root` fallback. The Tauri development app was started with a loopback-only WebView2 debugging port; Playwright attached to the actual WebView through CDP rather than treating a browser preview as desktop evidence.

The end-to-end flow passed:

- Unknown host key shown, explicitly confirmed, and recorded in the trust ledger.
- One-time password authentication succeeded.
- Remote prompt, command echo and command output rendered in the packaged-style Tauri WebView.
- Command-bar submit cleared only after the PTY write and its generated marker was found by terminal search (`1 / 2`, with another run observing `2 / 2`).
- The generated output marker was present in xterm's screen-reader accessibility tree.
- The SFTP remote pane loaded 22 entries.
- Read-only monitoring reached the live state and displayed host metrics.
- The app remained at `1280×800` with no document overflow.
- Runtime diagnostics recorded zero page errors, console errors and failed requests.

The test was repeated with the Tauri process started without any `SSH_TEST_*` environment variables; only the independent Playwright process read the machine-scoped credentials. The flow still passed. The temporary loopback-only WebView2 debugging port was then closed, and FILEX was restarted in normal development mode with no SSH test credentials or debugging listener.

Two defects found by the live test were fixed:

- xterm search raised `You must set the allowProposedApi option to true to use proposed API`; `TerminalPane` now enables the proposed API required by the search addon.
- Terminal content was not exposed to assistive technology; `TerminalPane` now enables xterm screen-reader mode and the live SSH test asserts that output text reaches `.xterm-accessibility-tree`.
- The previous live runner could mistake any older connected session for the new connection; the checked-in live spec now requires the new password dialog to close and the active command input to become editable.

Typography and layout changes:

- The UI default remains 14 px.
- HarmonyOS Sans SC Regular and Bold are bundled locally, preloaded before the shell, and used as the first family; platform CJK fallbacks remain.
- Bundled font files load successfully through `document.fonts`, so this is no longer only a CSS family preference.
- Legacy stored `Inter, system-ui, sans-serif` defaults migrate to HarmonyOS Sans SC without overriding custom font selections.
- The top-bar primary button is non-shrinking and cannot wrap. At `960×640` with the maximum 20 px UI font, it remains inside the 44 px context bar.

Final gate results:

| Check | Command | Result |
| --- | --- | --- |
| Frozen install | `pnpm install --frozen-lockfile --offline` | Passed; lockfile current |
| Front-end unit tests | `pnpm test` | 15/15 passed |
| Front-end lint | `pnpm lint` | Passed with zero warnings |
| TypeScript | `pnpm typecheck` | Passed in strict mode |
| Standard browser E2E | `pnpm test:e2e` | 6/6 passed; live SSH spec skipped without credentials |
| Live SSH E2E | `pnpm test:live-ssh` | 1/1 passed |
| Production front-end build | `pnpm build` | Passed; existing large-chunk warnings remain |
| Rust format/check | `cargo fmt --all -- --check`, `cargo check --workspace` | Passed |
| Rust tests | `cargo test --workspace` | 24/24 passed |
| Clippy | `cargo clippy --workspace --all-targets -- -D warnings` | Passed |
| Windows NSIS build | `pnpm tauri build --bundles nsis` | Passed |

The package now explicitly approves the `esbuild` postinstall script through `pnpm.onlyBuiltDependencies`, removing the prior ignored-build-script warning.

Evidence frames:

- `test-results/live-ssh-connected-1280x800.png`
- `test-results/live-ssh-terminal-search-1280x800.png`
- `test-results/live-ssh-connected-files-monitor-1280x800.png`
- `test-results/live-tauri-settings-font-1280x800.png`

Release artifact:

- `C:\Users\Administrator\.cache\filex-target\release\bundle\nsis\FILEX_0.1.0_x64-setup.exe`
- Size: 17,875,600 bytes (17.05 MiB)
- SHA-256: `2bbda24f9da03faa5ab619d5d4ee01d591b5c9f95c4ee4bc2b942e96246d714a`
- Authenticode: `NotSigned`

Still outside this pass: private-key and Agent live authentication, ProxyJump live routes, live tunnel lifecycle, destructive SFTP operations, macOS/Linux, installer interaction, native screen-reader announcement behavior and signed updates.

## 2026-11-07 — local Tauri development instance and full local gate run

Scope: the current working tree on Windows x64 (HEAD `d350a3d` plus the command-bar fix described below). This pass covered the configured local automated gates, a running Tauri development instance, browser rendering checks and a Windows NSIS release build. It did not cover live-host SSH/SFTP, real Agent/key authentication, macOS/Linux, installer interaction, signing or automatic update.

The first `pnpm tauri dev --no-watch` attempt stopped during Rust compilation with `os error 112` because `I:` had approximately 10 MB free. The target tree already occupied about 5.53 GiB. The successful run used `CARGO_TARGET_DIR=C:\Users\Administrator\.cache\filex-target` without deleting the existing repository artifacts. Vite became ready in 521 ms, the cached development build completed in 1m15s, and the Tauri process created a `FILEX` main window. After load, the native host process reported about 32.5 MB working set; WebView child processes are separate and were not summed.

Windows Computer Use still returned no accessibility tree and window screenshot capture failed with `window capture timed out`. The desktop instance is confirmed at process/window level, but its rendered UI and terminal content remain unverified at screen level.

| Check | Command | Observed result |
| --- | --- | --- |
| Frozen dependency install | `pnpm install --frozen-lockfile --offline` | Passed in 712 ms; lockfile current. pnpm warned that `esbuild@0.28.2` build scripts are ignored |
| Front-end lint | `pnpm lint` | Passed with zero warnings |
| TypeScript | `pnpm typecheck` | Passed in strict mode |
| Unit tests | `pnpm test` | 4 files, 14/14 passed |
| Production front-end build | `pnpm build` | Passed. Existing size warnings remain: main bundle 913.44 kB and lazy Monaco bundle 2,761.01 kB |
| Browser E2E | `pnpm test:e2e` | 5/5 passed with page-error, console-error and failed-request guards |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Rust compile | `cargo check --workspace` | Passed |
| Rust tests | `cargo test --workspace` | 22/22 passed, including the local SSH host-key, password, PTY, forwarding, cancellation and disconnect fixture |
| Rust lint | `cargo clippy --workspace --all-targets -- -D warnings` | Passed |
| Windows release build | `CARGO_NET_OFFLINE=true pnpm tauri build --bundles nsis` | Passed; unsigned NSIS installer generated |

Playwright direct checks against the running development Vite server:

| Frame | Observation |
| --- | --- |
| 1440×900, dark, zh-CN | `lang=zh-CN`, `dir=ltr`, root font 14 px, no document overflow outside 1440×900, zero page/console errors and zero failed requests |
| 960×640, dark, zh-CN | No page-level overflow outside 960×640, zero page/console errors and zero failed requests |
| 1440×900, light, en-US | Light token class applied, `lang=en-US`, root font 14 px, zero runtime errors or failed requests |
| 960×640, dark, zh-CN, 20 px UI font | No page-level overflow, but the top-bar `新建会话` button wraps and exceeds the 44 px header |

Layout defect measured at the minimum window and maximum supported font size:

- Header bounds: `y=0`, height `44px`.
- `新建会话` bounds: `y=-3.83px`, width `106.23px`, height `50.66px`, bottom `46.83px`.
- Computed white-space is `normal`; the 16.67 px label wraps to two lines and visibly crosses the top and bottom of the context bar.

This was a responsive-layout defect, not a test-tool artifact. It was fixed and covered by a browser assertion later on the same date; see the latest section above.

Generated review frames (ignored test output, not release assets):

- `test-results/dev-browser-1440x900.png`
- `test-results/dev-browser-960x640.png`
- `test-results/dev-browser-light-en-1440x900.png`
- `test-results/dev-browser-large-font-960x640.png`

Release artifact generated in the alternate target directory:

- `C:\Users\Administrator\.cache\filex-target\release\bundle\nsis\FILEX_0.1.0_x64-setup.exe`
- Size: 7,594,582 bytes
- SHA-256: `1e92e59a470dc130df6969e44a11ac70bb85d59ae8aee9965c5dad1caa54de44`
- Authenticode: `NotSigned`

## 2026-11-07 — Windows packaged PTY acceptance remains open; command-bar false success fixed

Resumed acceptance of the installed Windows x64 package. The user observed that the floating command input accepted a command, cleared the draft and incremented the in-memory history count, but terminal search found neither the test marker nor the initial prompt. The FILEX process and main window existed; this was not an application-start failure.

Windows Computer Use could not provide independent UI evidence: the FILEX window returned an empty accessibility tree, and screenshot capture failed with `FrameArrived timed out`. Accessibility text, terminal search results and screen-level PTY output therefore remain unverified. In particular, command-bar clearing and history changes are UI state evidence only and do not prove that SSH accepted the write or that xterm received and rendered output.

Static review found a matching false-success path in `CommandInputBar.vue`: it appended LF (`\n`), recorded history and cleared the draft without awaiting the typed terminal write. The terminal key path and confirmed snippet action use CR (`\r`). The command bar now waits for the PTY write, records history and clears the unchanged draft only after success, preserves the draft on structured failure, prevents duplicate submissions and sends CR.

| Check | Command or observation | Result |
| --- | --- | --- |
| TypeScript | `pnpm typecheck` | Passed in strict mode |
| Unit tests | `pnpm test` | 4 files, 14 tests passed |
| Lint | `pnpm lint` | Passed. An initial parallel run raced Playwright while `test-results` was being recreated and exited with `ENOENT`; the required serial rerun completed with zero warnings |
| Production build | `pnpm build` | Passed; Vite retained the existing large-chunk warnings for the main and lazy Monaco bundles |
| Browser E2E | `pnpm test:e2e` | 5/5 passed with the existing page-error, console-error and failed-request guards |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Rust compile | `cargo check --workspace` | Passed |
| Rust tests | `cargo test --workspace` | 22 tests passed, including the local SSH fixture's host-key rejection, password authentication, PTY round-trip, remote forwarding, cancellation and disconnect lifecycle |
| Clippy | `cargo clippy --workspace --all-targets -- -D warnings` | Passed |
| Windows package | `CARGO_NET_OFFLINE=true pnpm tauri build --bundles nsis` | Passed after the command-bar fix; unsigned installer generated |
| Windows screenshot | Computer Use `get_window_state` | Failed with `FrameArrived timed out` |
| Windows accessibility | Computer Use `get_window_state(include_text: true)` | No accessibility tree was returned |

The Rust loopback fixture verifies the SSH engine's PTY channel, not the packaged WebView event bridge, xterm rendering or search. The following checks remain open and must not be marked passed from history counts or backend fixtures:

- Confirm the initial remote prompt, command echo and command output in the packaged Windows terminal.
- Confirm command-bar failure behavior against a deliberately interrupted PTY write, including preserved draft and visible structured error.
- Confirm terminal search matches, next/previous navigation, no-match state and post-output search refresh.
- Confirm terminal content through an accessibility reader or a working screen-capture channel.

Artifact identities:

- Initial installed executable used for the failed acceptance attempt: `C:\Users\Administrator\AppData\Local\FILEX\filex-desktop.exe`, 28,321,280 bytes, SHA-256 `049b4021582e8702bbfca70e30569d9eb7b00a82b4d3986fc4335233d024cccd`.
- Rebuilt installer containing the command-bar fix, superseding the initial package: `target/release/bundle/nsis/FILEX_0.1.0_x64-setup.exe`, 7,585,797 bytes, SHA-256 `ba6108578884efe9951b577903204e4eb1e6a136c2a0dd606123031ffef6515e`, Authenticode `NotSigned`.
- Rebuilt packaged executable inside the installer build: `target/release/filex-desktop.exe`, 28,321,280 bytes, SHA-256 `a8e8a17641aac7f7d40e7a22eeae362277f07fbe2d48622b27c809e68f07b171`.

The rebuilt installer has not been installed or launched in this session. Installer interaction and the fixed command bar therefore remain pending until the candidate package is installed and screen-level verification is available.

## 2026-11-05 — UI font-size setting made effective, default raised to 14

The Settings → Appearance "界面字号" slider previously had no visible effect: `settings.apply()` sets the root element font-size (rem base), but 167 declarations in `workbench.css` plus 16 in component scoped styles hardcoded `font-size: Npx`, so compact labels ignored the setting. All of them are now converted to rem (base 12, preserving the original pixel scale exactly at the old 12px default), so the slider scales the entire UI. The default `uiFontSize` is raised from 12 to 14 in both the Rust core defaults and the browser settings repository (range 11–20 unchanged).

Checks: `cargo test -p filex-core` (6), `pnpm typecheck`, `pnpm lint`, `pnpm test` (14) — all green. Verified in the browser: at setting 14 the root font-size is 14px and labels render 1.1667× their 12px-base sizes; raising the setting to 16 scales every sampled label proportionally (e.g. 9.3px → 10.7px); layout at 14 shows no misalignment in the connection pane, terminal column, bottom file browser or status bar.

## 2026-11-05 — Windows NSIS package (post Phase 5.5 alignment)

Generated the unsigned Windows x64 NSIS installer with all Phase 5.5 work included (FileTerm-style shell, command input bar, follow-terminal, chmod, disk mounts, Monaco editor, focus mode, seed removal, layout fixes, and the effective UI font-size setting with the new 14px default).

| Check | Command | Observed result |
| --- | --- | --- |
| Front-end production build | `pnpm build` (via beforeBuildCommand) | Passed; Vue strict typecheck and Vite build, Monaco split into lazy chunks |
| Release compile | `CARGO_NET_OFFLINE=true pnpm tauri build --bundles nsis` | Passed; incremental release rebuild in 1m09s (full build previously 4m02s) |
| NSIS bundle | makensis | Passed |

Artifact (rebuild after the font-size fix; supersedes the earlier same-day SHA `347362ee…`):

- `target/release/bundle/nsis/FILEX_0.1.0_x64-setup.exe`
- Size: 7,587,477 bytes (7.24 MiB)
- SHA-256: `130004993ff0d2b8c5953f2dfae8afa42cda24506fb7e437d4d20ccd1e6320be`
- Authenticode: `NotSigned`

Built fully offline (`CARGO_NET_OFFLINE=true`) because the local git proxy (`127.0.0.1:7897`) was down; all crates came from the local cargo cache. Updater signing variables remain unset, so the artifact is for local inspection only — the in-app updater will not install unsigned builds. Installer interaction, live SSH and cross-platform checks were not run.

## 2026-11-05 — Browser preview seed profiles removed

The browser (non-Tauri) runtime no longer injects four demo connection profiles into `filex.connection-profiles.v1` on first load; an empty storage now renders an empty list with the standard empty state. The two Playwright scenarios that relied on the seeds (`dev-sandbox` ProxyJump preflight, `worker-canary` Agent desktop boundary) now install their own localStorage fixtures, so the suite stays self-contained.

Checks: `pnpm typecheck`, `pnpm lint`, `pnpm test` (14), `pnpm test:e2e` (5/5) — all green. Verified in the browser that after clearing stored profiles the list is empty with zero page errors.

## 2026-11-05 — Browser functional test pass (non-SSH features)

Scope: manual browser test of every non-SSH feature surface in dev mode (SSH connect/PTY/SFTP/monitoring/tunnel against a live host remain desktop/host-gated): connection profile CRUD + favorites/filter/grouping/navigation modes, all keyboard shortcuts, command palette, focus mode, panel resizing and persistence, bottom file browser (files/commands/editor sub-tabs, dual pane, follow-terminal help, transfer footer), Monaco editor panel, command input bar empty state, task drawer tabs, session details inspector, AI assistant panel, and the full settings dialog (7 sections, theme and locale switching with persistence, shortcuts page).

Result: all scenarios pass with zero page errors in a clean session. Four defects found and fixed in the same pass:

1. **Monaco editor DOM detached in the empty state** — monaco 0.5x removes the entire editor DOM on `setModel(null)`, so the panel rendered a blank host until a file opened. `EditorPanel` now keeps a shared blank model attached instead of null.
2. **Settings → Connections section hardcoded English** ("Connection timeout", "Keepalive interval", "Automatic reconnect", option labels) — now routed through the translation layer (`settings.connectionTimeout`, `settings.keepaliveInterval`, `settings.automaticReconnect(HELP)`, `settings.secondsValue`, `settings.attemptsValue`; `settings.off` already existed).
3. **Task drawer close/resize labels hardcoded English** — now `tasks.closeDrawer` / `tasks.resizeDrawer`.
4. **Shortcuts settings page omitted the focus-mode shortcut** — `toggleFocusMode` added to `shortcutActions` (16 rows render).

Test-tooling notes (not app defects): Playwright `fill("")` on the connections search input did not register in the in-app browser (clearing via input event works and filters reset correctly); injected CUA input stopped reaching the page mid-session while `evaluate` kept working (HMR-period `dimensions` TypeErrors were also HMR-only — a clean reload reproduces none).

Gates re-run after the fixes: `pnpm lint`, `pnpm typecheck`, `pnpm test` (14), `pnpm build`, `pnpm test:e2e` (5/5) — all green.

## 2026-11-05 — Phase 5.5 workspace experience alignment

Scope: FileTerm-style shell restyle (top session tab bar, left host monitor panel, floating command input bar, bottom dual-pane file browser with transfer footer), plus the aligned feature additions — OSC 7 follow-terminal, chmod permission editing with uid/gid columns, multi-mount disk list with load 1/5/15, network rate history chart, virtualized file lists, Monaco editor panel, snippet folders, and focus mode.

| Check | Command | Observed result |
| --- | --- | --- |
| Front-end lint | `pnpm lint` | Passed with zero warnings |
| TypeScript | `pnpm typecheck` | Passed in strict mode |
| Unit tests | `pnpm test` | 4 files, 14 tests passed (permissions, virtual window, settings clamps, connections) |
| Production build | `pnpm build` | Passed; Monaco split into a lazy `monaco-*.js` chunk plus a separate editor worker |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Rust compile | `cargo check --workspace` | Passed |
| Rust tests | `cargo test --workspace` (`CARGO_PROFILE_DEV_DEBUG=0` for disk space) | All crates pass, including the previously unrun `filex-ssh` loopback fixture after fixing `request_remote_forward` (see below) |
| Clippy | `cargo clippy --workspace --all-targets -- -D warnings` | Passed after fixing latent pre-existing lints (redactor ordering, redundant closures, complex types, `&PathBuf`, sort_by_key, cfg-gated `set_readonly`) that also fire on the previous commit with this toolchain |
| Browser E2E | `pnpm test:e2e` | 5/5 passed. Three spec expectations were corrected to match shipped behavior (ambiguous profile-button locators that also matched the favorite toggle, the `Control+1` connections-search shortcut instead of `Control+K`, and the zh-CN desktop-boundary message); all five scenarios failed before this phase on the previous commit |
| Visual inspection | `pnpm dev` + browser | Dark and light themes, empty and populated states, focus-mode collapse and teleported session tab strip inspected at 1440x900 |

Notable fixes surfaced by verification: the assistant redactor now applies the API-token rule before generic key/value assignments so tokens keep `[REDACTED_TOKEN]`; the virtual list clamps its start index when scrolled past the content; the tab-strip Teleport uses `defer` to avoid a Vue `emitsOptions` patch error on reload; and FileBrowserPanel declares its inline-dialog state before its immediate watchers (temporal-dead-zone crash).

`request_remote_forward` port handling: per RFC 4254 a successful `tcpip-forward` reply has an empty body when a specific port was requested, which russh 0.65 maps to `Ok(0)`; the wrapper previously required the echoed port to equal the requested one, so every remote-forward request against a compliant server failed with `RemoteForwardUnavailable`. `Ok(0)` for a non-zero request is now treated as success, and the loopback fixture (host-key rejection, password auth, PTY round-trip, remote forward, forwarded-channel delivery, cancellation, disconnect) runs green on Windows.

Still pending: live-host verification of the new probe fields (`mounts`, `load5/15`), setstat chmod, OSC 7 follow-terminal against a real shell, Monaco save round-trips, and cross-platform acceptance. FTP/FTPS remains deferred per `docs/PRODUCT_DESIGN.md`.

## 2026-11-01 — Phase 1 foundation slice

Scope:

- Vue/Tauri project foundation.
- Workbench shell and settings interaction.
- Non-secret connection profile create/list/search/select slice.
- Typed TypeScript and Rust contracts with structured errors.

Required checks:

| Check | Command | Observed result |
| --- | --- | --- |
| Front-end lint | `pnpm lint` | Passed with zero warnings |
| TypeScript | `pnpm typecheck` | Passed in strict mode |
| Unit tests | `pnpm test` | 2 files, 6 tests passed |
| Production build | `pnpm build` | Passed; generated Vite production assets |
| Rust format | `cargo fmt --all -- --check` | Passed after applying `cargo fmt --all` |
| Rust compile | `cargo --config 'http.proxy=""' check --workspace` | Passed for contracts, core and Tauri shell |
| Rust tests | `cargo --config 'http.proxy=""' test --workspace` | 2 core tests passed; all crate/doc test targets passed |
| Rust lint | `cargo --config 'http.proxy=""' clippy --workspace --all-targets -- -D warnings` | Passed with warnings denied |
| Visual smoke | Edge at 1440 × 900 and 960 × 640 | Shell filled the viewport without overflow |
| Interaction smoke | Settings save; invalid/valid profile create; profile search | Passed; invalid form surfaced an alert and valid profile persisted locally |
| Runtime smoke | Browser console and page errors | Zero severe console or page errors in inspected flows |

Security assertions covered by the slice:

- Connection profiles contain a credential reference only; input contracts have no password or passphrase fields.
- Browser persistence stores only non-secret profile metadata and safe settings.
- UI components use the typed domain API facade instead of importing Tauri `invoke`.
- Tauri capability scope is limited to `core:default`; filesystem, shell and network permissions are not granted.
- Real SSH, host-key trust and credential-store availability are visibly marked as unavailable or unprobed instead of simulated.

The table is updated with observed command output after each validation run.

## 2026-11-01 — SQLite and system credential-store foundation

Scope:

- Replaced the desktop in-memory profile catalog with a SQLite repository in the Tauri app-data directory.
- Added versioned, transactional schema migrations for workspaces, profiles, tags and safe settings.
- Added a platform credential-store adapter and exposed only its classified availability state to Vue.
- Added a zeroizing, non-serializable `SecretLease`; secret values have no Tauri DTO or event contract.

Observed checks:

| Check | Command or observation | Result |
| --- | --- | --- |
| Rust compile | `cargo --config 'http.proxy=""' check --workspace` | Passed for contracts, core, storage, credentials and desktop crates |
| Rust tests | `cargo --config 'http.proxy=""' test --workspace` | 6 tests passed, including migration version, database reopen persistence and secret debug redaction |
| Rust lint | `cargo --config 'http.proxy=""' clippy --workspace --all-targets -- -D warnings` | Passed with warnings denied |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Front-end gates | `pnpm lint`, `pnpm typecheck`, `pnpm test`, `pnpm build` | Passed; 2 files / 6 tests and production bundle generated |
| Desktop startup | `pnpm tauri dev --no-watch` | Tauri application started without runtime errors |
| Durable database | `%APPDATA%\\dev.filex.workbench\\filex.sqlite3` after desktop startup | Database created by the native bootstrap path |

Security assertions:

- SQLite stores `credential_ref` only and has no password, passphrase or provider-token column.
- Invalid credential references are rejected before reaching the OS API.
- Credential backend failures are reduced to safe status/error classes; platform error text and secrets are not returned through IPC.
- Browser preview reports the OS credential store as unsupported instead of simulating secure storage.

## 2026-11-02 — profile CRUD, SSH Config import and trust ledger

Scope:

- Added durable create, edit, duplicate and delete operations through Vue store, typed API, Tauri commands, core use cases and SQLite.
- Added default `~/.ssh/config` parsing, warnings, selectable preview and import.
- Added SQLite migration v2 for authentication metadata and an append-only host trust ledger.
- Added unknown, trusted and changed-fingerprint evaluation with previous-fingerprint history generated by the core rather than accepted from the UI.

Observed checks:

| Check | Command or observation | Result |
| --- | --- | --- |
| Front-end gates | `pnpm lint`, `pnpm typecheck`, `pnpm test`, `pnpm build` | Passed; 2 files / 6 tests and production bundle generated |
| Rust tests | `cargo --config 'http.proxy=""' test --workspace` | 9 tests passed, including SSH Config parsing, durable CRUD/duplicate, restart persistence and changed-fingerprint history |
| Rust lint | `cargo --config 'http.proxy=""' clippy --workspace --all-targets -- -D warnings` | Passed with warnings denied |
| Rust format | `cargo fmt --all -- --check` | Passed |
| Existing-data migration | `pnpm tauri dev --no-watch` against the existing app-data database | Desktop started successfully and SQLite wrote the v2 migration WAL |
| Browser interaction smoke | Edit `prod-api-01`, duplicate it, open SSH Config import and inspect Security settings | Edited and duplicated rows appeared immediately; browser preview showed the expected desktop-only import error; credential and trust states remained explicit |

The native window capture helper located the FILEX window but timed out twice while capturing it. Native execution is therefore evidenced by the live Tauri process, migration output and Rust integration suite; visual interaction evidence for this slice comes from the same Vue build in a controlled browser preview.

## 2026-11-02 — trusted SSH, PTY, SFTP, monitoring and local tunnels

Scope:

- Added `russh` host-key probing, strict trust checks, password authentication, typed session state and reconnect.
- Added xterm.js PTY tabs with binary input/output, resize, bounded buffers and remote-close handling.
- Added `russh-sftp` browsing and a SQLite-backed upload/download queue with cancellation, retry and startup recovery.
- Added bounded read-only monitoring and cancellable local SSH port forwards with non-loopback exposure confirmation.

Observed checks:

| Check | Command or observation | Result |
| --- | --- | --- |
| Front-end lint | `pnpm lint` | Passed with zero warnings |
| TypeScript | `pnpm typecheck` | Passed in strict mode |
| Front-end tests | `pnpm test -- --run` | 2 files, 6 tests passed |
| Production build | `pnpm build` | Passed; 1,632 modules transformed |
| Rust compile | `cargo --config 'http.proxy=""' check --workspace --target-dir C:\\Users\\Administrator\\.cache\\filex-target` | Passed for all six crates |
| Rust tests | `cargo --config 'http.proxy=""' test --workspace --target-dir C:\\Users\\Administrator\\.cache\\filex-target` | 13 tests passed, including session state, bounded monitoring and durable transfer recovery |
| Rust lint | `cargo --config 'http.proxy=""' clippy --workspace --all-targets --target-dir C:\\Users\\Administrator\\.cache\\filex-target -- -D warnings` | Passed with warnings denied |
| Rust format | `cargo --config 'http.proxy=""' fmt --all --check` | Passed |

Security and recovery assertions:

- Authentication secrets are leased from the OS credential store, zeroized and never placed in profile DTOs or events.
- Unknown or changed host keys cannot proceed without an explicit trust action; reconnect repeats host-key verification.
- Terminal and monitor output are bounded, and user-controlled values are not interpolated into the monitor probe.
- Transfer content is streamed through temporary files and published only after a successful flush/close; interrupted running tasks become paused on startup.
- Local listeners are cancelled on stop or session disconnect, and the UI requires explicit acknowledgement before binding outside loopback.

Remaining acceptance work is fixture-backed remote E2E: DNS/timeout/auth/remote-close cases, high-output PTY, large and partial SFTP transfers, and tunnel lifecycle on disposable SSH servers.

## 2026-11-02 — workbench controls, maintenance and assistant implementation

Implemented:

- Pointer and keyboard resizing for the connections pane, inspector and task drawer.
- SQLite-backed safe settings contract, validation and browser-preview fallback.
- Shared confirmation dialog, global shortcuts, multiline paste confirmation and bounded in-memory event console with sensitive-key filtering.
- Consistent SQLite backup using `VACUUM INTO` and a minimal diagnostics JSON that excludes profile endpoints and secrets.
- Daily/weekly background backup scheduler reads the persisted schedule and records its last successful snapshot time in SQLite.
- GitHub Actions quality/E2E workflow and a manually gated cross-platform installer workflow definition. No installer or release workflow was executed.
- AI assistant panel for OpenAI-compatible providers, OS-keyring API-key storage, per-request external disclosure, opt-in session summary, explain/draft modes, SSE cancellation and bounded response collection.

The workbench controls passed the front-end gates and two Chromium E2E cases before maintenance and assistant code were added. No verification command was run after the assistant implementation. At that point, the signing key, updater public key and release endpoint were not configured, so signed in-app updates remained unavailable; the settings panel reported that state. The later updater implementation is recorded below.

## 2026-11-02 — dynamic SOCKS forwarding

Implemented a local dynamic tunnel mode using SOCKS5 no-auth CONNECT over the selected SSH session. Destination parsing supports IPv4, IPv6 and domain-name addresses; unsupported commands and address types are rejected. Non-loopback listeners require an explicit backend acknowledgement. No build, test, or release command was run for this change, per the user's instruction to defer verification and publication until environment variables are configured.

Added schema migration 4 and a `TunnelRuleService`/SQLite repository slice for per-profile rule CRUD, exposed through typed Tauri commands and the tunnel dialog. Saved rules contain listener and target configuration only; they do not grant non-loopback exposure, which must be acknowledged again when starting. No test, build, or release command was run for this continuation.

Added SSH remote TCP forwarding for pinned ports. The russh client handler dispatches incoming forwarded channels through a bounded per-listener queue; the runtime bridges each accepted channel to the configured local target and cancels the SSH listener when the tunnel stops or its session disconnects. Schema migration 5 extends the tunnel-rule kind constraint while preserving migration 4 data. This implementation has not been built or exercised against an SSH server.

Added backup restore through SQLite's online backup API. The selected database is opened read-only, schema version/integrity/foreign keys are checked, and the current database is snapshotted for rollback before restore. Active SSH sessions and running transfers block restoration; successful restore clears ephemeral session state and reloads the webview. No build or test was run for this work.

Added read-only SFTP text preview with a 1 MiB response bound. The backend rejects symlinks and non-regular files, and returns a structured error for binary/control data or invalid UTF-8. Directory double-click opens a preview dialog with an explicit download action. No build, test, typecheck or release command was run for this change.

Added confirmed remote-item deletion through the SFTP API. The backend classifies the target with `lstat`, removes symbolic links as links, deletes regular files, and permits only non-recursive empty-directory removal; parent traversal and dot targets are rejected. Updated the roadmap to keep the preview/editor note under SFTP. No build, test, typecheck or release command was run for this change.

Added remote directory creation from the active SFTP browser. The backend canonicalizes the selected parent, accepts only a single bounded name, and delegates collision handling to the remote `mkdir` operation. No build, test, typecheck or release command was run for this change.

Added same-directory SFTP rename for selected files, directories and symbolic links. The backend canonicalizes the parent, validates the target basename, and uses the SFTP rename request without deleting an existing destination first. No build, test, typecheck or release command was run for this change.

Added an editable view for complete UTF-8 remote files up to 1 MiB. The editor uses a SHA-256 content revision for stale-write detection, writes through an exclusive sibling temporary file, preserves advertised permission bits, moves the previous file to a recovery name before replacement, rechecks the moved copy, refuses to replace a newly appeared target, attempts rollback if commit fails, and reports a retained recovery path. No build, test, typecheck or release command was run for this change.

Added an external-open action for remote regular files. FILEX streams a copy to an app-owned temporary directory, enforces a 32 MiB limit even if remote size metadata is missing or stale, launches the platform default application without shell command parsing, and prunes regular cached copies older than 30 days on startup. No build, test, typecheck or release command was run for this change.

Added a persisted local/remote dual-pane browser setting. The local side lists up to 1,000 entries per directory, navigates folders, and hands selected files to the durable upload queue; the remote side continues to use SFTP and routes downloads to the selected local directory. The SQLite safe-settings contract defaults this option off when loading older settings. No build, test, typecheck or release command was run for this change.

Added local folder creation, same-directory rename, and confirmed local-item deletion in the dual-pane browser. Operations validate a single basename, refuse an existing rename target, treat symbolic links as links, and use non-recursive directory removal so only empty folders can be deleted. No build, test, typecheck or release command was run for this change.

Extended assistant follow-ups to include only recent completed chat messages, bounded to 12 entries and a 32,000-character backend budget. The disclosure shows that recent chat may be sent and estimates the outgoing text size; the in-memory transcript can be cleared and is not persisted. Expanded pre-serialization redaction to cover PEM private-key blocks, credential assignments, URL user information and common token formats. Redaction fixtures and provider-boundary inspection remain unverified. No build, test, typecheck or release command was run for this change.

Added macOS and Windows branches to the read-only SSH monitor probe for uptime, memory and root filesystem metrics; Linux and macOS also report one-minute load. The parser now reports `unsupported` when a probe returns only host or OS identity without any metrics. Live-host capability checks remain open.

Added a Windows SSH monitor path that launches a bounded, non-interactive PowerShell CIM query and reports uptime, physical memory and the system-drive capacity. It is selected only when the probe identifies Windows; other hosts continue through the POSIX probe. No build, test or Windows-host probe was run for this change.

Added automatic 30-second monitor refresh while the monitor tab is active, stale indication when a live sample is older than 60 seconds or its refresh fails, and localized monitor state labels. Session/tab changes invalidate in-flight samples and clear the timer. No typecheck, UI interaction or SSH-session verification was run for this change.

Added separately opt-in assistant context chips for the active session, up to 8 recent warning/error events, the latest monitor summary, and up to 5 transfer summaries. Transfer context omits local and remote paths; the disclosure lists the selected categories and includes their text in the size estimate. No typecheck, UI interaction or provider-boundary verification was run for this change.

Added an explicit terminal-toolbar action that sends the current xterm selection to the assistant panel. The user can remove the attached selection, and only its last 4,000 characters are included; hidden input is not read. No typecheck, keyboard, UI or provider-boundary verification was run for this change.

Mapped provider HTTP 429, 401/403 and request/stream timeouts to distinct assistant error codes and localized messages. Authentication/configuration errors are not marked retryable; rate limits and timeouts are. Provider response fixtures were not run.

Reworked assistant SSE framing to accumulate `data:` lines until event boundaries, tolerate CRLF and UTF-8 BOM framing, process a final event without a trailing newline, stop on `[DONE]`, and surface malformed or provider-error events instead of completing with an empty answer. No provider fixture or stream test was run.

Added automatic backup retention: startup and successful scheduled snapshots prune only regular files matching FILEX's timestamped auto-backup naming scheme, keeping the 30 newest. Manual backup names and symlinks are excluded. No filesystem retention exercise was run.

Added SQLite-persisted command snippets with bounded parameter-template validation, parameter preview, and confirmed deletion. A selected template can be written to the connected SSH PTY only after a second confirmation shows the target host and expanded command; stale or disconnected sessions are rejected. The remote shell receives the command and may execute it. Added a Recent connections view backed by the profile `last_used_at` field, updated after successful authentication, with reconnect/open actions. No build, test, typecheck, or UI verification was run, per the user's instruction to defer verification and publication.

Connected the left-side Tunnels navigation to saved rules and live instances. Rules can be started on a matching connected SSH session, edited through the existing rule dialog, stopped, or deleted after confirmation that names the rule and clarifies that deletion does not stop an existing instance; non-loopback starts show the bound endpoint and target before acknowledgement, and duplicate starts for an active rule are disabled. No build, test, typecheck, or UI verification was run.

Expanded the security settings host trust display from a five-record preview to the full searchable append-only ledger, including current/history status, source, previous fingerprint and first/last-seen timestamps, with refresh and surfaced read errors. No build, test, typecheck, or UI verification was run.

Manual backup creation fills the restore path field with the returned SQLite snapshot path. The storage settings also provide a native single-file picker for older SQLite backups, filter to SQLite extensions, and retain manual path entry; cancellation leaves the current path unchanged. Only `dialog:allow-open` is granted, and the selected path still goes through the existing SQLite integrity/schema validation and restore flow. Cargo dependency metadata resolution updated the root lockfile without compiling. Generated Tauri ACL schemas and UI/runtime verification remain pending. No test, build, typecheck, or release command was run, per the user's instruction.

Added bounded local AI conversation history in SQLite, retaining up to 24 completed messages per conversation with a 32 KB per-message and 128,000-byte per-conversation message-content budget. The Rust boundary redacts messages and titles; attached context and partial responses are not persisted. Clearing affects only the active transcript; deleting a conversation requires confirmation, and at least one conversation remains. Existing `assistant_history` data migrates into one conversation after the new record is saved. Up to 10 conversations are supported, and only the selected transcript is used for follow-up requests. Redaction fixtures and runtime persistence checks remain pending. No test, build, typecheck, or release command was run, per the user's instruction.

## 2026-11-03 — bounded process inspection and confirmed termination

Implemented a Monitor sub-view with capped POSIX and Windows process probes, sanitized process names, CPU/memory details, explicit unsupported handling, and a single-process termination action. The backend caches only the latest snapshot per session for up to 60 seconds, rejects stale snapshot IDs and protected PIDs, rechecks process start identity and name immediately before signaling, and uses fixed commands with no user-supplied shell text or privilege escalation. Process arguments, environment variables and working directories are not collected. The UI confirmation names the host, PID, process and action and reports that a termination request was sent.

No tests, typecheck, build, live-host probe, or release command was run, per the user's instruction to defer verification and publication. POSIX PID identity checking has a narrow non-atomic race documented in ADR-0004; cross-platform runtime verification remains pending.

## 2026-11-03 — streamed local/remote SHA-256 comparison

Added a dual-pane action to compare a selected local regular file and remote regular file. Hashing uses a fixed 64 KiB buffer, an 8 GiB per-file limit, a 10-minute deadline, cancellation, and a maximum of two concurrent jobs. The result dialog identifies the host and both names, shows byte sizes and digests, and reports whether they match. Directories, symbolic links and special files are rejected; file size and modification metadata are checked around hashing. Paths and digests are not stored in comparison history.

No tests, typecheck, build, local-file exercise, SSH/SFTP host verification, or release command was run, per the user's instruction to defer verification and publication until environment variables are configured. Metadata checks cannot detect a replacement that preserves the reported size and modification time; runtime verification remains pending.

## 2026-11-03 — bounded directory difference preview

Added a dual-pane read-only directory preview that compares relative paths and metadata without reading file contents, creating transfer tasks, or modifying either tree. It reports local-only, remote-only, metadata-different, type-conflict, unsupported, and unchanged counts; sorts paths; returns at most 1,000 changed entries; and marks truncated results. Each side is capped at 5,000 entries and 16 directory levels, with a three-minute deadline, cancellation, and one active scan. Symlinks are not followed; special files, unsafe cross-platform names, and files missing required comparison metadata are surfaced as unsupported or rejected. The preview does not persist root paths or results.

No tests, typecheck, build, large-tree scan, Unicode/path fixture, cancellation exercise, SSH/SFTP host verification, or release command was run, per the user's instruction to defer verification and publication until environment variables are configured. The scan is a non-atomic metadata snapshot, and matching size plus modification time does not prove equal file contents.

Follow-up code review tightened cancellation cleanup: cancellation and the three-minute timeout now propagate through local filesystem and SFTP reads, and wait for the scan to close its remote directory handle and SFTP sessions before returning. The SFTP reader excludes `.` and `..` from the entry budget. No tests, typecheck, build, or live-host verification were run for this change.

## 2026-11-03 — non-secret connection profile export

Added a versioned `filex.connection-profiles` JSON export from the Connections pane. Schema version 2 includes ordered jump endpoint snapshots while omitting local profile IDs, credential references, private-key paths, live state, latency, and last-used data. Trust history, events, settings, transfers, snippets, and assistant conversations are not included. The native save dialog is opened by the backend, and the selected file is written through a same-directory temporary file with a 10,000-profile and 16 MiB cap. The UI explains the included endpoint/user fields and excluded data before opening the dialog.

No tests, typecheck, build, save-dialog interaction, cross-platform file-write verification, or release command was run for this change, per the user's instruction to defer verification until the environment is configured.

Follow-up review replaced whole-document JSON buffering with a streaming writer that enforces the 16 MiB cap before writing beyond it; over-limit exports discard the same-directory temporary file and do not persist the chosen destination. The native dialog title and filter label follow the saved Chinese or English locale. No build, test, typecheck, or desktop interaction was run for this follow-up.

## 2026-11-03 — user-selected full local backup export

Changed manual backup creation to open a localized native save dialog and write the SQLite snapshot to the selected path. The confirmation lists included profile metadata, private-key paths, trust history, transfer paths, snippets and assistant conversation text, and explains that OS credential secrets and private-key contents are excluded. Existing files are refused; cancellation creates no artifact. Scheduled backups remain under the app data directory, and successful manual backup paths continue to populate the restore field.

No tests, typecheck, build, backup/restore exercise, save-dialog interaction, or release command was run for this change, per the user's instruction to defer verification until the environment is configured.

## 2026-11-03 — user-selected diagnostics export

Changed the privacy-limited diagnostics JSON to use a localized native save dialog and a same-directory temporary file. The report remains limited to timestamp, app version, OS, architecture, schema version, credential-store availability, and the strict host-key-policy assertion; it excludes endpoints and user data. Cancellation creates no artifact, and serialized output is capped at 64 KiB.

No tests, typecheck, build, save-dialog interaction, privacy-boundary inspection, or release command was run for this change, per the user's instruction to defer verification until the environment is configured.

## 2026-11-03 — assistant request-boundary hardening

The Rust command now rejects unknown assistant modes, caps incoming context at 64 KiB before constructing a provider request, and admits only one active provider request per app process. Context over the cap receives a specific localized error. Existing prompt, history, provider response, timeout, cancellation, and redaction bounds remain in place.

No tests, typecheck, build, provider-boundary exercise, or release command was run for this change, per the user's instruction to defer verification until the environment is configured.

## 2026-11-03 — signed in-app updater integration (not verified)

Connected the settings update controls to signed Tauri updater commands. Each channel uses its own compile-time HTTPS feed and public key; checks return bounded release notes, and installation rechecks the feed and requires the reviewed version to match before downloading. Settings require an explicit install confirmation. Builds without the required key or feed report the channel as unconfigured; malformed updater configuration prevents checks and installation.

Enabled updater artifact generation in the Tauri bundle and configured the manually dispatched installer workflow to validate signing/feed configuration, upload signatures, and publish the platform-merged latest.json manifest.

No tests, typecheck, build, signed artifact generation, live manifest/signature check, installation, or release command was run for this change. The signing private key, updater public key and stable feed endpoint remain unconfigured; the current build cannot check or install updates.

Follow-up review now surfaces failed stop-generation requests as a localized assistant error and sanitized event, while leaving the response running until the backend reports completion or cancellation. No tests, typecheck, build, or UI interaction were run for this change.

## 2026-11-03 — SSH Config and runtime capability alignment

The profile editor now offers password authentication and identifies legacy key/Agent methods as unsupported. SSH Config imports assign password authentication because the file contains no password; an imported `IdentityFile` remains inert profile metadata and is called out in the import and inspector UI. A non-empty `ProxyJump` is retained for editing, shown with a warning, and rejected before host probing, reconnection, password storage, or authentication in both the session store and Rust runtime.

Source review only. Added Playwright coverage for password-only profile creation and visible Agent/ProxyJump preflight failures. Each E2E attaches browser diagnostics and asserts that uncaught page errors, console errors and failed requests are absent. The suite was not run. No tests, typecheck, build, live SSH connection, or desktop UI verification was run, per the user's instruction to defer testing until the environment is configured.

## 2026-11-03 — assistant provider-payload redaction fixture

Extracted provider-message assembly into a pure Rust function and added a unit-test fixture that checks prompt, selected context, and recent history for credential assignments, URL credentials, PEM private-key blocks, and a GitHub token pattern before serialization. The fixture source is present but was not executed. A transport-level mock-provider test is still open.

No tests, typecheck, build, or provider request was run, per the user's instruction to defer testing until the environment is configured.

## 2026-11-03 — remote forwarding policy denial classification

Mapped the SSH library's rejected `tcpip_forward` response to a dedicated `SSH_REMOTE_FORWARD_DENIED` application error. The error is non-retryable and localized with the relevant server forwarding policy settings; other SSH failures remain transport errors. Source review confirmed that the pinned `russh` implementation returns `RequestDenied` when the server rejects the TCP/IP forwarding request. Added a unit-test fixture for the classification, but did not execute it.

Source review only. No tests, typecheck, build, live SSH forwarding request, or release command was run, per the user's instruction to defer testing and publication until the environment is configured.

## 2026-11-03 — assistant provider transport boundary hardening

Extracted OpenAI-compatible request construction so the transport path can be inspected independently. The bearer authorization value is marked sensitive, and its temporary formatted copy is zeroized after the HTTP request is built. Added a loopback HTTP fixture that captures the request actually sent by `reqwest` and checks that prompt, context, private-key, and token secrets are absent from the body while redaction markers remain present.

Source review only. The transport fixture was not run. No tests, typecheck, build, provider request, or release command was run, per the user's instruction to defer verification and publication until the environment is configured.

## 2026-11-03 — assistant cancellation ingress and provider metadata hygiene

Moved the assistant's single-request guard ahead of provider-setting and keyring access so cancellation is available throughout setup and concurrent requests are rejected before credential retrieval or provider-message assembly. An RAII guard releases the active slot for all success and error exits, and biased cancellation selection avoids polling the HTTP send when a stop is already pending. Added a 15-second connection timeout while retaining the 90-second total request/stream timeout; redirects remain disabled. Persisted provider settings are validated before endpoint/model details are returned to the UI or used for a request. Assistant configuration now accepts only `provider-token` credential references, and replacement deletes only references of that type. Removed the provider endpoint from the provider-configured event details.

Source review only. No tests, typecheck, build, provider request, or release command was run, per the user's instruction to defer verification until the environment is configured.

## 2026-11-03 — assistant provider data-sharing consent

Added provider setup copy explaining that retention and training are controlled by the endpoint operator and are not verified by FILEX. External-data consent defaults off, is persisted with provider configuration, resets when a provider is replaced, and can be revoked without re-entering the API key. The Rust command rejects sends without current consent and serializes provider updates with consent changes; consent cannot be revoked while a request is active. Each request continues to show the selected context categories and estimated text size.

Source review only. No tests, typecheck, build, UI interaction or provider request was run, per the user's instruction to defer verification until the environment is configured.

## 2026-11-03 — loopback SSH lifecycle fixture source

Added a local russh server fixture with an ephemeral Ed25519 host key. The fixture source exercises host-key probing and mismatch rejection, password authentication, PTY greeting/input/echo, remote TCP-forward channel delivery, forwarding cancellation, disconnect and server shutdown. The fixture binds only to an ephemeral loopback port; `rand` is a test-only dependency for the ephemeral host key.

Source review only. The fixture was not run. No tests, typecheck, build, live SSH host connection, or release command was run, per the user's instruction to defer testing and publication until the environment is configured.

## 2026-11-03 — remote tunnel stop-state and cancellation reporting

Added a visible `stopping` state and made the stop command wait for listener cleanup before returning a terminal state. Remote SSH cancellation now has a five-second deadline; the local forwarded-channel route is closed after the attempt, and a denied or unconfirmed server cancellation produces a failed tunnel with a localized warning that the remote port may remain open until the SSH session is disconnected. Local listener state changes to stopped only after the socket is dropped. The tunnel views show stopping and surface the cancellation error.

Source review only. No test, typecheck, build, live SSH server cancellation-denial exercise, or release command was run, per the user's instruction to defer verification and publication until the environment is configured.

Follow-up source review found that session disconnect marked every tunnel stopped before the SSH session had closed, and that live backend state changes were not refreshed after start. Session teardown now marks active tunnels stopping, leaves local tunnel completion to the listener cleanup task, and marks a remote forward stopped only after the SSH disconnect succeeds. Tunnel workers own and abort their active bridge tasks before reporting completion, and each listener caps concurrent bridges at 64. The desktop close path now schedules bounded asynchronous session and tunnel cleanup before allowing process exit; the macOS window close button keeps its normal window-only behavior, while an application quit request uses the cleanup path. The tunnel store polls live instances every two seconds while they are starting, listening or stopping, and checks unconfirmed remote cancellation at a lower rate until disconnect resolves it. Stale snapshots cannot move a tunnel back to an earlier lifecycle state, and a stopping row keeps an idempotent stop action available after the current request returns. The polling timer is scoped to the store lifecycle. No tests, typecheck, build, or live-host verification were run.

## 2026-11-03 — assistant typed command draft preview

Added a local `command.draft` v1 display contract for completed Draft replies. Only supported shell fences are parsed; proposals are bounded to five blocks and 10,000 UTF-8 bytes, with hidden control and bidirectional-format characters rejected. FILEX assigns the draft-only risk class. An explicitly attached active-session snapshot stays in memory, is invalidated on target or connection-state changes, and is omitted from provider payloads and persisted transcripts. Restored draft text can be parsed into a targetless card. No terminal-send or execution action was added.

Source review only. No tests, typecheck, build, provider request, UI interaction, live SSH session, or release command was run, per the user's instruction to defer verification and publication until environment variables are configured.

Follow-up source review aligned the draft-mode system prompt with the local parser by requesting supported shell-fence labels and at most five command blocks. No tests, typecheck, provider request, build, or release command was run.

## 2026-11-03 — configurable foreground monitoring

Added a persisted monitor polling interval (15, 30 or 60 seconds) to safe settings, with matching browser normalization and backward-compatible Rust deserialization defaulting old settings to 30 seconds. Monitoring polls only while a connected session's Monitor view is open and the app window is visible and focused. Hiding or unfocusing the window stops the polling timer; returning to the foreground triggers a fresh sample. Changing the interval restarts the timer without discarding the current sample. Repeated failures use exponential backoff capped at five minutes, unsupported and permission-denied results stop automatic polling, and the panel explains the retry delay while preserving manual refresh.

Source review only. No tests, typecheck, build, UI interaction, cross-platform live-host verification, or release command was run, per the user's instruction to defer testing and publication.

## 2026-11-03 — assistant structured change-plan preview

Added the local `change-plan.draft` v1 display contract for completed Draft replies. The `filex-change-plan-v1` fence is parsed as strict JSON with exact field sets, bounded to five steps, three commands per step, 24,000 JSON bytes, 10,000 command bytes and bounded text fields. Unsupported shells, malformed fields, mixed-format responses, hidden controls and bidirectional-format characters do not produce a structured plan. FILEX sets the contract identity and draft-only risk; the card shows steps, commands, expected effects, rollback notes and the optional in-memory target, with no approval or execution action. Restored plans are parsed without a target. The Draft system prompt now requests this format for multi-step plans and the existing shell-fence format for single-command drafts.

Source review only. No tests, typecheck, build, provider request, UI interaction, live SSH session or release command was run, per the user's instruction to defer verification and publication until environment variables are configured.

## 2026-11-03 — SSH private-key authentication slice

Recorded ADR-0012 and wired `russh` public-key authentication through the strict host-key trust check, session coordinator, typed Tauri API, profile editor, native key-file picker, and passphrase dialog. Key files are read with a 1 MiB bound; the source buffer and passphrase leases are zeroized on drop. Passphrases use the existing `key-passphrase:<uuid>` OS-credential reference, and password/passphrase references are type-checked. Changing authentication method or private-key path clears the stored reference; successful profile deletion also removes its FILEX credential item on a best-effort basis. SSH Agent and `ProxyJump` remain blocked. SSH Config imports continue to keep `IdentityFile` inert until the user explicitly selects private-key authentication.

The existing `SessionRuntime` authentication-support fixture now reflects password and private-key support while keeping SSH Agent unsupported. Private-key file selection and public-key authentication have no loopback fixture or E2E assertion yet; those checks remain pending. Source review only. No test, typecheck, build, desktop dialog interaction, live-host connection, cross-platform check, or release command was run, per the user's instruction to defer verification and publication until the environment is configured.

## 2026-11-03 — user-selected local AI context files

Added a localized native file picker for an allowlist of text/configuration extensions. Rust revalidates regular-file type, extension, UTF-8, control characters and a 12 KiB read cap. The frontend receives only an in-memory reference ID, base filename, extension and byte length; Rust keeps the retained text buffer in a zeroizing memory entry with explicit release, a 15-minute expiry and periodic cleanup. When a file is attached, provider context includes its text after the existing best-effort redactor, prioritizes it within a combined 16,000-character context budget, and omits filename/path. File text, filename, path and reference are not written to conversation history, events or diagnostics. The UI previews the category and approximate outgoing size and warns that redaction is best-effort.

Source review only. No tests, typecheck, build, native picker interaction, provider request, UI interaction, or release command was run, per the user's instruction to defer verification and publication until environment variables are configured.

## 2026-11-03 — SSH Agent authentication slice

Recorded ADR-0013 and wired `russh` Agent signing through strict host-key verification, the session coordinator, Tauri command, typed API and connection editor. Unix reads the endpoint from `SSH_AUTH_SOCK`; Windows uses an explicit named pipe or the standard OpenSSH Agent pipe. FILEX binds the Agent to the verified SSH session before listing identities, disables forwarding, supports public keys and OpenSSH certificates, and attempts at most six identities. Agent operations use the configured connection timeout and close failed SSH handles with a one-second cleanup bound. Profiles store no Agent secret or identity comment. Structured errors distinguish unavailable Agent, timeout, failed binding, empty identity list, excess identities, signing failure and server rejection. ProxyJump remains blocked pending per-hop trust and credential design. Existing E2E source now expects three authentication options and the desktop-only boundary for browser SSH.

Source review only. No tests, typecheck, build, live Agent/SSH connection, cross-platform check, UI interaction or release command was run, per the user's instruction to defer verification and publication until the environment is configured.

## 2026-11-03 — ProxyJump route runtime source review

Recorded ADR-0014 and implemented the ordered saved-profile route in the SQLite-backed profile model and editor. Imported `ProxyJump` aliases remain inert until explicitly mapped; unresolved routes fail closed. Routes allow up to four direct hop profiles and reject duplicate, self, missing and nested references. The SSH runtime probes each hop through its authenticated upstream channel, checks that hop's host key, and then uses that profile's password, private key or local SSH Agent. The final PTY connection retains the upstream sessions and tears them down in reverse order.

Authentication commands resolve the current hop from the session route and verify the full ordered route plus a snapshot of each hop's endpoint, username, authentication method, key path and route references. Saving a credential after host-key confirmation remains allowed. A changed connection target or no-longer-trusted host aborts the route and closes its upstream sessions. Challenge and credential dialogs use the challenged hop's profile. The route lock is not held while opening network channels, pending routes are canceled during desktop shutdown, and canceled pre-authentication challenges release their route.

Source review only. No tests, typecheck, build, UI interaction, SSH connection, cross-platform check or release command was run, per the user's instruction to defer verification and publication until the development environment is configured.

## 2026-11-03 — terminal search, duplicate sessions and two-pane layouts (source review only)

Added the @xterm/addon-search package at version 0.15.0 for xterm scrollback search, case-insensitive matching, match decorations, result count, next/previous navigation, and the Ctrl/Cmd+F shortcut. Added duplicate-session, vertical split and horizontal split controls. Each split pane owns a separate SSH session, PTY, xterm renderer, input binding and resize path; removing a pane leaves its session tab available, while closing the tab disconnects and removes that session. Disconnected panes retain their local scrollback and expose a reconnect action. Search, split, pane, session and reconnect labels are localized in English and Simplified Chinese. Removed obsolete copy that said the SSH runtime was not yet connected.

No tests, typecheck, build, UI interaction, live SSH connection, cross-platform verification or release command was run, per the user's instruction to defer verification and publication until environment variables are configured.

## 2026-11-03 — file permission inspection (source review only)

Extended local and remote file-entry contracts with optional POSIX permission mode bits. Remote SFTP rows expose the server-provided mode; local Unix listings expose filesystem mode bits. Symlink metadata is not followed, and platforms or servers that do not provide mode bits display an unavailable marker. Both file panes show the mode in octal with a localized label and title.

No tests, typecheck, build, UI interaction, cross-platform filesystem verification, live SFTP connection or release command was run, per the user's instruction to defer verification and publication until environment variables are configured.

## 2026-11-03 — file moves and same-side regular-file copy (source review only)

Local and remote file operations now capture the active listing generation and refresh only when the same session and directory are still active. Move operations preserve the source name, check for an existing target, and reject moving a directory into itself. Remote deletion confirmation is bound to the host, SSH session generation, and directory; stale confirmation returns without deleting. Same-side local and remote copy supports regular files with an editable destination name; it preserves advertised permission bits, streams through a temporary sibling, checks remote target existence before work and immediately before commit, and attempts cleanup after failures. Remote copies are bounded to 8 GiB and ten minutes. Directory and symlink copy are explicitly unsupported in this slice.

Source review only. No tests, typecheck, build, local filesystem operation, live SFTP operation, UI interaction, cross-platform check or release command was run, per the user's instruction to defer verification and publication until environment variables are configured.

## 2026-11-03 — static P0 gap review (not verified)

At the time of this review, remaining P0 scope included terminal character-encoding selection and a persisted terminal palette, along with drag-and-drop and recursive directory copy/transfer, system CPU/swap/network-throughput metrics, and tunnel-rule auto-start. The terminal preferences and constrained tunnel auto-start were added in subsequent source slices below. The current queue still has cancellation, retry and interrupted-task recovery, but no interactive pause control.

This was a source review only. No tests, typecheck, build, UI interaction, live host operation, platform check or release command was run, per the user's instruction to defer verification and publication until environment variables are configured.

## 2026-11-03 — terminal encoding and palette preferences (source review only)

Added persisted terminal theme selection (match the application, dark or light) and terminal encodings (UTF-8, GBK, Big5, Shift_JIS and Windows-1252). Raw session output is decoded incrementally in the terminal pane and retained bytes are replayed when the encoding changes. UTF-8 keyboard and snippet input is converted with `encoding_rs` before it is written to SSH; invalid input and characters not representable by the selected encoding return structured localized errors. The bounded output buffer now tracks an absolute chunk offset so trimming old output does not cause a pane to skip new chunks. Older SQLite settings default to match-app and UTF-8, and frontend settings normalization applies the same defaults.

Source review only. No tests, typecheck, build, UI interaction, live SSH session, encoding round-trip fixture, cross-platform check or release command was run, per the user's instruction to defer verification and publication until environment variables are configured.

## 2026-11-03 — tunnel rule auto-start (source review only)

Added SQLite migration 7 for a persisted auto-start flag on tunnel rules. Authenticated SSH sessions trigger opted-in local or SOCKS rules after connection. The core accepts auto-start only for loopback binds and rejects remote-forward auto-start; the runtime store repeats the restriction before starting, skips already-active matching rules, and records rule-loading or startup failures in the event console. The rule editor disables auto-start for unsupported binds and displays the setting in the saved-rules list. Existing rules migrate with auto-start disabled.

Source review only. No tests, typecheck, build, UI interaction, SSH connection, tunnel start, migration run, cross-platform check or release command was run, per the user's instruction to defer verification and publication until environment variables are configured.

## 2026-11-03 — transfer pause, resume and progress controls (source review only)

Added queue pause and resume actions for queued and running uploads/downloads. Active stream copies use a bounded 64 KiB buffer, suspend between read/write chunks without discarding their temporary file or open SFTP stream, and continue on the same live session after resume. Stream byte-count writes are throttled to four per second, with pause and completion updates. Final commit is a short non-pausable state; cancellation is refused after that state begins. Disconnect, cancellation or application shutdown ends the current stream and cleans staging files on a best-effort basis; retry after the stream ends begins again from byte zero. Existing paused records recovered after process restart also restart from byte zero after the user reconnects.

Source review only. No tests, typecheck, build, UI interaction, live transfer, disconnect/reconnect exercise, cross-platform check or release command was run, per the user's instruction to defer verification and publication until environment variables are configured.

## 2026-11-03 — CPU, swap and network monitoring metrics (source review only)

Extended the typed monitor snapshot, defensive output parser, inspector panel and opt-in assistant summary with CPU utilization, swap usage and network receive/transmit rates. The Linux collector samples aggregate `/proc/stat` and `/proc/net/dev` counters around a one-second interval, reads swap values from `/proc/meminfo`, and excludes loopback traffic. macOS collects CPU from `top`, swap from `sysctl vm.swapusage`, and interface counters from `netstat`, excluding `lo0`. Windows reports processor load from CIM, page-file usage from `Win32_PageFileUsage`, and samples `Get-NetAdapterStatistics` for one second while excluding adapters named loopback, Teredo or ISATAP. Unavailable individual metrics remain null. Runtime accuracy, collector capability and adapter filtering remain unverified.

Source review only. No tests, typecheck, build, UI interaction, remote probe, cross-platform check or release command was run, per the user's instruction to defer verification and publication until environment variables are configured.

## 2026-11-03 — recursive directory copy, transfer and drag-and-drop (source review only)

Added native local-file/folder drop-to-upload and remote-entry drop-to-download. Dropped local paths are inspected individually by a typed Rust command before they become durable transfer tasks, so the bounded local browser listing does not limit drop discovery. Upload and download workers scan directory trees with 5,000-entry, 16-level and composed-path limits, reject symbolic links and special entries, and report aggregate byte progress. Missing destination roots are written to random sibling staging directories and renamed after success; overwrite into an existing directory uses merge semantics. Failed transfers attempt bounded best-effort staging cleanup, while failures in an existing merge may leave already completed files. Same-side local and remote directory copy also stages before commit and refuses an existing destination. Remote copy retains the 8 GiB and ten-minute limits. Cleanup uses bounded directory enumeration, closes the dedicated SFTP reader on success and error, and attempts to restore owner access to staged directories before deletion. Static review also added final remote target-path checks and source-path bounds to local tree copy.

Added a cancel action for same-side local and remote copies. Cancellation is honored during local traversal and chunked file copies, remote SFTP directory scans and stream copies. Final rename/commit is guarded as a non-cancellable state; local and remote staging is cleaned on cancellation on a best-effort basis. The local blocking worker retains its registry lease through cleanup, and the dialog only clears cancellation state when it still belongs to that operation. During application shutdown, the registry blocks new copies, requests cancellation of active copies and waits up to five seconds for their operation leases to finish before shutting down SSH sessions. If the wait expires, shutdown proceeds and staging cleanup remains best-effort.

Source review only. No tests, typecheck, build, UI interaction, local filesystem copy, live SFTP transfer, cross-platform check or release command was run, per the user's instruction to defer verification and publication until environment variables are configured.

## 2026-11-03 — release shared session-map locks before channel I/O (source review only)

Terminal writes and resizes now clone a per-terminal handle before awaiting channel operations, and disconnect closes that handle after removing the connection from the shared map. SFTP browse, preview, external-open, save, delete, create-directory, rename, move and copy paths obtain an owned session handle before opening or using SFTP. This prevents one slow channel operation from holding the registry lock for every session.

Source review only. No tests, typecheck, build, live SSH/SFTP operation or release command was run, per the user's instruction to defer verification and publication until environment variables are configured.

## 2026-11-03 — AI assistant failed-tunnel context (source review only)

Added an opt-in assistant context chip for one user-selected failed tunnel. The local selector shows the tunnel name and listener endpoint; provider context includes tunnel kind/state, the bind endpoint, target port, a target host only when it passes plain-hostname/IP validation, and the structured error code. Unsupported target host strings are omitted. Tunnel, profile and session IDs, names and credential fields are excluded. The disclosure lists the selected tunnel-failure category and includes it in the estimated outgoing size. If the selected tunnel is no longer in a failed state, the context selection clears. No execution tool or remote action was added.

Source review only. No tests, typecheck, build, provider request, UI interaction, tunnel operation, SSH connection or release command was run, per the user's instruction to defer verification and publication until environment variables are configured.

## 2026-11-03 — persisted profile favorites (source review only)

Added an accessible favorite toggle beside each connection profile and a favorites-only filter in the connection pane. Favorite changes use the existing typed profile update path and persist with the profile; the store reorders profiles with favorites first and keeps group/name ordering stable. The favorites filter respects the existing search query and has its own empty state. Groups and tags remain editable/searchable through the profile form and filter.

Source review only. No tests, typecheck, build, UI interaction, SQLite/browser persistence check, SSH connection or release command was run, per the user's instruction to defer verification and publication until environment variables are configured.

## 2026-11-03 — OpenSSH known_hosts import (source review only)

Added native file selection and a bounded preview for OpenSSH `known_hosts` files (2 MiB and 5,000 candidates). Exact hostnames/IP addresses and `[host]:port` entries are parsed; SSH public-key blobs are decoded and fingerprinted with SHA-256, with declared and blob key algorithms required to match. Hashed names, host patterns, marked entries, unsupported key types, malformed entries and conflicting keys are counted and skipped. The security settings preview displays candidate and current fingerprints, highlights trust changes, and requires confirmation before import. Commit rechecks every current fingerprint under an SQLite immediate transaction before atomically appending the batch; stale previews abort without writes. Added localized messages and the decision record in ADR-0016.

Source review only. No tests, typecheck, build, UI interaction, SQLite import, live SSH connection, cross-platform check or release command was run, per the user's instruction to defer verification and publication until environment variables are configured.

## 2026-11-03 — editable keyboard shortcuts and command palette (source review only)

Added a persisted shortcut contract, settings recorder with conflict/reserved-key feedback, per-section default reset, and centralized shortcut dispatch. Added a searchable, keyboard-navigable command palette for session, pane, settings and console actions. Updated the UX model and roadmap.

No tests, typecheck, build, keyboard interaction, settings migration exercise, or desktop UI verification was run, per the user's instruction to defer verification and publication until the environment is configured.

## 2026-11-03 — enhanced privacy-limited diagnostics snapshot (source review only)

Added the versioned `filex.diagnostics` v2 report with SQLite runtime/schema versions, database file size, quick integrity and foreign-key check states, credential-store state, and updater readiness for the selected channel. SQLite inspection runs in a blocking worker with a nonblocking repository lock; busy/poisoned lock and query failures are represented as `unavailable` without exporting raw errors. The report has no database path, connection/profile content, counts, event history, terminal or assistant data, or secrets. The localized Settings description lists the included and excluded categories. Output remains user-selected, atomically written and capped at 64 KiB.

Source review only. No tests, typecheck, build, desktop interaction, database integrity exercise, cross-platform check or release command was run, per the user's instruction to defer verification and publication until environment variables are configured.

## 2026-11-03 — bounded AI local-file comparison context (source review only)

Extended assistant context selection from one local text/configuration file to two. The typed Rust ingress caps each request at two unique short-lived references; each file retains the native-picker extension, UTF-8, control-character, regular-file and 12 KiB checks. The provider receives only ordered `file 1`/`file 2` labels and redacted text, never filenames, paths or reference IDs. The combined local-file text shares the existing 16,000-character context budget, marks truncation, remains outside transcript/event/diagnostics persistence, and cannot trigger a write or execution action. Added local selection chips, add/remove flow, disclosure sizing and Chinese/English copy. Recorded the design in ADR-0018.

Source review only. No tests, typecheck, build, provider request, UI interaction, runtime or cross-platform verification was run, per the user's instruction to defer verification and publication until environment variables are configured.

## 2026-11-03 — transient quick-connect sessions (source review only)

Added a dedicated Quick connect dialog reachable from the workspace, terminal empty state and `mod+k`. The typed input is validated at both the UI and Tauri boundaries; Rust builds a temporary password profile and binds it to the session ID only in `SessionRuntime`. Host-key evaluation still uses the existing durable trust ledger and explicit unknown/changed-key dialogs. After verification, the existing password dialog uses one-time copy and calls a command that wraps the supplied password in `Zeroizing` before the existing direct-route authenticator.

The runtime clears the temporary profile on route cancellation, authentication or transport failure, disconnect, remote PTY closure, backup restore reset and shutdown; the front-end clears its matching session map on the same lifecycle events. Terminal/tab naming, session status, Inspector profile context and assistant session labels resolve temporary profiles. Durable transfer queue actions, saved tunnel actions and duplicate-session actions are disabled for these sessions so an ephemeral profile ID cannot leak into persisted records. The decision and tradeoffs are recorded in ADR-0019.

Source review only. No tests, typecheck, build, UI interaction, live SSH connection, host-key challenge, credential/memory inspection, transfer guard, cross-platform check or release command was run, per the user's instruction to defer verification and publication until environment variables are configured.

## 2026-11-03 — platform-resolved settings data directory (source review only)

Replaced the Windows-only `%APPDATA%\FILEX` placeholder in Storage settings with a typed read-only runtime path result. The Tauri adapter resolves the application data directory through the platform path service and derives the managed backup location from it. Browser mode and path-resolution failure display a localized unavailable state.

Source review only. No tests, typecheck, build, UI interaction, native path-resolution exercise, Windows/macOS/Linux check or release command was run, per the user's instruction to defer verification and publication until environment variables are configured.

## 2026-11-03 — bounded opt-in terminal session logs (source review only)

Connected the previously inert terminal-logging setting to a real output sink. Settings now acts as a capability gate, while each connected session requires a host-specific confirmation that discloses raw terminal-output sensitivity and the 16 MiB cap. Only `TerminalOutputEvent::Data` bytes enter the sink; terminal input, password dialogs, selections, SFTP/AI content and event-console fields do not.

Rust owns up to eight session-scoped background writers, each with a nonblocking queue capped at 64 messages of 64 KiB, unique app-data filenames without host/profile metadata, Unix `0700` directory and `0600` file permissions where supported, per-file size enforcement and structured `active`, `inactive`, `limit_reached`, `interrupted` and `failed` states. Queue overflow or write failure stops the active log without delaying PTY delivery. Explicit stop, disabling the global Settings gate, disconnect, PTY closure and application shutdown cancel writers and wait up to two seconds for flush. Startup initialization removes FILEX terminal logs older than 30 days and prunes completed logs beyond the newest 24 while preserving active paths. Paths remain outside SQLite, backup, diagnostics, profile export and assistant context. The decision is recorded in ADR-0020.

Source review only. No tests, typecheck, build, UI interaction, live SSH output, file-permission check, size-limit exercise, backpressure exercise, shutdown flush, retention check, Windows/macOS/Linux check or release command was run, per the user's instruction to defer verification and publication until environment variables are configured.

## 2026-11-03 — Windows NSIS package

Generated the unsigned Windows x64 NSIS installer after the user requested local packaging.

| Check | Command | Observed result |
| --- | --- | --- |
| Front-end production build | `pnpm build` | Passed; Vue type checking and Vite production build completed |
| Desktop compile check | `cargo check -p filex-desktop --offline` | Passed after resolving pre-existing TypeScript and Rust compile blockers |
| NSIS package | `pnpm tauri build --bundles nsis` with Cargo offline mode | Passed; release binary and installer generated |

Artifact:

- `target/release/bundle/nsis/FILEX_0.1.0_x64-setup.exe`
- Size: 6,831,897 bytes
- SHA-256: `4267C37EC99178F6AE3842FCC118FCC6BB5D70097AD011BAB863724978EB6CFE`
- Authenticode: `NotSigned`

The local shell proxy pointed to an unavailable `127.0.0.1` endpoint. Cargo dependencies and the NSIS toolchain were fetched through verified direct/mirror downloads, then the package command was run with `CARGO_NET_OFFLINE=true`. Updater signing variables and feed endpoints remain unset, so this artifact is for local inspection only. No unit, integration, E2E, live-host, installer interaction or GitHub release/publish step was run.

## 2026-11-10 — process, network, interface, and route inspection

Implemented a session-scoped monitoring details workspace opened from the compact host panel. Processes shows the complete bounded 100-row snapshot and a selectable safe-detail pane. Network shows up to 128 interfaces and 500 endpoints, supports local interface switching while retaining wildcard listeners, and exposes a selectable endpoint detail pane. Routes shows up to 500 operating-system route records. The collectors use fixed bounded commands and do not read process arguments, environments, or working directories, elevate privileges, run traceroute, or contact a geolocation service.

Verification:

| Check | Result |
| --- | --- |
| `pnpm typecheck` | Passed |
| `pnpm lint` | Passed with zero warnings |
| `pnpm test` | 10 files, 35 tests passed |
| `pnpm build` | Production build passed; existing Monaco/main chunk-size warnings remain |
| `cargo fmt --all -- --check` | Passed |
| `cargo check --workspace` | Passed |
| `cargo test --workspace` | 30 Rust tests passed, including new safe-process and Linux network-parser fixtures |
| `cargo clippy --workspace --all-targets -- -D warnings` | Passed |

A controlled browser fixture rendered populated Process and Network detail states at 1440×900, a dark Process state at 1440×900, and Routes at 960×640. It exercised process/endpoint row selection, the `eth1` interface switch, tab switching, keyboard focus containment, Escape close, opener-focus restoration, and the minimum-size route table. The pages emitted zero errors; the 960×640 frame reported no document overflow and the dialog remained inside the 12 px viewport inset. Evidence screenshots were written to `test-results/monitor-details-processes-1440x900.png`, `test-results/monitor-details-processes-dark-1440x900.png`, `test-results/monitor-details-network-1440x900.png`, and `test-results/monitor-details-routes-960x640.png`.

Still outside this pass: accuracy against live Linux and Windows hosts, macOS network-inspection support, native screen-reader behavior, and packaged desktop interaction. Unsupported remote platforms return an explicit unsupported state rather than fabricated values.

