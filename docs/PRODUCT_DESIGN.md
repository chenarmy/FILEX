# FILEX product design

Status: design baseline v0.2  
Product type: local-first cross-platform desktop application  
Target platforms: Windows, macOS, Linux

## 1. Product definition

FILEX is a secure remote operations workbench for developers, individual operators, and small infrastructure teams. It combines terminal sessions, remote files, lightweight server visibility, and SSH tunnels without requiring an always-online account or a permanently installed server agent.

FILEX should feel like a calm desktop IDE for remote systems rather than a collection of disconnected utilities. The product is inspired by the integrated workflow of tools such as FinalShell, but uses its own product identity, architecture, interaction model, and security defaults.

### Product promise

> Connect, inspect, transfer, and troubleshoot from one local workspace without surrendering credential control.

### Primary outcomes

- Reach a known server safely and quickly.
- Keep terminal, remote files, and server context synchronized without losing place.
- See enough resource health to understand whether a problem is local, network, or remote.
- Run and observe transfers or tunnels without blocking terminal work.
- Recover cleanly from disconnects, suspended laptops, changed networks, and interrupted tasks.

## 2. Research basis

The official FinalShell product page describes a cross-platform server-management tool with multi-tab SSH/RDP, terminal and SFTP side by side, resource and network monitoring, process management, command assistance, proxy support, and transfer optimizations. Its FAQ also exposes real failure modes: unsupported remote commands, unavailable SFTP, repeated authentication caused by separate channels, encoding mismatches, missing monitoring tools, and platform differences.

FILEX uses those public market signals to identify user needs. It does not copy FinalShell assets, text, protocols beyond open standards, acceleration service, cloud implementation, or edition model.

References:

- https://www.hostbuf.com/t/988.html
- https://www.hostbuf.com/t/1088.html
- https://www.hostbuf.com/t/1081.html

## 3. Inherit, adapt, replace

| Area | Decision |
| --- | --- |
| Dense workbench, continuous panes, semantic tokens, adjustable layout | Inherit from the GITBX non-functional baseline |
| Dark-first visual posture, light theme, typography controls, keyboard and RTL readiness | Inherit |
| Navigation + session tabs + contextual inspector + task drawer + status bar | Adapt to remote operations |
| Native versus custom window chrome | Use app-owned borderless chrome on Windows with explicit drag, minimize, maximize/restore and close controls; other platforms require their own acceptance |
| Typed contracts, portable core, thin adapters, structured errors | Inherit |
| GITBX brand and Git features | Replace completely |
| FinalShell name, copy, artwork, cloud sync, acceleration and paid tiers | Replace completely |
| FILEX domain, workflows, security policy and release model | Define independently |

## 4. Target users

### Independent developer

Maintains a few VPS or cloud instances, frequently switches between terminal and file upload, and wants fast local profiles without an account.

### Operations engineer

Manages dozens or hundreds of hosts organized by project and environment. Needs quick search, trustworthy host identity, jump hosts, tunnels, transfer visibility, and diagnostic context.

### Support or delivery engineer

Needs controlled remote access, reproducible command snippets, safe file exchange, readable logs, and clear evidence of which host and environment is active.

### Explicit non-target for the first release

Large enterprises requiring multi-user RBAC, approval workflows, session recording governance, centralized secrets, or bastion audit compliance. FILEX may integrate with such systems later, but will not pretend to be a PAM platform in v1.

## 5. Product principles

1. **Local first:** core use does not require a FILEX account or cloud service.
2. **Identity before convenience:** host-key trust is explicit; changed keys stop connection until resolved.
3. **Context is always visible:** host, user, environment, trust state, and connection state remain legible around the terminal.
4. **One session, multiple capabilities:** terminal, SFTP, monitoring, and tunnels share a logical session coordinator while retaining separate channels and failure states.
5. **Failure is a state, not a popup:** disconnect, auth challenge, missing SFTP, permission denial, stale metrics, and interrupted transfers have durable recovery paths.
6. **No hidden remote mutation:** monitoring defaults to read-only commands; destructive file/process actions are explicit.
7. **Power without noise:** dense information, compact controls, minimal decoration, and progressive disclosure.

## 6. Core domain objects

### Workspace

A local organization boundary containing connection groups, visual layout, snippets, and non-secret preferences. A user can have multiple workspaces without separate accounts.

### Connection profile

Contains display name, host, port, username, protocol options, group, tags, proxy/jump chain, credential reference, environment classification, startup behavior, and optional monitoring policy. It never embeds plaintext secrets.

### Credential reference

Points to an OS-keyring secret, SSH Agent identity, or private-key path plus a separately stored passphrase reference. The profile remains usable for export only after secret fields are stripped.

### Host trust record

Stores host, port, key algorithm, public fingerprint, first-seen time, last-seen time, source, and explicit user decision. Changed fingerprints never overwrite the trusted record silently.

### Session

The logical lifetime of a connection profile. It coordinates terminal, SFTP, monitoring, and tunnels, but each channel reports its own state and can fail independently.

### Terminal pane

A presentation instance attached to a session and pseudo-terminal channel. Tabs and splits may reference the same profile but do not implicitly share shell state.

### Remote file entry

A path-scoped view model with type, ownership, permission, size, modification time, symlink target, and capability flags. Remote paths use POSIX semantics unless the negotiated server says otherwise.

### Transfer task

A durable upload/download operation with source, destination, overwrite policy, total progress, item results, retry metadata, and cleanup state.

### Tunnel rule and tunnel instance

A saved definition for local, remote, or dynamic forwarding and a runtime instance with listening address, target, connection dependency, status, and diagnostics.

### Monitor sample

A timestamped, capability-tagged sample for load, CPU, memory, swap, disks, and network. Unsupported metrics stay absent rather than becoming zero.

### Command snippet

A user-authored template with name, optional folder, body, optional parameters, tags, shell hints, and risk classification. It is inserted or previewed by default; automatic execution is an explicit choice.

### AI assistant session

A local conversation record containing provider/model references, explicitly attached FILEX context, redacted messages, proposed actions and user decisions. It never contains recovered credentials, private-key content, hidden terminal input or unrestricted terminal scrollback. Assistant sessions are local by default and are deleted or exported independently from connection profiles.

### Assistant action proposal

A typed, inspectable proposal produced by the assistant. It contains the target workspace/session, capability, parameters, risk classification, required confirmation and expected remote-state impact. A proposal is not executable authority: FILEX revalidates policy and target state when the user chooses to run it.

## 7. Functional scope

### P0 — trusted connection and terminal

- Create, edit, duplicate, group, tag, favorite, search, import, and export non-secret connection profiles.
- Import selected entries from `~/.ssh/config` while preserving unsupported directives as warnings.
- SSH password, private-key, and SSH Agent authentication.
- Explicit unknown-host confirmation and changed-key blocking flow.
- Proxy and jump-host chain with per-hop diagnostics.
- Multiple session tabs, reconnect, duplicate session, terminal search, copy/paste, encoding, theme, font, scrollback, and optional split panes.
- Connection event timeline with sanitized diagnostics.

### P0 — SFTP and transfer queue

- Remote file browser bound to the active session, including on-demand symlink target resolution on open/double-click, cycle-safe symlink dereferencing for downloads, bounded `du -ah --max-depth=1` directory size totals and folder sizes, and sticky checkbox/toolbar multi-selection across local and remote panes.
- Optional local file pane for deliberate drag/drop, same-pane drag-to-move into subfolders or the directory tree, context-menu copy/cut/paste/duplicate/move with conflict-free automatic copy renaming, and path selection.
- A keyboard-accessible right-click menu for selection, opening, copy path, upload/download, create file or folder, rename, delete, quick recursive delete, refresh, and permission editing.
- Native multi-file and folder upload selection, drag-and-drop, and clipboard copy/paste (`Ctrl+C`/`Ctrl+V` or `Cmd+C`/`Cmd+V` from the OS file manager or local browser pane into the remote pane). Opening a remote file can use the built-in editor, the OS association, or a user-selected external editor executable.
- Keyboard letter/prefix typeahead navigation in both local and remote folder panes to locate and focus matching folders or files across standard and virtualized directory listings.
- Managed external editing copies one remote file into an app-owned cache and watches local saves. A stable local save is atomically uploaded over the original remote path only when the remote revision still matches the version FILEX opened; conflicts stop automatic upload.
- Remote permission editing with owner/group/other read-write-execute controls, optional bounded recursion, and explicit all/files/directories scope.
- Transfer queue with pause when technically supported, cancel, retry, conflict policy, partial failure, and restart recovery.
- Inline text preview/editor only for bounded text files; binary and oversized files open through an explicit external action.
- Remote deletion uses clear target context and distinguishes files, directories, and symlinks.

### P0 — basic server visibility

- System identity, uptime, load, CPU, memory, swap, disk usage, and network throughput when supported.
- Capability probe before polling; unsupported commands or insufficient permissions degrade individual metrics.
- Adjustable polling interval with automatic suspension when the application is backgrounded or the session is unstable.
- No server-side agent requirement in v1.

### P0 — tunnels

- Local, remote, and dynamic SOCKS forwarding.
- Saved tunnel rules, ad-hoc instances, auto-start option, port conflict diagnostics, and lifecycle controls.
- Clear linkage to the owning SSH session and stop behavior on disconnect.

### P1 — productivity

- Parameterized command snippets with preview and safe history.
- Quick connect that does not persist credentials unless explicitly saved. Successful quick sessions remain visible as in-memory “Quick connections” and in Recent until that session ends, so connected hosts never disappear from navigation merely because they are not durable profiles.
- Session templates and profile duplication.
- Host-level notes and tags.
- File checksum comparison and safe directory synchronization preview.
- Process list with read-only default and explicit signal actions.
- Config backup/export with secrets excluded by default.

### P1 — workspace experience alignment (added 2026-11-05)

Aligned with the public feature set of open SSH workbenches (FileTerm as reference, implementation our own):

- Floating command input bar bound to the active terminal session: Enter sends, Shift+Enter inserts a newline, with a bounded in-memory history that is never persisted, exported, or logged.
- Terminal-local interaction affordances: a double-tap of Alt opens the bounded command history; each history row can insert, execute, copy or delete that entry. Selecting terminal text opens a compact copy/copy-and-input/search menu, while the terminal context menu adds a local clear action. Clipboard failures are reported and no selection or history item is persisted.
- Terminal rendering requires an effective monospace font. Unavailable or proportional font choices fall back locally to the safe terminal stack, and every stable pane/font/layout change re-fits xterm before synchronizing the remote PTY size so full-screen TTY programs retain column alignment.
- Terminal working-directory tracking through OSC 7 shell integration, with bounded inference for simple interactive `cd` commands when OSC 7 is unavailable. New installations follow the active terminal by default; the user can pause following and paths remain independently navigable.
- The local and remote file panes expose a compact, lazily loaded directory tree that contains directories only. A single click navigates the associated file listing; symbolic links are not expanded. The current path remains a directly editable field with Enter-to-navigate and Escape-to-cancel behavior.
- Every terminal pane keeps an explicit visible cursor. The active input pane is identified by a focus ring and text status, and clicking its surface moves keyboard input there without changing host/session authority implicitly.
- Remote permission mode editing (chmod) with an explicit octal review before mutation; file rows display numeric uid/gid ownership when the server provides it.
- File-browser right-click menus expose the same actions as the toolbar and keyboard paths, including native file/folder upload, new file/folder, recursive permission editing, bounded quick delete, internal/system/external editing, and external-editor configuration.
- Monitor samples extend to load averages 1/5/15 and a bounded multi-mount disk list; the host panel renders a bounded network rate history chart.
- Virtualized scrolling for large directory listings so bounded listings stay interactive.
- Monaco-based editor panel for bounded remote and local text files with syntax highlighting, find/replace and multiple open tabs; the lightweight preview dialog remains available.
- Command snippet folders for grouping.
- Focus mode that collapses all auxiliary panes for terminal-only work.
- The primary shell layout becomes: top session tab bar, left host panel (connection info and monitoring), terminal, command input bar, and a bottom local/remote dual-pane file browser with a transfer footer. The legacy right inspector remains available for session details.

FTP/FTPS support stays deferred pending its own design approval; see "Later".

### Planned — AI assistant

- Explain sanitized connection, authentication, transfer, monitoring and tunnel errors.
- Summarize selected event ranges, bounded terminal output, monitor samples and transfer failures.
- Draft commands, snippets and remediation plans with the exact target host and environment shown.
- Compare explicitly selected configuration or text files and propose changes without writing them automatically.
- Support OpenAI-compatible and optional local-model providers through a provider-neutral API.
- Keep chat/session history local by default; external-provider requests show which context categories will leave the device.
- Expose typed FILEX tools progressively: observe first, then draft, and only later confirmed actions after the underlying capability has passed its own security acceptance.
- Never enable unattended autonomous operation, multi-host command broadcast or destructive execution as an incidental assistant feature.

### P1 — Networking, remote desktop, and protocol expansion (approved 2026-12-06)

- **Port forwarding completion (Phase 7A)**:
  - Local HTTP CONNECT proxy forwarding rules alongside Local, Remote, and Dynamic SOCKS5 rules, reusing the bounded listener model, non-loopback confirmation, and deterministic cleanup.
  - Opt-in SSH X11 forwarding with per-session random spoofed `MIT-MAGIC-COOKIE-1` isolation so the remote host never receives the local workstation's real `~/.Xauthority` secret.
- **Unified multi-protocol host trust ledger (Phase 7B)**:
  - Extend the append-only host trust ledger across `ssh`, `vnc_tls`, `rdp_tls`, and `ftps_tls` endpoints so unknown certificates/keys prompt for explicit SHA-256 verification and changed identities hard-block before authentication credentials are sent.
- **VNC remote desktop tabs (Phase 7C)**:
  - Tabbed VNC viewer inside the workbench shell with VeNCrypt TLS X.509 certificate pinning and zero-local-port SSH `direct-tcpip` relay for loopback-only servers (`127.0.0.1`). Plain unencrypted direct VNC requires explicit risk confirmation.
- **RDP remote desktop tabs (Phase 7D)**:
  - Tabbed RDP viewer inside the workbench shell with TLS/NLA certificate verification consistent with SSH host-key verification, dynamic viewport resizing, opt-in text clipboard sync, and optional SSH relay.
- **Unified connection authoring & navigation (updated 2026-12-06)**:
  - All connection protocols (`SSH`, `VNC`, `RDP`, `FTPS / FTP`, `Telnet`, `Serial`, and saved `Local Terminal` presets) are authored and edited through the single unified **Add / Edit Connection Profile** dialog (`AddProfileDialog.vue`) with a top-level protocol selector, and displayed together by group in the unified left connection tree (`ConnectionsPane.vue`) with color-coded protocol icons, protocol-type filter chips, search, favorites, context actions, and protocol-specific verification prompts on connect (`HostKeyDialog` / `PasswordDialog` for SSH, `ProtocolConnectDialog` for VNC/RDP/FTPS TLS pinning & password, explicit plaintext confirmation for Telnet/plain FTP), while preserving separate typed backend tables, DTOs, and capability/security boundaries.
- **Non-SSH protocol tracks (Phase 8)**:
  - **FTPS / FTP**: separate connection/session model and file-only workspace mode; Explicit FTPS by default with unified TLS pinning, Implicit FTPS support, and explicit unencrypted warnings for plain FTP.
  - **Telnet**: separate RFC 854 terminal transport with NAWS resize, outbound proxy support, explicit plaintext warnings, and secret-safe command history exclusion.
  - **Serial**: separate serial port terminal transport with baud/data/stop/parity/flow-control settings, deterministic device release on disconnect/exit, and xterm.js rendering.

### Later, after separate design approval

- Kubernetes, container, or database-specific consoles.
- Multi-host command broadcasting and orchestration.
- End-to-end encrypted cross-device sync.
- Team workspaces, enterprise policies, audit export, or shared secrets.
- Plugin marketplace or autonomous operations.
- Commercial network acceleration services.

## 8. Primary workflows

### 8.1 First connection

1. User chooses Quick Connect, Add Connection, or Import SSH Config.
2. FILEX validates host/port/profile fields locally.
3. Session enters resolving and connecting states with step-specific diagnostics.
4. Unknown host key opens a fingerprint decision dialog with algorithm, SHA-256 fingerprint, endpoint and source context.
5. Authentication proceeds through the selected method; challenges remain scoped to the intended host/hop.
6. Terminal becomes usable before optional SFTP and monitoring finish probing.
7. Unsupported optional channels appear degraded without closing the terminal.

### 8.2 Changed host key

1. Connection stops before credential submission.
2. FILEX shows old and presented fingerprints, first/last seen times, endpoint and jump path.
3. User may cancel, inspect known-host sources, or explicitly replace trust after an out-of-band check.
4. Replacement is recorded as a security event; it is never a one-click generic warning.

### 8.3 Terminal and remote files

1. User opens the Files inspector for the active session.
2. Remote directory changes may follow the shell only when reliable path tracking is enabled; otherwise terminal and file paths remain independent and visibly labelled.
3. Dragging to a remote directory creates transfer tasks and never blocks terminal input.
4. Conflicts open a reusable policy dialog: ask, overwrite, skip, rename, or apply to remaining items.
5. Disconnect pauses or interrupts work with resumability determined per task.

### 8.4 Monitoring

1. Session performs a read-only capability probe.
2. Supported collectors begin bounded polling.
3. Each metric indicates live, stale, unsupported, or permission denied.
4. Repeated collector failure backs off and does not flood terminal history or remote load.
5. The compact host panel exposes three keyboard-accessible entry points: Processes, Network, and Routes. Each opens a session-scoped monitoring workspace without replacing the active terminal or file context.
6. Processes shows the complete bounded snapshot rather than only the compact top list. Selecting a row exposes safe process metadata (PID, parent PID, owner when available, state, CPU, resident memory, and start time); command arguments, environment variables, and working directories remain excluded because they can contain credentials.
7. Network opens in an All interfaces mode so the complete bounded socket set remains visible. The user may switch to one interface to inspect its state, addresses, MTU and byte counters; endpoint rows then narrow to wildcard listeners and endpoints assigned to that interface. Switching interfaces is local presentation state and never retargets or restarts the SSH session.
8. Routes shows the bounded operating-system routing table for the active host, including destination, gateway, interface, metric, and protocol when the platform exposes them. It does not perform traceroute or contact a geolocation service implicitly.

Monitoring-detail inheritance ledger:

| Area | Inherit | Adapt | Replace |
| --- | --- | --- | --- |
| Dense workbench tables, selection, focus and contextual detail | GITBX-derived interaction grammar | Session-scoped modal workspace sized for FILEX | Any Git-domain entities or actions |
| Compact host-panel summaries | Existing FILEX shell | Headings become explicit open actions | FinalShell tabs, artwork, labels and layout |
| Typed facade, structured errors, bounded work | FILEX architecture and security baseline | Add a read-only network-inspection capability | Direct UI-to-SSH commands |
| Process and network data | Existing FILEX snapshots | Add safe metadata, interfaces, endpoints and routes | Environment/argument disclosure, silent privilege escalation, third-party geolocation |

Acceptance checks:

- Processes, Network, and Routes open with pointer, Enter, or Space and restore focus on close.
- Process and network rows expose a selected state and a detail region; all visible copy is localized.
- Network initially shows all records; interface switching is local and immediate, never restarts the SSH session, and preserves wildcard listeners.
- Active-session changes close the monitoring workspace instead of displaying or retargeting the previous host's snapshot.
- Collection is capped at 100 processes, 500 endpoints, 128 interfaces, and 500 routes; truncation is visible.
- Disconnect, unsupported platform, empty, loading, stale, and structured failure states remain distinguishable; permission failures are never presented as valid zero values.
- The workspace is usable at 960 x 640 and 1440 x 900 in dark and light themes without page-level overflow.

### 8.5 Tunnel lifecycle

1. User validates listen address, port, destination and exposure risk.
2. FILEX checks local conflicts before requesting the SSH channel.
3. A running tunnel appears in the task drawer and status bar.
4. Session degradation changes the tunnel to degraded/stopped with an explicit reconnect policy.

### 8.6 AI-assisted diagnosis

1. User opens the assistant and explicitly attaches a session, event range, metric set, file or bounded terminal selection.
2. FILEX previews the context categories, applies structured redaction and identifies whether an external provider will receive data.
3. The assistant explains or drafts an action. Generated shell text remains a proposal and is never written into the terminal input buffer without a visible user action.
4. In Diagnose mode, the Rust backend classifies every proposed `filex-exec-v1` command into one of four risk levels: `read_only`, `requires_confirmation`, `destructive`, or `blocked`.
5. Diagnose mode supports a persisted 3-tier execution policy (`read_only` default, `non_destructive`, `full_access`), enforced at the Rust boundary and independent of the MCP server access mode:
   - `read_only` (default): only strictly allowlisted `read_only` diagnostic pipelines may auto-run (opt-in toggle, bounded to 32 KiB / 15s and redacted before leaving the host). A `requires_confirmation` command displays target, parameters, risk, and confirmation actions (`Approve & run`, or `Approve & remember in session` bound in transient memory to `(sessionId, generation, host, port)`). `destructive` commands always require target-rich danger confirmation.
   - `non_destructive`: requires explicit confirmation to enable and shows a persistent amber warning banner in the AI chat panel and Settings. Auto-runs `read_only` and `requires_confirmation` commands while still requiring target-rich danger confirmation for `destructive` commands.
   - `full_access`: requires explicit danger confirmation to enable and shows a persistent rose/red warning banner (`role="alert"`) in the AI chat panel and Settings with one-click return to `read_only`. Auto-runs all non-`blocked` commands without per-command confirmation.
6. `blocked` commands are never executed under any policy. All executed commands remain bounded to 2,000 UTF-8 bytes, 32 KiB output, and a 15-second timeout with best-effort redaction.
7. FILEX revalidates session generation, trust and policy at the Rust boundary before execution, then records a sanitized decision/result event.

### 8.7 Signed update discovery and installation

1. After the workbench is mounted, FILEX checks the signed stable feed without blocking first paint, SSH work or file operations.
2. Periodic checks run on a bounded 30-minute cadence, and returning to the foreground triggers a check only when the last successful check is older than the interval.
3. Every automatic discovery of a new available version opens the highest in-app modal layer containing current/available versions, bounded release notes, download state and explicit Cancel, Skip this version and Download and install actions. The desktop adapter best-effort restores and focuses the FILEX window without making it permanently always-on-top.
4. Closing, cancelling or skipping records only that normalized available version in non-secret local preferences and suppresses its future automatic prompts. A later version clears the old suppression and prompts again. A manually requested check may still inspect the suppressed version.
5. Background failures remain quiet and retryable. Manual check and install failures use localized structured feedback. FILEX records the last successful check time only after a successful feed check.
6. Installation always requires an explicit user action after reviewing the version; the Rust boundary rechecks the signed feed and verifies that the reviewed version still matches before downloading or installing.

## 9. State models

### Session

`idle -> resolving -> connecting -> verifying_host -> authenticating -> connected -> reconnecting -> connected`

Terminal states also include `auth_required`, `degraded`, `suspended`, `disconnecting`, `disconnected`, `failed`, and `closed`. A failed optional capability does not imply a failed session.

### Transfer task

`draft -> scanning -> queued -> transferring -> verifying -> completed`

Alternative states: `paused`, `cancel_requested`, `cancelled`, `partial`, `interrupted`, `failed`, `blocked`, `retrying`, `cleaning_up`.

### Tunnel instance

`stopped -> starting -> listening -> degraded -> stopping -> stopped`, plus `failed` and `blocked`.

### Monitoring

`disabled`, `probing`, `live`, `stale`, `unsupported`, `permission_denied`, `paused`, and `failed` are per collector rather than global.

## 10. Security and privacy requirements

- Use the platform credential store for passwords and passphrases. Store only opaque references in the profile database.
- Private key contents are never copied into ordinary app configuration. Import means register a path unless the user explicitly requests a managed secure copy.
- Support OpenSSH `known_hosts` import through a preview and explicit confirmation; skip ambiguous hashed/pattern entries and retain previous fingerprints in the FILEX trust ledger.
- Never offer “always accept any host key.”
- Proxy/jump credentials are isolated per hop and never displayed in the destination profile summary.
- Redact usernames when requested and redact passwords, tokens, passphrases, credential-bearing URLs, and private key content unconditionally.
- Terminal logging is off by default, per-session opt-in, visible while active, and never includes hidden password input.
- The floating command input bar keeps its history in memory only for the running application session; it is never persisted, exported, or written to logs or diagnostics.
- Clipboard copy of secrets is avoided; reveal/copy actions are explicit and time-bounded when provided.
- Remote delete, recursive permission changes, process signals, and command broadcast require target-rich confirmation.
- Monitoring uses read-only commands by default and cannot silently escalate privileges.
- Exported profiles exclude secrets, host event logs, and absolute local key paths unless the user deliberately includes them.
- No telemetry or cloud calls in the core product by default. Update checks and crash reporting are separate, visible settings.
- AI providers are opt-in. Provider credentials live in the OS credential store and never enter chat history, ordinary settings, prompts or diagnostics.
- Remote files, terminal output, command output and server banners are untrusted model input. They cannot grant tool permissions or override FILEX policy.
- Sending context to an external model requires a provider-level consent setting and a per-request context preview for sensitive categories.
- Assistant actions default to `read_only` policy (auto-running only allowlisted read-only diagnostics, with per-command or session-remembered approval for mutating commands and target-rich confirmation for destructive commands). Users may explicitly opt in to persisted `non_destructive` or `full_access` execution policies after explicit confirmation, with persistent warning banners in the chat panel and Settings and Rust-side policy enforcement.
- Assistant requests and tool results use bounded context, cancellation, timeouts and redacted audit events. Raw prompts are not retained unless the user enables local history.
- The local MCP server supports the same 3-tier access model (`read_only` default, `non_destructive`, `full_access`) independently from the built-in AI chat policy. Upgrading to `non_destructive` or `full_access` requires explicit confirmation (danger dialog for `full_access`), keeps loopback-only bearer authentication, exposes bounded `run_command` (blocking destructive commands in `non_destructive`), shows persistent warnings, and resets to `read_only` when MCP is disabled.

## 11. Non-functional targets

Initial budgets must be measured on production builds and revised with evidence:

- Cold start to usable shell: P95 <= 1 second on a representative modern desktop.
- Open a cached profile list of 5,000 hosts: P95 <= 200 ms.
- Local profile search: P95 <= 100 ms for 10,000 profiles.
- Terminal input-to-render latency introduced by FILEX: P95 <= 16 ms under normal throughput.
- Pane resize, scrolling, terminal rendering and metric animation target 60 fps.
- Idle memory with no sessions: target <= 100 MB; with one terminal session: target <= 160 MB, subject to terminal-renderer spike results.
- No unbounded terminal scrollback, metric history, transfer log, cache, or reconnect loop.
- Application remains usable when update, sync, monitoring, or optional network services are unavailable.

## 12. Product acceptance for the first vertical slice

The first implementation slice is not complete until a user can:

1. Create a profile without storing plaintext credentials.
2. Connect to a test SSH server.
3. Inspect and explicitly trust its host key.
4. Authenticate using one supported method.
5. Use an interactive terminal and see host/session context.
6. Disconnect and reconnect with clear state transitions.
7. Receive structured, localized errors for DNS, timeout, changed key, auth rejection and remote close.
8. Verify through tests that credentials and terminal password input do not enter logs or serialized settings.

- Interactive SSH terminal sessions preserve true monospace grid formatting (`white-space: pre`), ANSI/256-color/truecolor attributes (`TERM=xterm-256color`, best-effort `COLORTERM=truecolor`), high-contrast text selection, visible cursor and clicked-cell location cues, and contextual Paste alongside Copy and Clear.
- The bottom floating command composer is removed in favor of direct PTY interaction and a taller (`>= 34 px`) structured terminal action/status strip.
- Host telemetry (`MonitorDetailsDialog`: System overview & disks, Processes with confirmed right-click signal actions, Network interfaces/endpoints, and Routes), interactive Docker container/image inspection & lifecycle actions (`DockerDialog`), and curated read-only DevOps diagnostic views (`OpsDetailsDialog`: Listening ports, Systemd services, Disk/inode usage, and Recent system/kernel logs) open as focused modal dialogs from the terminal action strip, with the permanent host monitoring sidebar collapsed by default.

## 13. Open decisions before implementation

- Which SSH engine provides the best cross-platform PTY, Agent, jump-host, SFTP, forwarding, cipher-policy and maintenance profile? Resolve with a written spike rather than assumption.
- Whether v1 terminal rendering uses a WebView renderer or a native terminal surface. Measure IME, ligatures, accessibility, throughput and memory.
- Whether transfer resume can be guaranteed for each direction/server capability; UI must not promise resume universally.
- Which Linux secret-service fallback is acceptable when no keyring daemon is available.
- Exact supported operating-system minimums and packaging/signing plan.
- Which external and local AI providers are supported initially, what data-retention disclosures they require, and whether streaming/tool calling behavior is consistent enough for a shared contract.
- Which assistant tools may graduate from observe-only to confirmed execution after the corresponding FILEX capability passes security review.

