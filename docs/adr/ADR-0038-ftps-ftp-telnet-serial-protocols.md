# ADR-0038: Non-SSH Protocol Expansion (FTPS/FTP, Telnet, Serial)

- Status: Accepted
- Date: 2026-12-06

## Context

Operations work frequently involves legacy or non-SSH endpoints: FTPS/FTP file servers, Telnet network appliances, and local Serial consoles. Per `docs/FILETERM_FEATURE_REVIEW_AND_FILEX_PLAN.md`, these must never be squeezed into SSH profile types or leak SSH monitoring/tunnel assumptions.

## Decision

1. **Separate Session Kinds and Crates**:
   - Add `SessionKind::Ftps`, `SessionKind::Ftp`, `SessionKind::Telnet`, and `SessionKind::Serial` alongside `Ssh`, `Local`, `Vnc`, and `Rdp`.
   - Implement three dedicated pure-Rust crates:
     - `crates/filex-ftp`: Explicit FTPS (default) and Implicit FTPS over `tokio-rustls` with unified `TrustProtocol::FtpsTls` certificate pinning, plus plain FTP behind an explicit unencrypted confirmation; file-only workspace mode reusing FILEX's dual-pane file browser and transfer queue.
     - `crates/filex-telnet`: RFC 854 IAC negotiation (`SGA`, `ECHO`, `TTYPE`, `NAWS`), optional SOCKS5/HTTP CONNECT outbound proxy, explicit plaintext warning, xterm.js rendering, and command-history capture disabled by default.
     - `crates/filex-serial`: `serialport` (`default-features = false`, zero `libudev` system dependency on Linux) with port enumeration, baud/data/stop/parity/flow-control configuration, bounded reader/writer threads, deterministic handle release on close/exit, and xterm.js rendering.
2. **Strict Capability Isolation**:
   - `Ftps`/`Ftp` expose file-only capabilities (no terminal, no SSH monitor, no tunnels).
   - `Telnet`/`Serial` expose terminal capabilities only (no SFTP, no SSH monitor, no tunnels).

## Consequences

- Clean compile-time and runtime isolation prevents cross-protocol state leakage.
- Linux CI (`ubuntu-22.04`) builds cleanly without additional OS packages.
- FTPS benefits immediately from the unified host trust ledger introduced in ADR-0036.
