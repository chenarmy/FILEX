# ADR-0036: Unified Multi-Protocol Host Trust Ledger and VNC Remote Desktop

- Status: Accepted
- Date: 2026-12-06

## Context

FILEX enforces strict SHA-256 host-key verification for SSH via an append-only SQLite ledger. Adding VNC (with VeNCrypt TLS certificate pinning), RDP (TLS/NLA certificate verification), and FTPS requires identical security guarantees without duplicating trust stores or silently trusting changed certificates.

## Decision

1. **Unified Host Trust Ledger**:
   - Add `TrustProtocol` (`ssh`, `vnc_tls`, `rdp_tls`, `ftps_tls`) to `HostTrustRecord` and `host_trust_records` (SQLite migration defaults existing rows to `ssh`).
   - Add optional `cert_subject` and `cert_not_after` metadata columns for TLS-backed protocols.
   - Preserve append-only history (`previous_fingerprint_sha256`), unknown-first confirmation, and changed-identity hard blocking before credentials are sent.
2. **VNC Remote Desktop (`crates/filex-vnc`)**:
   - Implement a pure-Rust RFB 3.8 client over generic `AsyncRead + AsyncWrite + Unpin + Send` transports using `tokio` and `rustls` (`ring`).
   - Support VeNCrypt TLS security types (`TLSNone`, `TLSVnc`, `TLSPlain`, `X509None`, `X509Vnc`, `X509Plain`) with a custom `ServerCertVerifier` that extracts the leaf X.509 certificate SHA-256 fingerprint before authentication.
   - Support zero-local-port SSH loopback relay by dialing `127.0.0.1:<port>` (or configured target) directly through an authenticated SSH session's `direct-tcpip` stream.
   - Support standard VncAuth (DES challenge-response) and None over SSH relay; require explicit risk confirmation if connecting directly over unencrypted TCP without TLS.
   - Maintain a bounded RGBA framebuffer (capped at 4096×4096) in Rust and stream dirty-rectangle updates to a tabbed Vue `<canvas>` workspace (`RemoteDesktopWorkspace.vue`) with backpressure coalescing.

## Consequences

- VNC certificate pinning and SSH host-key verification share one security audit ledger and one user mental model.
- SSH loopback relay exposes zero local listening ports on the user's workstation.
- Pure-Rust implementation avoids native C/OpenSSL dependencies across Windows, macOS, and Linux CI builds.
