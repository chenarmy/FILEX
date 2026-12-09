# ADR-0033: Local MCP Server for Terminal Diagnostics and Opt-In Execution

Status: accepted

Date: 2026-11-24

Amended: 2026-12-09

## Context

Operators frequently use external AI coding assistants and diagnostic tools (such as Claude Desktop, Cursor, Windsurf, or Antigravity) alongside FILEX. Manually copying terminal logs, process tables, and system metrics across windows slows incident triage and increases the risk of leaking unredacted credentials.

## Decision

- Expose an opt-in, loopback-only (`127.0.0.1:<port>`, default `19375`, disabled by default) JSON-RPC 2.0 MCP server inside `src-tauri/src/mcp_diagnostics.rs`, plus a stdio bridge mode (`filex --mcp`) so both Streamable HTTP and stdio MCP clients can connect. The stdio bridge prioritizes the active Tauri app-data identifier (`dev.filex.workbench`, with legacy `com.filex.desktop` and `FILEX` fallbacks) when reading `mcp-runtime.json` and bypasses system/environment HTTP proxies (`no_proxy`) for loopback forwarding.
- Require constant-time Bearer token authentication on `/mcp` with an automatically generated high-entropy token persisted in the OS credential store (`CredentialKind::McpAuthToken`, with only an opaque `mcp-auth-token:<uuid>` reference stored in SQLite `app_settings` and never in `SafeSettings` or logs). The token stays stable across app restarts, upgrades, port/mode changes, and MCP disable/re-enable cycles, rotating only when the user explicitly triggers Rotate token (`regenerate_mcp_token`). If the credential store is unavailable/unsupported on a fresh install with no existing reference, fall back to an in-memory ephemeral token; if an existing persisted reference cannot be rotated in the credential store, fail closed with a structured error so a revoked token can never resurrect on restart. Write the runtime discovery file (`mcp-runtime.json`) with owner-only permissions on Unix and remove it on stop/shutdown.
- Maintain a bounded per-session `TerminalOutputRing` (256 KiB per session, max 64 sessions) fed by SSH and local PTY output streams, stripped of ANSI escape sequences on request and redacted before returning.
- Expose strictly read-only diagnostic tools:
  - `list_terminal_sessions`
  - `read_terminal_output`
  - `get_session_diagnostics`
  - `list_session_processes`
  - `get_session_network`
  - `run_diagnostic_command` (enforced via `assistant_exec::classify_assistant_command`, rejecting any non-`ReadOnly` command)
  - `list_remote_files`
  - `read_remote_file` (rejecting sensitive targets via `references_sensitive_target`)
- Surface enable/disable, port, status, token rotation, and one-click JSON config copy in Settings -> MCP Terminal Diagnostics.
- Keep `read_only` as the default and safe access mode, and support a 3-tier access model (`read_only`, `non_destructive`, `full_access`). Selecting `non_destructive` or `full_access` is always an explicit user action, never inherited from a legacy setting, and downgrading or disabling MCP automatically resets to `read_only`.
- Require an explicit confirmation dialog when upgrading to `non_destructive`, explaining that token-holding local clients may execute non-destructive write/config commands in a connected SSH session without per-command FILEX prompts while FILEX still blocks commands classified as `destructive` or `blocked`.
- Require a shared danger confirmation before `full_access` can be selected. The confirmation names the full-access consequences: any local process or MCP client with the bearer token can run arbitrary non-interactive commands (including destructive operations) in a connected SSH session under that session user's privileges, with no per-command FILEX prompt; those commands may alter or delete remote data, change services, expose readable data, or interrupt access.
- In `non_destructive`, expose the standard diagnostic tools plus `run_command` and `upload_remote_file`. `run_command` is enforced at the Rust boundary via `assistant_exec::classify_assistant_command` to permit `ReadOnly` and `RequiresConfirmation` commands while rejecting `Destructive` and `Blocked` commands. `upload_remote_file` streams a bounded local regular file (up to 256 MiB, 300 s timeout) to a remote SFTP path using atomic staging + rename commit, defaulting to `overwrite: false`, rejecting path traversal (`..`) and sensitive local source paths, and rejecting sensitive remote targets in `non_destructive` mode.
- In `full_access`, expose the standard diagnostic tools plus `run_command` and `upload_remote_file`. `run_command` permits all non-`Blocked` commands (`ReadOnly`, `RequiresConfirmation`, `Destructive`), continuing to require an explicit connected SSH session ID and its current session generation, bounded to 2,000 UTF-8 bytes, 32 KiB of combined output and a 15-second timeout, with blocked control characters rejected and output best-effort redacted. `upload_remote_file` continues to enforce local file bounds, path traversal rejection, and local sensitive source path protection so local secrets cannot be exfiltrated.
- Do not expose `run_command` or `upload_remote_file` in read-only mode. Switching back to read-only removes both tools immediately when the saved server configuration restarts.
- Keep the server loopback-only and bearer-authenticated in all three modes. Elevated access consent does not relax token authentication, session-generation checks, bounded execution or output redaction.

## Consequences

- External AI/developer tools can inspect live FILEX terminal output and host diagnostics without copying secrets into settings or exposing network ports beyond loopback.
- The default read-only mode preserves FILEX's explicit human-confirmation invariant because mutating or destructive commands cannot be triggered.
- Full access is a deliberately dangerous, persistent local authorization for trusted MCP clients. It is visible in Settings, requires explicit warning acknowledgement, and should be disabled or token-rotated when the external client is no longer trusted. It is not suitable for shared machines or untrusted prompts.
