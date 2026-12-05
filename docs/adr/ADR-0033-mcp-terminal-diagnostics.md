# ADR-0033: Local MCP Server for Terminal Diagnostics and Opt-In Execution

Status: accepted

Date: 2026-11-24

Amended: 2026-12-05

## Context

Operators frequently use external AI coding assistants and diagnostic tools (such as Claude Desktop, Cursor, Windsurf, or Antigravity) alongside FILEX. Manually copying terminal logs, process tables, and system metrics across windows slows incident triage and increases the risk of leaking unredacted credentials.

## Decision

- Expose an opt-in, loopback-only (`127.0.0.1:<port>`, default `19375`, disabled by default) JSON-RPC 2.0 MCP server inside `src-tauri/src/mcp_diagnostics.rs`, plus a stdio bridge mode (`filex --mcp`) so both Streamable HTTP and stdio MCP clients can connect.
- Require constant-time Bearer token authentication on `/mcp` with an automatically generated high-entropy token per run and a runtime discovery file written with owner-only permissions on Unix and removed on stop/shutdown.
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
- In `non_destructive`, expose the standard diagnostic tools plus `run_command`, enforced at the Rust boundary via `assistant_exec::classify_assistant_command` to permit `ReadOnly` and `RequiresConfirmation` commands while rejecting `Destructive` and `Blocked` commands.
- In `full_access`, expose the standard diagnostic tools plus `run_command` permitting all non-`Blocked` commands (`ReadOnly`, `RequiresConfirmation`, `Destructive`). Continue to require an explicit connected SSH session ID and use its current session generation. Bound each command to 2,000 UTF-8 bytes, 32 KiB of combined output and a 15-second timeout; reject blocked control characters, redact output on a best-effort basis, and return the structured exit status.
- Do not expose `run_command` in read-only mode. Switching back to read-only removes the tool immediately when the saved server configuration restarts.
- Keep the server loopback-only and bearer-authenticated in all three modes. Elevated access consent does not relax token authentication, session-generation checks, bounded execution or output redaction.

## Consequences

- External AI/developer tools can inspect live FILEX terminal output and host diagnostics without copying secrets into settings or exposing network ports beyond loopback.
- The default read-only mode preserves FILEX's explicit human-confirmation invariant because mutating or destructive commands cannot be triggered.
- Full access is a deliberately dangerous, persistent local authorization for trusted MCP clients. It is visible in Settings, requires explicit warning acknowledgement, and should be disabled or token-rotated when the external client is no longer trusted. It is not suitable for shared machines or untrusted prompts.
