# FILEX changelog

## [Unreleased]

## [0.1.40] - 2026-12-25

### Fixed

- **Context Menu Layout, Submenu Clipping & Direct External Editor Action / 右键菜单布局裁切修复与「打开方式 -> 外部编辑器」直达入口** (`src/domain/contextMenuPosition.ts`, `src/components/files/FileContextMenu.vue`, `src/components/connections/ConnectionContextMenu.vue`, `src/styles/workbench.css`, `src/styles/hig-theme.css`, `tests/externalEditorsAndContextMenu.test.ts`):
  - Moved `.file-context-submenu` out of scrollable `.file-context-menu` containers into sibling `position: fixed` layers with viewport-aware LTR/RTL flipping and clamping, eliminating horizontal scroll shift and right-edge clipping at larger UI font sizes.
  - Replaced rigid menu widths with bounded `max-content` sizing, prevented flex shrinking of menu items/separators, added hover-out and scroll synchronization, and added a direct **External editor** (`外部编辑器`) action under **Open with** (`打开方式`).
- **External Editor Re-open & Windows Path Launching (`winc.exe`, `.cmd`/`.bat`) / 外部编辑器重复打开无响应与 Windows 路径启动修复** (`src/stores/externalEditors.ts`, `src/components/files/FileBrowserPanel.vue`, `src-tauri/src/external_editor.rs`, `tests/externalEditorsAndContextMenu.test.ts`):
  - Removed the silent no-op short-circuit in both `useExternalEditorsStore.openRemote` and Rust `open_remote_file_in_editor` so opening an already-watched or synced remote file re-launches the configured external editor without resetting pending local-change tracking (and cleanly recreates stale or missing temp copies).
  - Stripped Windows `\\?\` verbatim prefixes in `normalize_editor_path` and `launch_editor`, and applied `CREATE_NO_WINDOW` only for `.cmd`/`.bat` wrappers.

## [0.1.39] - 2026-12-14

### Changed

- **Settings Dialog Visual Polish (AI Assistant, MCP Permissions & Storage/Backup) / 设置弹窗视觉与布局美化（AI 助手、MCP 权限与存储备份）** (`src/components/settings/AssistantSettingsPanel.vue`, `src/components/settings/SettingsDialog.vue`, `src/styles/workbench.css`, `src/i18n/locales/zh-CN.ts`, `src/i18n/locales/en-US.ts`):
  - Rebuilt the **Allow sending selected data** (`允许外发所选数据`) consent card with `minmax(0, 1fr) auto` layout, a status icon badge, a monospace recipient pill, and calm card elevation once consent is granted.
  - Redesigned the shared 3-tier permission selector in both **AI Assistant** (`AI 聊天窗口命令执行权限`) and **MCP Diagnostics** (`MCP 访问权限`) into a recessed rounded card group with three equal-height radio cards, single-line icon + title + radio-dot headers, full-width descriptions, and quiet neutral unselected surfaces.
  - Grouped **Storage & Backup** (`存储与备份`) into structured cards: a full-width monospace data directory field with one-click copy, a 3-way segmented control (`Daily` / `Weekly` / `Off`) for automatic backup, a naturally sized manual backup button, and a unified **Restore backup** card combining path input, file picker, and destructive restore action without duplicate labels.

## [0.1.38] - 2026-12-10

### Added

- **Multi-Conversation Support (up to 200) & Conversation Manager Dialog / AI 多会话支持（最多 200 个）与会话管理弹窗** (`src-tauri/src/lib.rs`, `src/domain/assistantConversations.ts`, `src/api/domain/assistantApi.ts`, `src/stores/assistant.ts`, `src/components/assistant/AssistantConversationsDialog.vue`, `src/components/assistant/AssistantPanel.vue`, `src/styles/workbench.css`, `zh-CN.ts`, `en-US.ts`, `tests/assistantConversations.test.ts`):
  - Raised the local AI assistant conversation limit from `10` to `200`, while keeping the quick header dropdown focused on the 10 most recently updated conversations with a "View more / Manage conversations" trigger.
  - Added a searchable `AssistantConversationsDialog` modal supporting inline rename, single/batch clear, and single/batch delete (backed by atomic `clear_assistant_conversations` and `delete_assistant_conversations` Rust commands, auto-resetting to a fresh blank conversation if all are deleted).

### Fixed

- **AI Auto-Diagnose Stall Prevention, Resilient Exec Parsing & Stream Completeness / AI 自动诊断防卡住、命令块容错解析与流式截断恢复** (`src-tauri/src/lib.rs`, `src/api/domain/assistantApi.ts`, `src/domain/assistantExec.ts`, `src/stores/assistant.ts`, `src/components/assistant/AssistantPanel.vue`, `src/styles/workbench.css`, `zh-CN.ts`, `en-US.ts`, `tests/assistantExec.test.ts`):
  - Added `finishReason` and `streamIncomplete` metadata to SSE `AssistantChunk` events to detect `finish_reason: "length"` truncation and premature stream EOF instead of silently stopping.
  - Hardened `filex-exec-v1` JSON parsing to repair common unescaped shell backslashes (e.g., `\s`, `\|`), raw newlines, and trailing commas while preserving all length, control-character, and Rust command-classification guardrails.
  - Eliminated duplicate consecutive `user` command-output turns in auto-diagnose follow-ups, added bounded single-retry recovery for malformed/truncated/unfulfilled diagnostic replies, preserved malformed `filex-exec-v1` text in the transcript, and added an inline pause notice with a one-click Continue action.

## [0.1.37] - 2026-12-09

### Fixed

- **File Table Row Borders & Settings Control Group Overflow / 文件列表行边框过粗与设置页 MCP 按钮溢出修复** (`src/styles/workbench.css`, `src/styles/hig-theme.css`):
  - Reset native `<button>` borders (`border: 0`) on `.file-row` and `.file-table-row` so default browser outset borders no longer render thick bright outlines around file browser rows.
  - Updated `.setting-row:has(> .setting-control-group)` to `grid-template-columns: minmax(0, 1fr) auto` with `flex-wrap: wrap` and `justify-content: flex-end`, preventing the `Copy HTTP Config` (`复制 HTTP 配置`) button from clipping outside the Settings viewport.
- **MCP Stdio Bridge Runtime Discovery & Proxy Bypass / MCP Stdio 桥接运行时发现与本地代理绕过** (`src-tauri/src/mcp_diagnostics.rs`, `docs/ROADMAP.md`, `docs/VERIFICATION.md`, `docs/adr/ADR-0033-mcp-terminal-diagnostics.md`):
  - Discover `dev.filex.workbench` runtime metadata file and bypass system HTTP proxies in the stdio MCP bridge.

## [0.1.36] - 2026-12-09

### Added

- **Multi-Select UI & Terminal Font Stack Pickers with Bundled HarmonyOS Sans SC Fallback / 界面与终端多选字体栈选择器（默认内置华为鸿蒙中文回退）** (`FontStackSelect.vue`, `fontOptions.ts`, `SettingsDialog.vue`, `crates/filex-core/src/lib.rs`, `src/bootstrap.ts`, `src/stores/settings.ts`, `src/runtime/safeSettingsRepository.ts`, `src/domain/terminalInteractions.ts`, `src/styles/theme.css`, `en-US.ts`, `zh-CN.ts`, `tests/fontOptions.test.ts`):
  - Added priority-ordered multi-select font pickers for both UI and terminal fonts in Settings with live CJK/Latin preview, up/down priority reordering, bundled `HarmonyOS Sans SC` badge, and expanded font-stack length limit (`320` chars).
  - Included bundled `HarmonyOS Sans SC` as the default CJK fallback in `DEFAULT_TERMINAL_FONT_FAMILY` (with automatic migration from legacy stacks), placed `HarmonyOS Sans SC` first in `--font-ui`, and synchronized `--font-ui` / `--terminal-font-family` during bootstrap and runtime.

### Fixed

- **Terminal Toolbar Layout Button Background & Hover States / 终端工具栏按钮默认底色与悬停状态修复** (`src/components/terminal/TerminalWorkspace.vue`):
  - Aligned `.terminal-layout-button` (split vertical/horizontal, terminal log toggle, command bar toggle) with `.icon-button` by adding `background: transparent`, `padding: 0`, `27px × 27px` sizing, `var(--radius)` corners, press scale feedback, and active-hover primary tint so default and hover backgrounds are no longer inverted by native button styling.
- **UI Occlusion, Modal Containment & Toolbar Wrapping / 界面遮挡、弹窗裁剪与工具栏换行修复** (`src/styles/hig-theme.css`, `src/styles/workbench.css`, `src/components/inspector/InspectorPane.vue`, `src/components/terminal/TerminalWorkspace.vue`, `e2e/ui-occlusion.spec.ts`):
  - Removed `backdrop-filter` from structural pane containers so CSS containing blocks no longer trap nested `position: fixed` dialogs and context menus inside pane bounds.
  - Fixed toolbar wrapping and overflow clipping across the Inspector file pane, file browser headers, context menus, Settings project links, and session tab bar, verified by an automated Playwright geometric/hit-test occlusion audit (`e2e/ui-occlusion.spec.ts`).

## [0.1.35] - 2026-12-09

### Changed

- **Apple HIG Aesthetic Polish, Tokens & Spacing Refinement / Apple HIG 风格视觉、材质与间距升级（零布局与功能改动）** (`src/styles/theme.css`, `src/styles/hig-theme.css`, `src/main.ts`, `src/components/connections/ConnectionsPane.vue`, `src/components/terminal/TerminalWorkspace.vue`, `docs/UX_DESIGN.md`, `docs/prototypes/filex-hig-prototype.html`):
  - Upgraded dark and light semantic palettes to Apple HIG-inspired Obsidian Dark and Sequoia Light luminance tiers, adding translucent vibrancy surfaces (`--hig-sidebar-bg`, `--hig-toolbar-bg`, `--hig-glass-bg`, `--hig-menu-bg`), subtle top specular edges, hairline separators, and fixing `#app` / `html` background bleeding in Light Mode.
  - Defined missing concentric optical corner-radius tokens (`--radius-control: 6px`, `--radius: 7px`, `--radius-panel` / `--radius-card` / `--radius-popover: 10px`, `--radius-dialog: 14px`) and smooth Apple easing across buttons, inputs, tabs, segmented controls, cards, frosted modal sheets, Spotlight command palette, and translucent context menus.
  - Refined optical spacing and visual noise without altering any workbench layout or feature: unified 44 px translucent top bar, macOS segmented navigation tabs and source-list rows, floating rounded active session tabs, borderless hover-lit terminal quick-ops chips, crisp 1 px visual hairline pane resizers inside 5 px hit targets, and Finder-inspired file browser surfaces.

## [0.1.34] - 2026-12-08

### Added

- **Persistent MCP Bearer Auth Token / MCP 访问令牌持久化（仅手动刷新才变更）** (`crates/filex-credentials`, `src-tauri/src/mcp_diagnostics.rs`, `src-tauri/src/lib.rs`, `docs/adr/ADR-0033-mcp-terminal-diagnostics.md`, `zh-CN.ts`, `en-US.ts`):
  - Added `CredentialKind::McpAuthToken` (`mcp-auth-token:<uuid>`) and `McpTokenPersistence` so the high-entropy MCP Bearer token is lazily generated and persisted in the OS credential store (with only an opaque reference saved in SQLite `app_settings`, never in `SafeSettings` or logs).
  - The token remains stable across app restarts, upgrades, port/mode changes, and MCP disable/re-enable cycles, rotating only when the user explicitly triggers **Rotate token** (`regenerate_mcp_token`), with fail-closed protection if an existing persisted reference cannot be updated.
- **MCP SFTP File Upload Tool (`upload_remote_file`) / MCP SFTP 文件上传工具** (`src-tauri/src/session_runtime.rs`, `src-tauri/src/mcp_diagnostics.rs`, `docs/adr/ADR-0033-mcp-terminal-diagnostics.md`, `zh-CN.ts`, `en-US.ts`):
  - Exposed `upload_remote_file` in `non_destructive` and `full_access` MCP access modes (omitted and rejected in `read_only`) to stream local regular files up to 256 MiB (300 s timeout, 315 s stdio bridge timeout) over SFTP using 64 KiB chunks and atomic staging + rename commit.
  - Defaults to `overwrite: false`, supports both explicit remote file paths and existing remote directories, rejects path traversal (`..`) and sensitive local source paths in all modes, and rejects sensitive remote targets in `non_destructive` mode.

## [0.1.33] - 2026-12-08

### Added

- **Prompt-Guarded Periodic Idle Keepalive Input / 终端定时输入保活（防远端 Bash TMOUT 登出）** (`crates/filex-contracts`, `crates/filex-core`, `src-tauri/src/session_runtime.rs`, `src-tauri/src/lib.rs`, `SettingsDialog.vue`, `safeSettingsRepository.ts`, `zh-CN.ts`, `en-US.ts`):
  - Upgraded `terminalAntiIdleSeconds` to default to `180` seconds (`60 / 120 / 180 / 300` seconds or `Off`, taking effect immediately on connected SSH sessions) and send an empty Enter (`\r`) to reset GNU Bash `TMOUT` while preserving working directory, `su` context, and active shell state without disconnecting or reconnecting.
  - Added three safety guards (`TerminalPromptState` + `update_unsubmitted_input`): skips idle input whenever there is unsubmitted user typing, whenever an alternate-screen TUI (`vim`, `top`, `htop`, `less`, `nano`) is active (including escape sequences split across packets), or whenever the current line is not a clean shell prompt (skipping running commands, password prompts, `[y/N]` confirmations, `--More--`, and continuation `>` prompts).
- **Left-Click Copy Inside Terminal Selection / 终端选中文本区域左键点击复制** (`src/domain/terminalInteractions.ts`, `src/components/terminal/TerminalPane.vue`):
  - Clicking the left mouse button strictly inside an existing terminal text selection (without dragging or holding modifier keys) copies the selected text to the clipboard; clicking outside the selection clears it without copying.

## [0.1.32] - 2026-12-07

### Fixed

- **SSH Idle Keepalive, OS TCP Keepalive, Terminal Anti-Idle & Auto-Reconnect Reliability / SSH 空闲保活、TCP Keepalive、终端防空闲断开与自动重连修复** (`crates/filex-ssh`, `crates/filex-contracts`, `crates/filex-core`, `src-tauri/src/session_runtime.rs`, `src-tauri/src/lib.rs`, `src-tauri/src/external_launch.rs`, `SettingsDialog.vue`, `sessions.ts`, `safeSettingsRepository.ts`):
  - Removed the hardcoded 60-second client-side `inactivity_timeout` and relaxed `keepalive_max` to `0` in `filex-ssh` so live SSH sessions (including local bastion proxies that ignore `keepalive@openssh.com` and sessions with keepalive set to `60s` or `off`) are never dropped by the client itself while idle.
  - Enabled OS-level TCP `SO_KEEPALIVE` (via `socket2`) and `TCP_NODELAY` on both direct and proxied SSH sockets, and synchronized SSH keepalive settings immediately on app startup and whenever settings are saved.
  - Added an optional **Terminal anti-idle** (`terminalAntiIdleSeconds`: Off / 60s / 180s / 300s) setting that takes effect immediately on connected SSH sessions (sending a NUL byte after idle periods to prevent remote `TMOUT` / bastion idle logouts, with RAII cleanup on disconnect), exposed the `15s` keepalive option in Settings, expanded bounded auto-reconnect up to `10` attempts, and fixed `autoReconnect` bugs where a first failed attempt (`failed` state) or concurrent disconnects sharing `busy` aborted remaining retries.

## [0.1.31] - 2026-12-06

### Added

- **Unified Multi-Protocol Add/Edit Connection Dialog, Sidebar Type Filters & Protocol Icons / 统一多协议连接入口、按类型筛选与协议图标** (`AddProfileDialog.vue`, `ConnectionsPane.vue`, `ConnectionContextMenu.vue`, `ProtocolConnectDialog.vue`, `unifiedConnections.ts`, `localTerminals.ts`, `App.vue`, `WorkbenchShell.vue`):
  - Consolidated `SSH`, `VNC`, `RDP`, `FTPS / FTP`, `Telnet`, `Serial`, and saved `Local Terminal` presets into the single unified **Add / Edit Connection Profile** dialog with a pinned 4-column protocol selector bar, protocol-specific form fields/defaults, and clean `640px` spacing.
  - Unified all connection types into the left connection tree with color-coded `22×22` protocol icons, protocol badges, wrapping compact connection-type filter chips (`All`, `SSH`, `VNC`, `RDP`, `FTPS / FTP`, `Telnet`, `Serial`, `Local`), favorites, search, right-click actions, and a dedicated `ProtocolConnectDialog.vue` for VNC/RDP/FTPS TLS fingerprint verification & credential entry.
  - Retired the two redundant standalone management modals (`RemoteDesktopDialog.vue`, `ProtocolsDialog.vue`) while preserving separate typed backend storage tables and protocol security boundaries.

## [0.1.30] - 2026-12-06

### Fixed

- **Remote Desktop & Non-SSH Protocol Dialog Layouts / 远程桌面与多协议弹窗布局修复** (`RemoteDesktopDialog.vue`, `ProtocolsDialog.vue`, `AddProfileDialog.vue`, `TunnelDialog.vue`, `RemoteDesktopWorkspace.vue`, `FtpWorkspace.vue`, `en-US.ts`, `zh-CN.ts`):
  - Fixed CSS Grid row definitions (`grid-template-rows`) in `ProtocolsDialog.vue` and `RemoteDesktopDialog.vue` so the dialog body is never crushed or clipped by the shared `.dialog` 3-row template, adding standard `dialog-footer` action bars, `16px 20px` body padding, independent pane scrolling, stable tab heights, and responsive narrow-viewport (`<= 760px`) stacking.
  - Wrapped all semantic color tokens (`--border`, `--card`, `--muted`, `--muted-foreground`, `--primary`, `--accent`, `--destructive`, `--success`) in `hsl(...)` across `RemoteDesktopDialog.vue`, `ProtocolsDialog.vue`, `RemoteDesktopWorkspace.vue`, and `FtpWorkspace.vue` so dark and light themes render consistently.
  - Added dedicated `protocols.emptyList` copy, full-width VNC username alignment, cleaner X11 checkbox baseline alignment in `AddProfileDialog.vue`, and fixed the `TunnelDialog.vue` submit-button disabled check for `http_connect` rules.

## [0.1.29] - 2026-12-06

### Added

- **HTTP CONNECT Port Forwarding Rules & X11 Forwarding (Phase 7A / ADR-0035)** (`crates/filex-contracts`, `crates/filex-core`, `crates/filex-storage`, `crates/filex-ssh`, `src-tauri/src/session_runtime.rs`, `TunnelDialog.vue`, `TunnelsPane.vue`, `AddProfileDialog.vue`):
  - Added `TunnelKind::HttpConnect` persisted rules and bounded local HTTP CONNECT proxy listener forwarding through SSH `direct-tcpip` (strict `CONNECT host:port HTTP/1.x`, 16 KiB header cap, 64-connection cap, non-loopback confirmation, and loopback auto-start).
  - Added opt-in SSH X11 forwarding (`X11ForwardingConfig`) with per-session random spoofed `MIT-MAGIC-COOKIE-1` isolation so the remote host never receives the local workstation's real `.Xauthority` secret, bridging verified X11 channels to local Unix sockets or TCP displays with deterministic cleanup on disconnect.
- **Unified Multi-Protocol Host Trust Ledger (Phase 7B / ADR-0036)** (`crates/filex-tls`, `crates/filex-storage` Migration v13, `SettingsDialog.vue`):
  - Extended `host_trust_records` and `HostTrustService` across `ssh`, `vnc_tls`, `rdp_tls`, and `ftps_tls` endpoints with SHA-256 certificate pinning (`filex-tls` custom `ServerCertVerifier`), subject/expiry metadata, unknown-first verification, and hard blocking on changed certificates before credentials are sent.
- **VNC & RDP Remote Desktop Tabs (Phase 7C–7D / ADR-0036 & ADR-0037)** (`crates/filex-vnc`, `crates/filex-rdp`, `src-tauri/src/remote_desktop_runtime.rs`, `remoteDesktopApi.ts`, `stores/remoteDesktop.ts`, `RemoteDesktopWorkspace.vue`, `RemoteDesktopDialog.vue`):
  - Added pure-Rust RFB 3.8 / VeNCrypt TLS VNC client with certificate pinning, zero-local-port SSH `direct-tcpip` relay for loopback-only (`127.0.0.1`) servers, explicit unencrypted direct-VNC confirmation, bounded RGBA framebuffer + dirty-rect PNG backpressure, and tabbed `<canvas>` workspace.
  - Added pure-Rust RDP client with X.224 + TLS certificate pinning consistent with SSH host verification, OS-credential-store password handling, scancode/pointer input, special key combos (`Ctrl+Alt+Del`), scale modes, and optional SSH relay.
- **Non-SSH Protocol Expansion: FTPS/FTP, Telnet & Serial (Phase 8 / ADR-0038)** (`crates/filex-ftp`, `crates/filex-telnet`, `crates/filex-serial`, `src-tauri/src/non_ssh_runtime.rs`, `protocolsApi.ts`, `stores/protocols.ts`, `FtpWorkspace.vue`, `ProtocolsDialog.vue`):
  - Added independent FTPS/FTP connection profiles and file-only workspace (`FtpWorkspace.vue`) defaulting to Explicit FTPS with unified TLS certificate pinning, Implicit FTPS support, and explicit plaintext warnings for plain FTP.
  - Added independent RFC 854 Telnet client (NAWS resize, TTYPE, outbound proxy support, explicit unencrypted warning) and cross-platform Serial port terminal transport (Windows `windows-sys` COM ports & Unix `libc` `termios` without `libudev` system dependency), both rendering through FILEX's xterm.js workspace.

## [0.1.28] - 2026-12-05

### Added

- **AI Chat 3-Tier Persisted Execution Policy / 内置 AI 聊天窗口三档持久化命令执行权限** (`AssistantPanel.vue`, `AssistantSettingsPanel.vue`, `assistant.ts`, `assistant_exec.rs`, `src-tauri/src/lib.rs`): added an independent persisted `assistantExecPolicy` setting (`read_only` default, `non_destructive`, `full_access`) enforced at the Rust `execute_assistant_command` boundary. Upgrading requires explicit confirmation (shared danger dialog for `full_access`) and displays a persistent amber (`non_destructive`) or rose/red `role="alert"` (`full_access`) warning banner in both the AI chat panel and Settings with a one-click action to return to `read_only`.
- **MCP 3-Tier Access Modes / MCP 三档访问权限** (`SettingsDialog.vue`, `mcp_diagnostics.rs`, `crates/filex-contracts`, ADR-0033): expanded `mcpAccessMode` to `read_only` (default), `non_destructive` (exposes `run_command` for read-only and non-destructive mutations while rejecting `destructive` and `blocked` commands at the Rust boundary), and `full_access` (all non-`blocked` commands), with confirmation on upgrades, persistent tier warnings, and automatic reset to `read_only` when disabling MCP.

## [0.1.27] - 2026-12-04

### Added

- **MCP Access Modes / MCP 权限模式** (`SettingsDialog.vue`, `mcp_diagnostics.rs`, ADR-0033): added explicit `read_only` and `full_access` access levels. Read-only remains the default; disabling MCP resets it to read-only. Selecting full access requires a shared danger confirmation and shows a persistent red warning that token-holding MCP clients can execute arbitrary non-interactive SSH commands without a per-command FILEX prompt. The backend exposes `run_command` only in full-access mode and bounds commands to 2,000 bytes, 32 KiB output and 15 seconds.

### Fixed

- **Connection Tree State Parity / 连接状态同步** (`src/domain/connectionStatus.ts`, `ConnectionsPane.vue`, `TerminalWorkspace.vue`): connection rows, recent connections and session tabs now derive status from the same live session state instead of the persisted profile's idle status, keeping connected, reconnecting, disconnected and failed states visually consistent.
- **MCP Confirmation Layering / MCP 确认层**: moved the shared confirmation dialog above Settings and strengthened destructive-dialog color treatment so MCP full-access consequences remain visible and operable while Settings is open.

## [0.1.26] - 2026-12-03

### Added

- **Resizable File Table Column Headers** (`src/domain/fileTableColumns.ts`, `FileBrowserPanel.vue`, `src/styles/workbench.css`, `tests/fileTableColumns.test.ts`): added draggable column resize handles on all 6 file browser header columns (`Name`, `Size`, `Type`, `Modified`, `Permissions`, `Owner/Group`) with zero-jump initial width snapshotting, per-pane persistence (`local` / `remote`), double-click / `Home` reset to default proportional widths, keyboard arrow resizing, RTL support, and synchronized horizontal scrolling (including virtualized lists) so long filenames can be widened up to `1200px` cleanly.

## [0.1.25] - 2026-12-03

### Fixed

- **AI Assistant SSE Response Safety Limits** (`src-tauri/src/lib.rs`, `docs/AI_ASSISTANT_DESIGN.md`): raised raw SSE response collection bounds from 1 MB to 16 MiB and per-line/event buffer bounds from 250 KB to 1 MiB to handle verbose OpenAI-compatible SSE envelopes and long reasoning-model outputs without false `ASSISTANT_RESPONSE_LIMIT` failures, while bounding emitted visible text to 1 MiB and scanning incoming chunks line-by-line.

## [0.1.24] - 2026-12-01

### Added

- **AI Assistant Target Connection Memory & Multi-Host Collaborative Analysis** (`src/domain/assistantTargets.ts`, `src/domain/assistantExec.ts`, `src/stores/assistant.ts`, `AssistantPanel.vue`, `src-tauri/src/lib.rs`): added a multi-select target connection picker in the AI Assistant that remembers the last selected connection(s) across restarts, supports attaching and diagnosing multiple connected SSH servers collaboratively (with per-target `filex-exec-v1` routing and isolated session approvals), and offers 1-click reconnect for remembered offline profiles.
- **Last-Visited Remote Path Memory per Connection Name** (`src/domain/lastVisitedPath.ts`, `FileBrowserPanel.vue`): remembered the last visited SFTP directory keyed by connection name and automatically restored it on next open with graceful fallback to `.` if the path is no longer accessible.
- **Directory Navigation Locate-Current-Folder Button** (`DirectoryTree.vue`, `DirectoryTreeNode.vue`, `FileBrowserPanel.vue`): added a locate icon button in the directory tree header that expands ancestors, smoothly scrolls to the active folder, and briefly highlights it.
- **Terminal Command History Window & Hold-Alt Shortcut (Latest 30 Commands)** (`CommandHistoryDialog.vue`, `TerminalQuickOpsBar.vue`, `TerminalPane.vue`, `WorkbenchShell.vue`, `src/domain/terminalCommandTracker.ts`, `src/domain/terminalInteractions.ts`, `crates/filex-core/src/command_history.rs`): added a **History** (`历史命令`) button to the left of **System** (`系统监控`) and a global long-press `Alt` trigger to open a searchable recent-30 command history dialog supporting copy, insert into terminal, and insert-and-run (`Enter`), along with automatic terminal command capture that filters out sensitive prompts, secrets, and alternate-screen TUI sessions.

### Fixed

- **Dual-Pane File Browser Table Layout & Missing Filenames** (`src/styles/workbench.css`): scoped `.file-browser-dual .file-row` to `:not(.file-table-row)` and enabled inline container queries on `.file-browser-panel .file-browser-pane` so split dual-pane file listings preserve column alignment and display full filenames cleanly.

## [0.1.23] - 2026-12-01

### Added

- **Multi-Direction Resizable & Expandable Activity Drawer** (`TaskDrawer.vue`, `src/domain/taskDrawerResize.ts`, `safeSettingsRepository.ts`, `crates/filex-contracts`, `crates/filex-core`):
  - Added top-edge, inline-start edge, and top-inline-start corner drag handles (with RTL support, keyboard arrow resizing, and text-selection suppression during drag) plus a header **Expand / Restore** toggle button.
  - Added persisted `taskDrawerWidth` (`420–2400 px`, default `720 px`, backward-compatible with older settings files) and expanded `taskDrawerHeight` (`96–1600 px`, default `260 px`).

### Fixed

- **Clipped Transfer Status & Speed in Activity Drawer** (`TaskDrawer.vue`, `workbench.css`): widened the transfer progress column responsively, allowed transfer status/bytes/speed badges to wrap cleanly without truncation, stacked progress cleanly in narrow widths via container queries, made drawer tabs horizontally scrollable, and added full-path hover tooltips.
- **Windows Stack Budget for File Copy & Checksum Futures** (`src-tauri/src/lib.rs`, `src-tauri/src/session_runtime.rs`): heap-allocated 64 KiB stream-copy and SHA-256 checksum buffers (`vec![0_u8; ...]`) so async futures stay compact within Windows thread stack budgets, backed by a regression size test.

## [0.1.22] - 2026-11-26

### Added

- **Zhipu Token Plan AI Provider Preset** (`src/domain/assistantProviders.ts`, `docs/ROADMAP.md`, `tests/assistantProviders.test.ts`): added a dedicated `Zhipu Token Plan` preset (`https://open.bigmodel.cn/api/coding/paas/v4`, default model `glm-5.3-flash`, plus `glm-5`, `glm-4.7`, `glm-4.6`, `glm-4.5`, `glm-4.5-air`) separate from standard Zhipu.
- **Terminal CWD Tracking Fallback** (`src/domain/terminalCwd.ts`, `TerminalPane.vue`): added interactive `cd` command-line tracking alongside OSC 7 directory detection so File Browser Follow Terminal stays in sync on shells without OSC 7 hooks.

### Fixed

- **WebView2 Drag Freeze & Non-Blocking Local Directory Listing** (`FileBrowserPanel.vue`, `DirectoryTree.vue`, `DirectoryTreeNode.vue`, `InspectorPane.vue`, `src-tauri/src/lib.rs`): resolved Windows WebView2 drag freezes in the file browser/directory tree and moved `list_local_directory` onto `tokio::task::spawn_blocking`.
- **SFTP & SSH Channel Timeouts** (`crates/filex-ssh/src/lib.rs`, `src-tauri/src/session_runtime.rs`, `src/stores/sftp.ts`): added connection-timeout guards around SFTP subsystem initialization and `exec` channel opening, bounded directory enumeration (`read_dir_truncated`), and preserved the active file listing on recoverable refresh errors (`preserveOnError`).
- **Legacy Docker 18.09 Container Listing** (`src-tauri/src/remote_ops.rs`): detected Docker engines lacking the `{{.State}}` template field and inferred container state (`running`, `paused`, `restarting`, `exited`, `created`, `removing`, `dead`) from `Status`.
- **Host-Key Dialog Focus & First-Seen Trust UX** (`HostKeyDialog.vue`, `docs/UX_DESIGN.md`): improved dialog focus handling and defaulted the confirmation checkbox to checked for first-seen unknown host keys while keeping changed host keys strictly unchecked and manually confirmed.
- **Reconnect UX for Connected Saved & Temporary Sessions** (`src/stores/sessions.ts`, `tests/quickSessionParity.test.ts`): enabled in-place reconnect on connected saved sessions, clean replacement reconnect on connected temporary sessions, and prevented stale PTY close events from clobbering non-connected session states.

## [0.1.21] - 2026-11-25

### Added

- **Symlink Navigation & Dereferenced Folder Downloads** (`resolve_remote_link_target`, `elevated_resolve_link_target`, `resolve_local_link_target`, `scan_remote_download_tree`, ADR-0034):
  - Double-clicking, pressing `Enter`, or selecting **Open** on symbolic links in the remote (standard SSH or elevated `sudo`) and local panes resolves the canonical target: directories open directly, files switch to their parent directory and select the target item, explicit editor actions open the resolved file, and dangling or inaccessible targets report `errors.symlinkTargetUnavailable`.
  - Folder, direct symlink, and `.tar.gz` archive downloads dereference symbolic links safely with canonical ancestor cycle detection (`BTreeSet<String>`) and skip dangling links or special filesystem entries instead of failing the entire directory download.
- **Sticky Multi-Selection UX Across Remote & Local Panes** (`src/domain/fileSelection.ts`, `sftp.ts`, `localFiles.ts`, `FileBrowserPanel.vue`):
  - Enlarged row checkbox hit targets inside column 1 alongside a header select-all/indeterminate checkbox, pointer drag-sweep across checkboxes, a toolbar **Multi-select** (`多选`) toggle chip, double-click protection while multi-selecting, `Escape` clear selection, and full multi-selection parity for the local file pane (batch move, batch delete, batch duplicate).
- **Current Directory Size Totals & Child Folder Sizes via `du -ah --max-depth=1`** (`calculate_remote_directory_usage`, `elevated_directory_usage`, `session_runtime.rs`, `FileBrowserPanel.vue`, `InspectorPane.vue`):
  - Added bounded, cancellable `du -ah --max-depth=1` directory usage calculation displayed in the remote pane header badge (click to recalculate), footer summary, and directory **Size** column (including partial-readability reporting and cleanup on disconnect/shutdown).
- **Same-Pane Drag-to-Move, Context Copy/Cut/Paste/Duplicate/Move & Automatic Copy Renaming** (`FileContextMenu.vue`, `DirectoryTree.vue`, `FileBrowserPanel.vue`, `crates/filex-core`, `session_runtime.rs`, `src-tauri/src/lib.rs`):
  - Dragging single or multi-selected entries within either pane onto subfolder rows or `DirectoryTree` nodes moves them directly (including elevated `sudo` sessions via `elevated_move_entry`), while guarding against self/descendant drops and preserving cross-pane downloads and clipboard uploads.
  - Added context-menu **Copy**, **Cut**, **Paste** (into clicked folder or current directory), **Duplicate**, **Move to…**, and **Copy to…** actions paired with conflict-free automatic copy renaming (`report.pdf` -> `report (副本).pdf` -> `report (副本 2).pdf`, preserving compound `.tar.gz` extensions without nested copy tags).

### Fixed

- **Remote Directory Size Mismatch** (`session_runtime.rs`): stopped copying SFTP directory inode sizes (e.g. `4.0 KiB`) into `RemoteFileEntry.size`; remote directories now omit raw inode byte sizes (`size: None`) and display real `du -ah --max-depth=1` folder usage while preserving regular-file byte sizes for transfer verification.

## [0.1.20] - 2026-11-24

### Added

- **MCP Terminal Diagnostics Server** (`src-tauri/src/mcp_diagnostics.rs`, `src/api/domain/mcpApi.ts`, ADR-0033): opt-in loopback-only JSON-RPC 2.0 MCP endpoint (`127.0.0.1:<port>/mcp` with Bearer token authentication and `filex --mcp` stdio bridge) exposing read-only terminal sessions, terminal output, host metrics, process/network snapshots, SFTP directory listing/file reads, and strictly allowlisted read-only diagnostic commands (`run_readonly_diagnostic`) to external AI/developer tools, configurable under **Settings → MCP Diagnostics**.
- **Remote File Multi-Selection, Batch Operations & Archive Download** (`src/domain/fileSelection.ts`, `FileBrowserPanel.vue`, `FileContextMenu.vue`, `session_runtime.rs`):
  - Added click, `Ctrl/Cmd+Click`, `Shift+Click`, and `Ctrl/Cmd+A` multi-selection across remote files, supporting multi-file download, batch permissions (`chmod`), and batch delete with target-count confirmation.
  - Added **Compress & Download** (`create_remote_archive`): packages multi-selected remote files/folders on the host into a bounded `.tar.gz` archive (with automatic remote cleanup after transfer) and downloads it locally.
  - Added configurable **Default download directory** (`defaultDownloadDirectory`) and **Auto-open folder after download** (`autoOpenDownloadFolder`, enabled by default, backed by `open_local_directory`), so single, batch, and archive downloads land cleanly in the configured folder and open automatically in the system file manager.
- **Windows-style `F2` Rename** (`useFilePaneKeyboard.ts`, `FileBrowserPanel.vue`): pressing `F2` in either the local or remote file pane triggers rename for the selected entry.
- **Live Transfer Speed Display** (`src/domain/transferSpeed.ts`, `transfers.ts`, `TaskDrawer.vue`, `FileBrowserPanel.vue`): computes and displays real-time upload/download throughput with human-readable units (`B/s`, `KB/s`, `MB/s`, `GB/s`) on active transfer tasks and in the file browser footer.

### Changed

- **Default Upload Conflict Policy** (`safeSettingsRepository.ts`, `useFileUploadQueue.ts`, `SettingsDialog.vue`): file uploads now default to `overwrite` and can be configured in **Settings → Workspace** (`overwrite`, `ask`, `rename`, `skip`).
- **Auto-remove Disconnected Temporary Connections** (`session_runtime.rs`, `sessions.ts`): temporary Quick Connect and external-launch sessions automatically close their tab and clear runtime temporary state upon disconnect or remote closure while keeping duplicated sibling tabs intact until the last tab disconnects.
- **Compact Floating Activity Window** (`TaskDrawer.vue`, `workbench.css`): operation events and transfer tasks no longer auto-open on background actions and now open as a compact bottom-right floating window instead of shifting the main terminal/workbench layout.

### Fixed

- **Terminal Double-Copy** (`TerminalPane.vue`, `terminalInteractions.ts`): eliminated duplicate clipboard writes by handling `Ctrl/Cmd+C` / `Ctrl+Shift+C` through xterm's custom key event handler without triggering a second DOM `keydown` copy pass.
- **Windows Verbatim Path Prefix** (`crates/filex-local-terminal/src/lib.rs`, `src-tauri/src/local_terminal.rs`, `src/domain/directoryNavigation.ts`): normalized Windows `\\?\` and `\\?\UNC\` extended-length path prefixes in local file listings and local terminal working directories so paths render cleanly as standard `C:\...` and `\\server\share\...` paths.

## [0.1.19] - 2026-11-24

### Added

- Full workbench parity for temporary (Quick Connect and external CLI / bastion-launched) SSH sessions (ADR-0019):
  - **Port forwarding & in-memory tunnel rules** (`src-tauri/src/transient_tunnels.rs` `HybridTunnelRuleRepository`): unlocked the top-bar tunnel button, `TunnelDialog`, and `TunnelsPane` for temporary sessions, routing quick-session tunnel rules to a bounded in-memory repository without polluting SQLite while preserving saved-profile persistence.
  - **Duplicate & split terminal sessions** (`SessionRuntime::duplicate_connected_session` / `duplicate_session` command): opens an independent PTY shell channel directly on the verified live SSH transport without re-prompting for credentials (also compatible with single-use local bastion proxies), with reference-counted `Arc<ConnectedSshSession>` transport teardown on disconnect/remote closure.
  - **Remote preview download & remote-to-remote relay**: unlocked file downloads from `RemoteTextPreviewDialog` and enabled temporary sessions as both source and destination endpoints in `FileBrowserPanel` and `TransferDialog` (backed by `HybridTransferRepository`).
  - **Same-tab reconnect**: clears one-time secrets (`quick_secrets`) immediately on consumption, failure, disconnect, or remote closure while retaining non-secret temporary profile metadata until the last tab referencing that profile closes, enabling manual reconnect and multi-tab sharing.

## [0.1.18] - 2026-11-24

### Added

- Configurable file panel dock position (`fileBrowserPosition`: `bottom` / `right`) and independent right-dock width (`fileBrowserWidth`, `260–1200 px`, persisted to SQLite and local settings):
  - Added a one-click dock toggle button in the file browser panel header (accessible across the Files, Commands, and Editor sub-tabs) and a synchronized setting under **Settings → Appearance**.
  - Added vertical/horizontal splitter switching with pointer and keyboard resizing, wrapping right-dock toolbar controls, vertical dual-pane SFTP stacking, and container-query column adaptation so filenames remain readable in narrower right-dock widths.
- Richer safe Markdown rendering across the AI Assistant and release-notes views (`assistantMarkdown.ts`, `MarkdownInline.vue`, `AssistantMarkdown.vue`, `ReadOnlyMarkdown.vue`, `UpdateAvailableDialog.vue`): supports GFM tables (including alignment, pipes in inline code, escaped pipes, and streaming header-only tables), horizontal rules, tilde fences, headings up to level 6, nested lists with ordered start numbers, and nested inline formatting (bold, italic, strikethrough, inline code, and safe `http`/`https` links) without interpreting raw HTML.

### Fixed

- Fixed settings save failures on high-DPI Windows displays (125% / 150% / 175% scaling): rounded fractional `PointerEvent` coordinates during pane/drawer/file-browser resizing, normalized `SafeSettings` before invoking Tauri `save_safe_settings`, added tolerant `deserialize_rounded_u16` deserialization for layout dimensions in `filex-contracts`, and aligned font-family length validation to Unicode character counts.
- Added error-tone styling (`AlertCircle`, destructive accent, `role="alert"`) to `ToastNotice` and surfaced `errors.settingsInvalid` vs. `errors.settingsSaveFailed` distinctly in `SettingsDialog`.

## [0.1.17] - 2026-11-23

### Added

- Tiered AI Diagnose command risk model (`read_only`, `requires_confirmation`, `destructive`, `blocked`) across `assistant_exec.rs`, `assistantApi.ts`, `assistant.ts`, and `AssistantPanel.vue`:
  - Added exact-command session-generation approval memory (`Approve & remember in session`) for `requires_confirmation` commands, bound in transient memory to `(sessionId, generation, host, port)` (capped at 32 commands) and automatically cleared on disconnect, reconnect, target change, conversation switch, or explicit clear, plus a quick clear control when remembered approvals exist.
  - Added `Ctrl+Enter` / `Cmd+Enter` keyboard approval for pending diagnostic command cards when the composer is unfocused or empty, alongside inline target `host:port` badges.
  - Added `destructive` risk classification requiring target-rich confirmation via the shared confirmation dialog naming `host:port` and the exact command before execution (`destructive` commands can never auto-run via session memory).
- Expanded strictly allowlisted read-only diagnostic tools in `assistant_exec.rs`: `podman`, `kubectl` (`get`, `describe`, `top`, `version`, `cluster-info`, `api-resources`, `api-versions`, `explain`, `events`, and non-follow `logs` without credential/secret flags), `nginx` (`-t`/`-T`/`-v`/`-V`), `apachectl`/`apache2ctl`/`httpd` (`-t`/`-S`/`-V`/`-v`/`-M`/`-l`/`configtest`/`status`/`fullstatus`), `ufw` (`status`/`version`), `coredumpctl` (`list`/`info`), `localectl`, `loginctl`, `resolvectl`/`systemd-resolve`, `ethtool` query flags, `fail2ban-client`, `redis-cli` (`ping`/`info`), `pg_isready`, `sestatus`, `getenforce`, `aa-status`/`apparmor_status`, `lslocks`, `lsns`, `lsipc`, `lsmem`, `pidstat` (excluding `-e`), and `numastat`.

### Fixed

- Closed read-only diagnostic classifier bypasses in `src-tauri/src/assistant_exec.rs`: enforced strict script/flag/positional validation for `sed` (address+`p` print scripts only, rejecting `e`/`w`/`r`/`s`/`-f`/`-i`), `awk` (rejecting pipes, redirections, `system`, `getline`, `close`, `fflush`, `nextfile`, `environ`, `procinfo`, `@include`, `@load`, and file/include flags), `systemctl` (first positional subcommand allowlist with mutating-subcommand rejection), `service` (`--status-all` or `<name> status` only), `hostname`, `date`, `dmesg`, `sar`, `sort`, `uniq`, `ulimit`, `ss`, `dig`, `nslookup`, `journalctl`, `find`, `ip`, `sysctl`, `ping`, and `docker`/`podman` follow-flag clusters, plus additional sensitive credential path fragments.

## [0.1.16] - 2026-11-23

### Added

- External CLI and Xshell-compatible SSH/SFTP launch (`crates/filex-core/src/cli_launch.rs`, `src-tauri/src/external_launch.rs`, ADR-0032): supports `-url`, direct `ssh://` / `sftp://` URLs, `-newtab`, `-i`, and `.xsh` session files (UTF-8 / UTF-16 / ANSI) on both cold startup and single-instance reactivation so bastion gateways (such as Venustech TianYue Operations Security Gateway V6.0) configured with `filex-desktop.exe` in the Xshell slot open new session tabs directly in FILEX.
- Transient in-memory file upload and download transfers for quick-connect and external-launch sessions (`src-tauri/src/transient_transfers.rs` `HybridTransferRepository`): enables toolbar upload/download, right-click menu, drag-and-drop, clipboard paste upload, and task-drawer progress on temporary sessions without persisting transient bastion endpoints to SQLite.
- Single-connection host-key probe keepalive (`ProbedSshHandle` in `crates/filex-ssh`) for external launches so one-shot local loopback bastion proxies (`127.0.0.1:<ephemeral_port>`) reuse the verified connection across `HostKeyDialog` into authentication without opening a second TCP connection.
- Enterprise bastion SSH compatibility in `crates/filex-ssh`: keeps modern algorithms preferred while adding compatibility fallbacks for legacy KEX (`ecdh-sha2-nistp256/384/521`, `diffie-hellman-group14-sha1`, `diffie-hellman-group-exchange-sha1`, `diffie-hellman-group1-sha1`), ciphers (`aes128-gcm`, `aes*-cbc`), MACs (`hmac-sha1-etm`, `hmac-sha1`), SSH `none` auth for empty-password loopback SSO proxies, and bounded `keyboard-interactive` password fallback.

### Fixed

- Ignored dummy `UserKey` aliases (e.g. `fake_rsa`) under password mode (`Method=0`) and boilerplate `Description=Xshell session file` strings in `.xsh` session files so FILEX uses the real asset filename as the session tab title.
- Resolved quick-profile display names in `TransferDialog`, `TaskDrawer`, and `PrivateKeyPassphraseDialog`, and prefilled `QuickConnectDialog` when a CLI launch omits the username.

## [0.1.15] - 2026-11-22

### Fixed

- Rewrote the POSIX process monitoring probe (`PROCESS_LIST_PROBE_BY_CPU` / `PROCESS_LIST_PROBE_BY_MEMORY`) and Linux `ss` / `ip route` probes in `session_runtime.rs` to use batched `ps -p` + single `ls -ld` + `awk` pipelines instead of per-process shell loops and per-field `od` forks (~12 total commands vs. ~3,500 forks), eliminating process-list SSH timeouts on cloud hosts while retaining executable path, working directory, VSZ, thread count, and Rust-redacted command lines.
- Fixed terminal bottom-line clipping caused by `@xterm/addon-fit` measuring `padding: 8px 10px` on the `terminalHost` parent container instead of `.xterm`; moved inner padding onto `.terminal-surface-shell` (`padding: 8px 10px 10px`) with `padding: 0` on `.terminal-pane-surface` and `padding-bottom: 2px` on `.xterm`.

### Changed

- Refined the terminal footer status bar (`TerminalQuickOpsBar`) with fully localized session states (`已连接` / `连接中` / `已断开` / etc.) and environment badges (`开发` / `预发布` / `生产` / `本机`) with proper icon spacing, semantic colors, and clean dot-separated tabular metadata (`UTF-8 · cols × rows · 行/列`).

## [0.1.14] - 2026-11-21

### Added

- Enriched Host Monitoring Details (`MonitorDetailsDialog`) **Processes** view with executable path (`位置`), working directory (`工作目录`), Rust-redacted command line (`命令行`), virtual memory (`VSZ`), thread count, inline memory/CPU usage bars, instant search filtering, and one-click copy actions in both the detail pane and vertical context menu (environment variables remain uncollected).
- Enriched **Network** view with three sub-views: **Listening Services** (aggregated per-listener `PID`, process, protocol, listen address, port, unique remote IP count, and active connection count with click-to-inspect peer connections), **All Connections** (with `Recv-Q`, `Send-Q`, state filter pills, and search), and **Interfaces** (full table with MAC address, link speed, MTU, RX/TX bytes, packets, and errors).
- Enriched **Routes** view with **OS Route Table** extended columns (`table`, `routeType`, `sourceAddress`, `scope`) plus route-table/search filtering, and an on-demand **Route Trace** sub-view (`run_route_trace`) showing hop-by-hop IP, latency, and packet loss alongside optional user-triggered Whois ownership lookup.

## [0.1.13] - 2026-11-21

### Added

- GitHub and CNB repository & release links inside Settings → Updates & Diagnostics (`open_project_url` strict HTTPS allowlist + one-click copy).
- Docker Logs tail presets (`Tail 50`, `Tail 100`, `Tail 200`, `Tail 500`), bounded in-dialog Live Follow with smart auto-scroll and Jump-to-Bottom, plus a one-click `Terminal tail -f` shortcut (`docker logs -f --tail <N>`) and a visible 256 KiB / 500-line safety bound indicator.
- Terminal right-click menu action to attach the selected terminal output (or recent visible buffer output when unselected) directly to the AI Assistant, displaying an inline terminal context chip and focusing the composer.
- AI Assistant `Diagnose` mode (`filex-exec-v1`) enabling multi-step server troubleshooting with a strict Rust command safety classifier (`assistant_exec.rs`): strictly allowlisted read-only diagnostic commands can auto-run (opt-in toggle, bounded to 32 KiB / 15s and redacted before leaving the host), while all other commands require explicit user confirmation on an inline approval card.

### Fixed

- Fixed truncated container images, status text, port mappings, and CPU/memory resource columns in `DockerDialog` by widening the modal, wrapping cells cleanly, stacking multi-port mappings as individual lines, and displaying CPU / memory / PIDs in structured multi-line cells.

## [0.1.12] - 2026-11-21

### Fixed

- Fixed the POSIX process monitoring probe (`ps -e -o pid= -o ppid= -o user= -o pcpu= -o time= -o rss= -o stat=`) where comma-separated `pid=,ppid=...` caused `procps` to treat the remaining columns as a custom header for `pid`, leaving `PPID`, user, CPU, memory, and state blank and preventing server-side CPU/memory sorting from taking effect.
- Preserved kernel thread process names containing `/` (such as `kworker/0:0H` and `ksoftirqd/0`) while still stripping leading filesystem paths on platforms that return full executable paths.
- Switched the process right-click menu in `MonitorDetailsDialog` to the shared vertical `.file-context-menu` surface with proper `z-index` layering, visual action separator, and Up/Down/Home/End keyboard navigation (replacing the unapplied component-scoped `.terminal-context-menu` class that caused items to render horizontally).

## [0.1.11] - 2026-11-21

### Added

- Descending CPU and Memory process sorting inside Host Monitoring Details (`MonitorDetailsDialog`), with a synchronized toolbar mode switch and clickable sortable `CPU` and `Memory` table headers (`aria-sort`, keyboard focusable, and localized in `zh-CN` and `en-US`).
- Deterministic client-side process sorting (`sortProcesses` in `src/domain/monitorDetails.ts`) with Windows `cpuTimeSeconds` fallback when `cpuPercent` is unavailable, missing-value placement, and secondary metric/PID tie-breakers.
- Backend `ProcessSortBy` (`cpu` / `memory`) support for POSIX and Windows process probes (`collect_process_snapshot`) so truncated host process lists (>100 processes) fetch the true top-100 processes for the active sort dimension while keeping snapshot refresh and process termination aligned.

## [0.1.10] - 2026-11-17

### Added

- Connection sidebar context menu (`ConnectionContextMenu`) for profiles (open, edit, duplicate, favorite, move to group, delete with confirmation), group headers (new connection in group, create/rename/delete group, collapse), and empty space (new connection, new group, expand/collapse all).
- Connection group management (`createGroup`, `renameGroup`, `deleteGroup`, `moveToGroup`) with persisted empty groups, persisted collapse state, the reserved `未分组` default group, and a validated `GroupNameDialog`. Deleting a group moves its connections to `未分组` instead of deleting them.
- Group suggestions in the connection profile dialog and pre-filled group when creating a connection from a group context menu.

### Changed

- The terminal tab bar `+` button now always opens Quick Connect, so it no longer duplicates the "Duplicate session" action.

### Fixed

- Added the missing dialog body padding and wider layout for `LocalTerminalDialog`.

## [0.1.9] - 2026-11-17

### Changed

- Aligned the application, desktop bundle, and taskbar icons (`public/filex-mark.svg` and `src-tauri/icons/`) with the FILEX brand mark.

### Fixed

- Fixed vertical body collapse inside `KeyAndProxyLibraryDialog` (`grid-template-rows: 46px auto minmax(0, 1fr) 52px`) caused by the dialog's four-row layout with `.key-proxy-tabs`, aligned inner padding (`16px 20px`), and refined spacing across tab strips, path actions, card actions, form inputs, and dialog footer buttons.

## [0.1.8] - 2026-11-16

### Added

- Local PTY terminal sessions (`filex-local-terminal` / `LocalTerminalDialog`) with allowlisted shell selection, resize/shutdown lifecycle handling, local working-directory follow, and isolation from SSH credentials and remote telemetry.
- Explicit opt-in elevated file access leases (`elevated_access` / `ElevatedAccessDialog`) with zeroized in-memory secret handling, per-operation session-identity verification, amber TTL indicator badges, and manual or disconnect revocation.
- Central SSH key metadata/fingerprint library and validated SOCKS5 / HTTP CONNECT outbound proxy library (`key_proxy_library` / `KeyAndProxyLibraryDialog`) backed by OS credential references.
- Bounded per-profile SQLite command history (200 entries with secret-exclusion filtering) and an optional compact `CommandInputBar` composer.
- `encoding_rs`-backed remote text encoding support (UTF-8, UTF-16LE/BE, GBK/GB18030, Big5, Shift-JIS, EUC-JP, EUC-KR, Windows-1252) with strict unmappable character rejection, confirmed two-endpoint `remote_to_remote` SFTP relay streaming, restart-safe transfer resume checkpoints, and per-profile path bookmarks with active-vs-history transfer filtering.
- Workbench overview modal (`OverviewDialog`), unified activity center (`TaskDrawer` across `all`, `transfers`, `jobs`, `tunnels`, and `events` with inline details), and bounded SSH diagnostic preset remote jobs (`remote_jobs`).
- Native clipboard file copy/paste upload (`Ctrl+C` / `Ctrl+V` via `clipboard_files` / `useFileUploadQueue`) and keyboard folder letter/prefix typeahead navigation (`fileTypeahead` / `useFilePaneKeyboard` with `.file-typeahead-pill` and virtualized scroll-into-view).

### Fixed

- Preserved active `XTerm` terminal instances, search state, composer drafts, SFTP directory paths/selection/expanded tree state, active inspector views, and host monitoring snapshots across duplicated sessions and all tab switches without triggering redundant directory reloads, buffer resets, or spurious PTY resizes, while preserving strict per-session isolation and releasing closed-session caches.

## [0.1.7] - 2026-11-14

### Added

- Normal-buffer semantic log colorization (`TerminalLogColorizer` / `getTerminalLogColorPalette`) in [src/domain/terminalLogColorizer.ts](src/domain/terminalLogColorizer.ts), highlighting timestamps, IP addresses, services, CLI flags, permissions, numbers, and status keywords while skipping alternate-screen TUI buffers and preserving explicit remote ANSI colors.
- Terminal compatibility & rendering adapters (`getTerminalCompatibilityOptions`, `registerTerminalSelectionRenderer`, `registerTerminalForegroundAdapter`, `registerTerminalBufferRenderRecovery`, `pulseTerminalFontMetrics`) in [src/domain/terminalAdapters.ts](src/domain/terminalAdapters.ts), plus localized `连接主机...` / `连接主机成功` connection banner lifecycle messages.

### Fixed

- Cleared opaque inline background colors injected by `@xterm/xterm` DOM row decoration spans (`.xterm-decoration-top`) inside selected cells so `.xterm-selection div` owns selection highlights without hiding adjacent glyphs (such as `:v4` next to selected `.1.0`).
- Removed conflicting `!important` overrides on `.xterm-rows`, added CJK spacing normalization (`text-spacing-trim: space-all; text-autospace: no-autospace;`), triggered font metrics refresh on `document.fonts` `loadingdone`, and migrated the legacy `"JetBrains Mono, Consolas, monospace"` default to `"'JetBrains Mono', 'Cascadia Mono', Consolas, 'Courier New', monospace"` across TypeScript and Rust settings to keep columnar command output (`docker ps`, `top`) strictly aligned.

## [0.1.6] - 2026-11-14

### Fixed

- Removed auto-opening the terminal selection context menu on left mouse button release (`pointerup`) and suppressed `.terminal-click-reticle` when dragging a text selection, keeping right-click as the explicit context menu trigger and adding `Ctrl+Shift+C` / `Ctrl+Shift+V` / selection-aware `Ctrl+C` shortcuts alongside uniform `.xterm` font-kerning and ligature suppression.
- Removed a stale `height: 20px` scoped CSS rule on `.terminal-pane-status` in `TerminalPane.vue` and marked the footer `flex: 0 0 auto;` in `workbench.css` so the quick-operations toolbar rows render completely without vertical clipping.
- Populated and expanded missing ancestor directories in `DirectoryTree` automatically via `missingAncestorDirectories` and `syncTreePath` when a session first connects (e.g., canonicalizing `.` to `/root` now loads `/` children underneath `/`) or opens the file panel after connecting, and reset stale remote tree expansion on session change or disconnect.

## [0.1.5] - 2026-11-14

### Added

- Interactive Docker management modal (`DockerDialog`) accessible from the terminal footer quick-ops strip, showing Docker Engine availability, running/exited containers with resource badges, local images, container log tailing, search filtering, and confirmed container lifecycle actions (`start`, `stop`, `restart`, `pause`, `unpause`, `remove`).
- Curated DevOps diagnostics modal (`OpsDetailsDialog`) with bounded read-only views for Host Overview, Listening Ports, Systemd Services, Disk & Inode Usage, and System/Kernel Logs, plus keyword filtering and one-click output copying.
- Right-click context menu on rows in the Process monitor modal (`MonitorDetailsDialog`) for sending confirmed POSIX signals (`SIGTERM`, `SIGKILL`, `SIGHUP`, `SIGSTOP`, `SIGCONT`), Windows `Stop-Process`, and copying PID or process name, alongside a new Overview & Disk Mounts tab inside `MonitorDetailsDialog`.
- Unselected right-click Paste (`clipboard.readText()` with multiline paste guard) and Select All actions in the terminal context menu, plus live cursor row/column coordinates, clicked-cell visual feedback reticle, and active selection character counter in the footer.

### Changed

- Removed the bottom `CommandInputBar` composer and collapsed the default right-hand host monitoring sidebar (`hostPanelOpen: false`), replacing both with an enlarged (`>= 38 px`) Arco Design footer strip hosting session metadata and one-click monitoring, Docker, and DevOps popup triggers.
- Quoted multi-word default monospace font stacks and raised xterm contrast ratios and cursor/selection palette contrast across dark and light terminal themes.

### Fixed

- Preserved Tauri v2 asset CSP `style-src` compatibility (`dangerousDisableAssetCspModification: ["style-src"]`), added static `.xterm-rows` formatting fallback (`white-space: pre` + monospace metrics), and set `COLORTERM=truecolor` / `LANG=C.UTF-8` (best-effort) on SSH PTY sessions so interactive tools such as `top` render with aligned columns, colors, cursor, and visible selection highlights.
- Prevented `useMonitorPolling` from clearing pre-collected or sibling-tab process snapshots when switching views or mounting `MonitorDetailsDialog` on non-overview tabs.

## [0.1.4] - 2026-11-14

### Added

- Shared theme-aware file-entry iconography across the bottom file browser, directory tree and legacy inspector, distinguishing folders, symlinks, code, structured data, configuration, archives, media, documents, spreadsheets, databases, keys and executables while keeping color secondary to icon shape and labels.

### Changed

- Unified the workbench UI around the Arco Design dark and light visual system, refreshing buttons, icons, tabs, tables, forms, popovers, context menus, toasts and modal dialogs while retaining compact terminal-workbench proportions and `HarmonyOS Sans SC` typography priority.
- Standardized dialog header icons, window/tab close buttons, light-theme hover fills and monitor tab resets, and removed entry `opacity: 0` fade bleed-through on menus/toasts and `transform` drift on modal open animations.
- Follow-terminal directory tracking (`followTerminalCwd`) now defaults to enabled for new installations and legacy settings that never recorded a preference, while keeping explicit opt-outs unchanged.

## [0.1.3] - 2026-11-13

### Added

- Directory-only lazy navigation trees for local and remote file panes, with single-click folder navigation and editable Enter/Escape path fields.
- Explicit active-terminal input status with persistent block/outline cursor states and stronger split-pane focus indication.
- Bounded fallback tracking for simple POSIX `cd` commands when a remote shell does not emit OSC 7 working-directory reports.

### Changed

- Every automatically discovered, unsuppressed update now opens above all other FILEX layers and best-effort restores and focuses the desktop window.
- Closing, cancelling or skipping an update suppresses only that version; a later version automatically clears the old suppression and prompts again.

### Fixed

- Remote file navigation now uses the canonical directory path returned by SFTP instead of retaining aliases such as `.`.

## [0.1.2] - 2026-11-11

### Added

- GITBX-style signed update discovery with a delayed startup check, 30-minute background checks and foreground-return throttling.
- A dismissible update dialog with version context, bounded release notes, download progress, Later, Skip this version and explicit Download and install actions.
- A persistent contextual update button for versions discovered after the startup check, plus non-secret persistence for the last successful check and skipped version.
- A keyboard-accessible file context menu with native file/folder upload, new file/folder, copy path, recursive permissions, quick recursive delete, and internal/system/configured external editing.
- Managed external-editor sessions that upload stable local saves back to the original remote file atomically and stop on remote revision conflicts.

### Fixed

- Successful quick connections now appear as in-memory temporary connections and in Recent while their session exists, instead of leaving the navigation pane empty.
- The bottom file browser can grow beyond its former fixed 480 px height up to the available workspace height.
- Terminal tabs and pane chrome are denser and use fewer nested borders, while native WebView context menus are suppressed so FILEX-owned menus behave consistently.

## [0.1.1] - 2026-11-10

### Added

- Session-scoped Process, Network, and Routes workspaces with dense bounded tables, keyboard row selection, contextual record details, All interfaces plus per-interface switching, and explicit unsupported/error states.
- Read-only Linux and Windows network inspection for interfaces, sockets, byte counters, and operating-system routing tables through typed, bounded SSH collectors.
- Safe process details including owner, parent PID, and start time when available, while continuing to exclude command arguments, environments, and working directories.
- Terminal-local selection and context actions for copy, copy-and-input, search, display clearing, and bounded command-history insert, execute, copy, and delete workflows.

### Fixed

- Full-screen terminal programs now re-fit and synchronize PTY geometry after pane, session, and font changes.
- Proportional or unavailable terminal fonts fall back to a verified monospace stack to preserve column alignment.
- Monitoring detail dialogs retain keyboard focus, close with Escape, restore focus to their opener, and remain contained at the 960 × 640 minimum window size.
- Monitoring data is cleared and discarded across active-session changes, and the details dialog closes instead of retaining one host's records under another host's context.
- POSIX process details now include the process start time when the remote `ps` implementation exposes elapsed time.

## [0.1.0] - 2026-11-08

### First desktop release

- Local-first SSH, PTY, SFTP, monitoring, tunnel, backup, diagnostics and assistant workflows.
- Strict host identity verification, OS credential storage and explicit risk confirmations.
- Dense cross-platform workbench shell with light/dark themes, Simplified Chinese and English UI.
- Signed Tauri updater integration with strict version and HTTPS feed validation.
- Automated quality, browser E2E, cross-platform installer, updater verification and GitHub/CNB delivery workflows.

