# ADR-0035: HTTP CONNECT Forwarding Rules and X11 Forwarding

- Status: Accepted
- Date: 2026-12-06

## Context

FILEX supports Local, Remote, and Dynamic SOCKS5 SSH tunnels as well as SOCKS5 and HTTP CONNECT outbound proxies for connecting to SSH hosts. Users working with HTTP-proxy-aware CLI tools or GUI X11 applications also need:
1. Local HTTP CONNECT tunnel rules forwarded through an active SSH session.
2. Opt-in SSH X11 forwarding without exposing the workstation's real `.Xauthority` cookie to remote hosts.

## Decision

1. **HTTP CONNECT tunnel kind**:
   - Extend `TunnelKind` with `HttpConnect` (`http_connect`).
   - Treat `HttpConnect` like `Dynamic` for validation (no static `target_host`/`target_port`, loopback default, non-loopback confirmation, auto-start permitted on loopback only).
   - Parse only strict `CONNECT <host>:<port> HTTP/1.x` requests with a 16 KiB header cap and 10-second handshake timeout; reject non-CONNECT methods and malformed targets with `405`/`400` and structured error codes.
   - Forward accepted targets over `ConnectedSshSession::open_direct_tcpip_stream` with the existing 64-connection cap and deterministic shutdown.
2. **X11 forwarding with cookie isolation**:
   - Add opt-in `X11ForwardingConfig` (`enabled`, `display`, `singleConnection`) on SSH profiles, disabled by default.
   - Generate a per-session random 16-byte `MIT-MAGIC-COOKIE-1` in Rust (`filex-ssh`) and send only the spoofed cookie in `channel.request_x11`.
   - When the server opens an X11 channel (`server_channel_open_x11`), read the X11 client setup header, verify the spoofed cookie in constant time, swap it in memory with the real local X11 cookie if present (or empty auth for cookie-less local X servers), and bridge to the local Unix socket (`/tmp/.X11-unix/X<n>`) or TCP display (`127.0.0.1:<6000+n>`).
   - Cap concurrent X11 channels at 64 and cancel all active bridges when the SSH session disconnects.

## Consequences

- No real local Xauthority secret leaves the workstation.
- Existing Local, Remote, and SOCKS5 rules remain backward-compatible.
- `open_direct_tcpip_stream` also establishes the transport primitive reused by VNC and RDP SSH loopback relays.
