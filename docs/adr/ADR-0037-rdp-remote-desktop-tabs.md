# ADR-0037: Tabbed RDP Remote Desktop with SSH-Consistent Host Verification

- Status: Accepted
- Date: 2026-12-06

## Context

Users managing Windows and Linux hosts need an integrated RDP client inside FILEX's tabbed workbench without switching to external clients or compromising FILEX's strict host verification and OS-credential-store invariants.

## Decision

1. **Pure-Rust RDP Engine (`crates/filex-rdp`)**:
   - Build on the `ironrdp` pure-Rust RDP protocol stack (`ironrdp-connector`, `ironrdp-session`, `ironrdp-pdu`, `ironrdp-graphics`, `ironrdp-tokio`) with `tokio-rustls` (`ring`) for TLS/CredSSP(NLA).
   - Intercept the server's X.509 certificate during the TLS upgrade phase via the shared custom `ServerCertVerifier`, compute its SHA-256 fingerprint under `TrustProtocol::RdpTls`, and evaluate it against `HostTrustLedger` BEFORE NLA sends credentials.
   - Keep passwords strictly inside `SecretLease` from the OS credential store (or one-time zeroized session memory).
2. **Transport and Workspace Parity**:
   - Accept generic `AsyncRead + AsyncWrite` transports so RDP supports direct TCP, outbound SOCKS5/HTTP CONNECT proxies, and optional zero-local-port SSH `direct-tcpip` relays.
   - Reuse the shared `RemoteDesktopWorkspace.vue` canvas renderer, dirty-rect backpressure channel, keyboard scancode/mouse input path, dynamic viewport resize, and opt-in text clipboard controls.
   - Scope v1 intentionally to display, input, resize, and opt-in text clipboard; exclude audio, USB, printer, and local drive redirection to minimize remote attack surface.

## Consequences

- RDP host verification matches SSH trust semantics and appears in the same Security settings ledger.
- No OpenSSL or FreeRDP native library build fragility across Windows, macOS, and Linux.
