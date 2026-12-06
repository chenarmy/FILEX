use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use filex_contracts::{
    AppError, CreateRemoteDesktopProfileInput, HostTrustSource, OperationResult,
    RecordHostTrustInput, RemoteDesktopClipboardEvent, RemoteDesktopConnectInput,
    RemoteDesktopFrameEncoding, RemoteDesktopFrameEvent, RemoteDesktopInputEvent,
    RemoteDesktopProbeResult, RemoteDesktopProfile, RemoteDesktopProtocol,
    RemoteDesktopSpecialCombo, RemoteState, SessionKind, SessionState, SessionSummary,
    TrustProtocol, UpdateRemoteDesktopProfileInput, capabilities_for_rdp, capabilities_for_vnc,
};
use filex_core::{HostTrustService, ProxyProfileService, RemoteDesktopProfileService};
use filex_credentials::{CredentialKind, CredentialStore, SystemCredentialStore};
use filex_rdp::{
    RdpCommand, RdpConnectOptions, RdpError, RdpEvent, connect_rdp_stream, probe_rdp_stream,
};
use filex_ssh::{ProxyConnectionSpec, connect_via_proxy};
use filex_vnc::{
    VncCommand, VncConnectOptions, VncError, VncEvent, connect_vnc_stream, probe_vnc_stream,
};
use tauri::{AppHandle, Emitter, State};
use tokio::{net::TcpStream, sync::mpsc};
use zeroize::Zeroizing;

use crate::{key_proxy_library::resolve_proxy_spec, session_runtime::SessionRuntime};

pub const REMOTE_DESKTOP_FRAME_EVENT: &str = "remote-desktop-frame";
pub const REMOTE_DESKTOP_CLIPBOARD_EVENT: &str = "remote-desktop-clipboard";
pub const REMOTE_DESKTOP_CLOSED_EVENT: &str = "remote-desktop-closed";

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteDesktopClosedPayload {
    pub session_id: String,
    pub generation: u64,
    pub reason: Option<String>,
}

enum ActiveDesktopCommand {
    Vnc(mpsc::Sender<VncCommand>),
    Rdp(mpsc::Sender<RdpCommand>),
}

struct ActiveDesktopSession {
    summary: SessionSummary,
    command_tx: ActiveDesktopCommand,
    clipboard_sync: bool,
}

#[derive(Default)]
pub(crate) struct RemoteDesktopRuntime {
    sessions: Mutex<HashMap<String, ActiveDesktopSession>>,
}

impl RemoteDesktopRuntime {
    pub(crate) fn shutdown(&self) {
        let entries: Vec<ActiveDesktopSession> = self
            .sessions
            .lock()
            .map(|mut map| map.drain().map(|(_, v)| v).collect())
            .unwrap_or_default();
        for entry in entries {
            match entry.command_tx {
                ActiveDesktopCommand::Vnc(tx) => {
                    let _ = tx.try_send(VncCommand::Close);
                }
                ActiveDesktopCommand::Rdp(tx) => {
                    let _ = tx.try_send(RdpCommand::Close);
                }
            }
        }
    }

    pub(crate) fn list_sessions(&self) -> Vec<SessionSummary> {
        self.sessions
            .lock()
            .map(|map| map.values().map(|s| s.summary.clone()).collect())
            .unwrap_or_default()
    }
}

fn rd_error(code: &str, message_key: &str, retryable: bool) -> AppError {
    AppError {
        code: code.to_owned(),
        message_key: message_key.to_owned(),
        retryable,
        remote_state: RemoteState::Unchanged,
        field: None,
    }
}

fn map_vnc_error(error: &VncError) -> AppError {
    match error {
        VncError::Timeout => rd_error("VNC_TIMEOUT", "errors.remoteDesktopTimeout", true),
        VncError::AuthenticationFailed => {
            rd_error("VNC_AUTH_FAILED", "errors.remoteDesktopAuthFailed", false)
        }
        VncError::InsecureDirectNotAllowed => rd_error(
            "VNC_INSECURE_DIRECT_BLOCKED",
            "errors.vncInsecureDirectBlocked",
            false,
        ),
        VncError::Tls(filex_tls::TlsTrustError::CertificateMismatch) => {
            rd_error("TLS_CERT_CHANGED", "errors.remoteDesktopCertChanged", false)
        }
        _ => rd_error(
            "VNC_CONNECT_FAILED",
            "errors.remoteDesktopConnectFailed",
            true,
        ),
    }
}

fn map_rdp_error(error: &RdpError) -> AppError {
    match error {
        RdpError::Timeout => rd_error("RDP_TIMEOUT", "errors.remoteDesktopTimeout", true),
        RdpError::NlaRequired => rd_error("RDP_NLA_REQUIRED", "errors.rdpNlaRequired", false),
        RdpError::TlsRequired => rd_error("RDP_TLS_REQUIRED", "errors.rdpTlsRequired", false),
        RdpError::Tls(filex_tls::TlsTrustError::CertificateMismatch) => {
            rd_error("TLS_CERT_CHANGED", "errors.remoteDesktopCertChanged", false)
        }
        _ => rd_error(
            "RDP_CONNECT_FAILED",
            "errors.remoteDesktopConnectFailed",
            true,
        ),
    }
}

fn trust_protocol_for(protocol: RemoteDesktopProtocol) -> TrustProtocol {
    match protocol {
        RemoteDesktopProtocol::Vnc => TrustProtocol::VncTls,
        RemoteDesktopProtocol::Rdp => TrustProtocol::RdpTls,
    }
}

fn trust_host_key(profile: &RemoteDesktopProfile) -> String {
    match profile.ssh_relay_profile_id.as_deref() {
        Some(ssh_id) => format!("via:{ssh_id}->{}", profile.host),
        None => profile.host.clone(),
    }
}

fn now_iso_timestamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    format!("{secs}")
}

trait BoxedStream: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send {}
impl<T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send> BoxedStream for T {}

async fn open_remote_desktop_stream(
    profile: &RemoteDesktopProfile,
    ssh_session_id: Option<&str>,
    sessions: &SessionRuntime,
    proxy_spec: Option<&ProxyConnectionSpec>,
    timeout: Duration,
) -> Result<Box<dyn BoxedStream>, AppError> {
    if let Some(relay_profile_id) = profile.ssh_relay_profile_id.as_deref() {
        let resolved_ssh_session_id = match ssh_session_id {
            Some(id) if !id.trim().is_empty() => id.to_owned(),
            _ => sessions
                .find_connected_session_id_for_profile(relay_profile_id)
                .await
                .ok_or_else(|| {
                    rd_error(
                        "SSH_RELAY_SESSION_REQUIRED",
                        "errors.sshRelaySessionRequired",
                        true,
                    )
                })?,
        };
        let stream = sessions
            .open_direct_tcpip_for_session(&resolved_ssh_session_id, &profile.host, profile.port)
            .await?;
        return Ok(Box::new(stream));
    }

    if let Some(spec) = proxy_spec {
        let stream = connect_via_proxy(spec, &profile.host, profile.port, timeout)
            .await
            .map_err(|_| rd_error("PROXY_CONNECT_FAILED", "errors.proxyConnectFailed", true))?;
        return Ok(Box::new(stream));
    }

    let tcp = tokio::time::timeout(
        timeout,
        TcpStream::connect((profile.host.as_str(), profile.port)),
    )
    .await
    .map_err(|_| {
        rd_error(
            "REMOTE_DESKTOP_TIMEOUT",
            "errors.remoteDesktopTimeout",
            true,
        )
    })?
    .map_err(|_| {
        rd_error(
            "REMOTE_DESKTOP_CONNECT_FAILED",
            "errors.remoteDesktopConnectFailed",
            true,
        )
    })?;
    Ok(Box::new(tcp))
}

#[tauri::command]
pub(crate) fn list_remote_desktop_profiles(
    service: State<'_, RemoteDesktopProfileService>,
) -> OperationResult<Vec<RemoteDesktopProfile>> {
    match service.list() {
        Ok(list) => OperationResult::success(list),
        Err(error) => OperationResult::failure(error),
    }
}

#[tauri::command]
pub(crate) fn create_remote_desktop_profile(
    input: CreateRemoteDesktopProfileInput,
    service: State<'_, RemoteDesktopProfileService>,
) -> OperationResult<RemoteDesktopProfile> {
    match service.create(input) {
        Ok(profile) => OperationResult::success(profile),
        Err(error) => OperationResult::failure(error),
    }
}

#[tauri::command]
pub(crate) fn update_remote_desktop_profile(
    id: String,
    input: UpdateRemoteDesktopProfileInput,
    service: State<'_, RemoteDesktopProfileService>,
) -> OperationResult<RemoteDesktopProfile> {
    match service.update(&id, input) {
        Ok(profile) => OperationResult::success(profile),
        Err(error) => OperationResult::failure(error),
    }
}

#[tauri::command]
pub(crate) fn delete_remote_desktop_profile(
    id: String,
    service: State<'_, RemoteDesktopProfileService>,
    credentials: State<'_, SystemCredentialStore>,
) -> OperationResult<()> {
    let existing = service.get(&id).ok();
    match service.delete(&id) {
        Ok(()) => {
            if let Some(reference) = existing.and_then(|p| p.credential_ref) {
                let _ = credentials.delete(&reference);
            }
            OperationResult::success(())
        }
        Err(error) => OperationResult::failure(error),
    }
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn probe_remote_desktop(
    profile_id: String,
    ssh_session_id: Option<String>,
    service: State<'_, RemoteDesktopProfileService>,
    proxies: State<'_, ProxyProfileService>,
    credentials: State<'_, SystemCredentialStore>,
    trust: State<'_, HostTrustService>,
    sessions: State<'_, SessionRuntime>,
) -> Result<OperationResult<RemoteDesktopProbeResult>, ()> {
    let result: Result<RemoteDesktopProbeResult, AppError> = async {
        let profile = service.get(&profile_id)?;
        let proxy_spec =
            resolve_proxy_spec(profile.proxy_profile_id.as_deref(), &proxies, &credentials)?;
        let timeout = Duration::from_secs(15);
        let stream = open_remote_desktop_stream(
            &profile,
            ssh_session_id.as_deref(),
            &sessions,
            proxy_spec.as_ref(),
            timeout,
        )
        .await?;
        let trust_protocol = trust_protocol_for(profile.protocol);
        let trust_host = trust_host_key(&profile);

        match profile.protocol {
            RemoteDesktopProtocol::Vnc => {
                let probe = probe_vnc_stream(stream, &profile.host, timeout)
                    .await
                    .map_err(|err| map_vnc_error(&err))?;
                let (evaluation, previous) = if let Some(cert) = probe.presented_cert.as_ref() {
                    let eval = trust.evaluate_for_protocol(
                        trust_protocol,
                        &trust_host,
                        profile.port,
                        &cert.algorithm,
                        &cert.fingerprint_sha256,
                    )?;
                    let prev = trust
                        .latest_for_protocol(
                            trust_protocol,
                            &trust_host,
                            profile.port,
                            &cert.algorithm,
                        )?
                        .map(|r| r.fingerprint_sha256);
                    (Some(eval), prev)
                } else {
                    (None, None)
                };
                let via_ssh = profile.ssh_relay_profile_id.is_some();
                Ok(RemoteDesktopProbeResult {
                    profile_id: profile.id,
                    protocol: profile.protocol,
                    trust_protocol,
                    host: profile.host,
                    port: profile.port,
                    via_ssh_profile_id: profile.ssh_relay_profile_id,
                    tls_encrypted: probe.tls_encrypted,
                    presented_fingerprint_sha256: probe
                        .presented_cert
                        .as_ref()
                        .map(|c| c.fingerprint_sha256.clone()),
                    presented_algorithm: probe.presented_cert.as_ref().map(|c| c.algorithm.clone()),
                    cert_subject: probe
                        .presented_cert
                        .as_ref()
                        .and_then(|c| c.subject.clone()),
                    cert_not_after: probe
                        .presented_cert
                        .as_ref()
                        .and_then(|c| c.not_after.clone()),
                    trust_evaluation: evaluation,
                    previous_fingerprint_sha256: previous,
                    requires_insecure_confirmation: !probe.tls_encrypted && !via_ssh,
                    requires_password: probe.requires_password,
                })
            }
            RemoteDesktopProtocol::Rdp => {
                let probe = probe_rdp_stream(stream, &profile.host, &profile.username, timeout)
                    .await
                    .map_err(|err| map_rdp_error(&err))?;
                let (evaluation, previous) = if let Some(cert) = probe.presented_cert.as_ref() {
                    let eval = trust.evaluate_for_protocol(
                        trust_protocol,
                        &trust_host,
                        profile.port,
                        &cert.algorithm,
                        &cert.fingerprint_sha256,
                    )?;
                    let prev = trust
                        .latest_for_protocol(
                            trust_protocol,
                            &trust_host,
                            profile.port,
                            &cert.algorithm,
                        )?
                        .map(|r| r.fingerprint_sha256);
                    (Some(eval), prev)
                } else {
                    (None, None)
                };
                Ok(RemoteDesktopProbeResult {
                    profile_id: profile.id,
                    protocol: profile.protocol,
                    trust_protocol,
                    host: profile.host,
                    port: profile.port,
                    via_ssh_profile_id: profile.ssh_relay_profile_id,
                    tls_encrypted: probe.tls_encrypted,
                    presented_fingerprint_sha256: probe
                        .presented_cert
                        .as_ref()
                        .map(|c| c.fingerprint_sha256.clone()),
                    presented_algorithm: probe.presented_cert.as_ref().map(|c| c.algorithm.clone()),
                    cert_subject: probe
                        .presented_cert
                        .as_ref()
                        .and_then(|c| c.subject.clone()),
                    cert_not_after: probe
                        .presented_cert
                        .as_ref()
                        .and_then(|c| c.not_after.clone()),
                    trust_evaluation: evaluation,
                    previous_fingerprint_sha256: previous,
                    requires_insecure_confirmation: !probe.tls_encrypted,
                    requires_password: true,
                })
            }
        }
    }
    .await;

    Ok(match result {
        Ok(data) => OperationResult::success(data),
        Err(error) => OperationResult::failure(error),
    })
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn connect_remote_desktop(
    app: AppHandle,
    input: RemoteDesktopConnectInput,
    password: Option<String>,
    service: State<'_, RemoteDesktopProfileService>,
    proxies: State<'_, ProxyProfileService>,
    credentials: State<'_, SystemCredentialStore>,
    trust: State<'_, HostTrustService>,
    sessions: State<'_, SessionRuntime>,
    runtime: State<'_, RemoteDesktopRuntime>,
) -> Result<OperationResult<SessionSummary>, ()> {
    let secret_password = password.map(Zeroizing::new);
    let result: Result<SessionSummary, AppError> = async {
        let profile = service.get(&input.profile_id)?;
        let trust_protocol = trust_protocol_for(profile.protocol);
        let trust_host = trust_host_key(&profile);

        if input.accept_trust
            && let (Some(fp), Some(alg)) = (
                input.expected_fingerprint_sha256.as_deref(),
                input.expected_algorithm.as_deref(),
            )
        {
            trust.record(RecordHostTrustInput {
                protocol: trust_protocol,
                host: trust_host.clone(),
                port: profile.port,
                algorithm: alg.to_owned(),
                fingerprint_sha256: fp.to_owned(),
                cert_subject: input.cert_subject.clone(),
                cert_not_after: input.cert_not_after.clone(),
                source: HostTrustSource::FilexDecision,
                observed_at: now_iso_timestamp(),
            })?;
        }

        // Resolve password from override or OS credential store
        let resolved_password: Option<Zeroizing<String>> =
            if let Some(pwd) = secret_password.filter(|p| !p.is_empty()) {
                if input.save_password {
                    if let Ok(reference) = credentials.put(CredentialKind::Password, pwd.as_str()) {
                        let _ = service.bind_credential(&profile.id, Some(&reference));
                    }
                }
                Some(pwd)
            } else if let Some(reference) = profile.credential_ref.as_deref() {
                credentials
                    .get(reference)
                    .ok()
                    .map(|lease| Zeroizing::new(lease.expose().to_owned()))
            } else {
                None
            };

        let proxy_spec =
            resolve_proxy_spec(profile.proxy_profile_id.as_deref(), &proxies, &credentials)?;
        let timeout = Duration::from_secs(15);
        let stream = open_remote_desktop_stream(
            &profile,
            input.ssh_session_id.as_deref(),
            &sessions,
            proxy_spec.as_ref(),
            timeout,
        )
        .await?;

        let session_id = uuid::Uuid::new_v4().to_string();
        let generation = 1_u64;

        match profile.protocol {
            RemoteDesktopProtocol::Vnc => {
                let via_ssh = profile.ssh_relay_profile_id.is_some();
                let (cmd_tx, mut evt_rx, _cert) = connect_vnc_stream(
                    stream,
                    VncConnectOptions {
                        server_host: profile.host.clone(),
                        username: (!profile.username.is_empty()).then(|| profile.username.clone()),
                        password: resolved_password.as_deref().map(|s| s.to_string()),
                        expected_fingerprint_sha256: input.expected_fingerprint_sha256.clone(),
                        allow_unencrypted: via_ssh
                            || profile.allow_insecure_direct
                            || input.allow_insecure_direct,
                        timeout,
                    },
                )
                .await
                .map_err(|err| map_vnc_error(&err))?;

                let summary = SessionSummary {
                    id: session_id.clone(),
                    generation,
                    profile_id: profile.id.clone(),
                    session_kind: SessionKind::Vnc,
                    capabilities: capabilities_for_vnc(profile.clipboard_sync),
                    state: SessionState::Connected,
                    host: profile.host.clone(),
                    port: profile.port,
                    username: profile.username.clone(),
                    last_error: None,
                };
                runtime
                    .sessions
                    .lock()
                    .map_err(|_| rd_error("SESSION_LOCKED", "errors.sessionLockFailed", true))?
                    .insert(
                        session_id.clone(),
                        ActiveDesktopSession {
                            summary: summary.clone(),
                            command_tx: ActiveDesktopCommand::Vnc(cmd_tx),
                            clipboard_sync: profile.clipboard_sync,
                        },
                    );
                let _ = service.mark_used(&profile.id);

                let emit_app = app.clone();
                let emit_session_id = session_id.clone();
                let clipboard_enabled = profile.clipboard_sync;
                tauri::async_runtime::spawn(async move {
                    while let Some(event) = evt_rx.recv().await {
                        match event {
                            VncEvent::Frame(tile) => {
                                let _ = emit_app.emit(
                                    REMOTE_DESKTOP_FRAME_EVENT,
                                    RemoteDesktopFrameEvent {
                                        session_id: emit_session_id.clone(),
                                        generation,
                                        desktop_width: tile.desktop_width,
                                        desktop_height: tile.desktop_height,
                                        x: tile.x,
                                        y: tile.y,
                                        width: tile.width,
                                        height: tile.height,
                                        encoding: RemoteDesktopFrameEncoding::Png,
                                        data_base64: tile.png_base64,
                                        desktop_name: tile.desktop_name,
                                    },
                                );
                            }
                            VncEvent::Clipboard(text) if clipboard_enabled => {
                                let _ = emit_app.emit(
                                    REMOTE_DESKTOP_CLIPBOARD_EVENT,
                                    RemoteDesktopClipboardEvent {
                                        session_id: emit_session_id.clone(),
                                        generation,
                                        text,
                                    },
                                );
                            }
                            VncEvent::Clipboard(_) => {}
                            VncEvent::Closed(reason) => {
                                let _ = emit_app.emit(
                                    REMOTE_DESKTOP_CLOSED_EVENT,
                                    RemoteDesktopClosedPayload {
                                        session_id: emit_session_id.clone(),
                                        generation,
                                        reason,
                                    },
                                );
                                break;
                            }
                        }
                    }
                });

                Ok(summary)
            }
            RemoteDesktopProtocol::Rdp => {
                let width = input.width.unwrap_or(profile.width);
                let height = input.height.unwrap_or(profile.height);
                let (cmd_tx, mut evt_rx, _cert) = connect_rdp_stream(
                    stream,
                    RdpConnectOptions {
                        server_host: profile.host.clone(),
                        username: profile.username.clone(),
                        password: resolved_password.as_deref().map(|s| s.to_string()),
                        domain: profile.domain.clone(),
                        width,
                        height,
                        expected_fingerprint_sha256: input.expected_fingerprint_sha256.clone(),
                        timeout,
                    },
                )
                .await
                .map_err(|err| map_rdp_error(&err))?;

                let summary = SessionSummary {
                    id: session_id.clone(),
                    generation,
                    profile_id: profile.id.clone(),
                    session_kind: SessionKind::Rdp,
                    capabilities: capabilities_for_rdp(profile.clipboard_sync),
                    state: SessionState::Connected,
                    host: profile.host.clone(),
                    port: profile.port,
                    username: profile.username.clone(),
                    last_error: None,
                };
                runtime
                    .sessions
                    .lock()
                    .map_err(|_| rd_error("SESSION_LOCKED", "errors.sessionLockFailed", true))?
                    .insert(
                        session_id.clone(),
                        ActiveDesktopSession {
                            summary: summary.clone(),
                            command_tx: ActiveDesktopCommand::Rdp(cmd_tx),
                            clipboard_sync: profile.clipboard_sync,
                        },
                    );
                let _ = service.mark_used(&profile.id);

                let emit_app = app.clone();
                let emit_session_id = session_id.clone();
                let clipboard_enabled = profile.clipboard_sync;
                tauri::async_runtime::spawn(async move {
                    while let Some(event) = evt_rx.recv().await {
                        match event {
                            RdpEvent::Frame(tile) => {
                                let _ = emit_app.emit(
                                    REMOTE_DESKTOP_FRAME_EVENT,
                                    RemoteDesktopFrameEvent {
                                        session_id: emit_session_id.clone(),
                                        generation,
                                        desktop_width: tile.desktop_width,
                                        desktop_height: tile.desktop_height,
                                        x: tile.x,
                                        y: tile.y,
                                        width: tile.width,
                                        height: tile.height,
                                        encoding: RemoteDesktopFrameEncoding::Png,
                                        data_base64: tile.png_base64,
                                        desktop_name: None,
                                    },
                                );
                            }
                            RdpEvent::Clipboard(text) if clipboard_enabled => {
                                let _ = emit_app.emit(
                                    REMOTE_DESKTOP_CLIPBOARD_EVENT,
                                    RemoteDesktopClipboardEvent {
                                        session_id: emit_session_id.clone(),
                                        generation,
                                        text,
                                    },
                                );
                            }
                            RdpEvent::Clipboard(_) => {}
                            RdpEvent::Closed(reason) => {
                                let _ = emit_app.emit(
                                    REMOTE_DESKTOP_CLOSED_EVENT,
                                    RemoteDesktopClosedPayload {
                                        session_id: emit_session_id.clone(),
                                        generation,
                                        reason,
                                    },
                                );
                                break;
                            }
                        }
                    }
                });

                Ok(summary)
            }
        }
    }
    .await;

    Ok(match result {
        Ok(summary) => OperationResult::success(summary),
        Err(error) => OperationResult::failure(error),
    })
}

#[tauri::command]
pub(crate) async fn send_remote_desktop_input(
    session_id: String,
    event: RemoteDesktopInputEvent,
    runtime: State<'_, RemoteDesktopRuntime>,
) -> Result<OperationResult<()>, ()> {
    let target = runtime.sessions.lock().ok().and_then(|map| {
        map.get(&session_id).map(|session| {
            let cmd = match &session.command_tx {
                ActiveDesktopCommand::Vnc(tx) => ActiveDesktopCommand::Vnc(tx.clone()),
                ActiveDesktopCommand::Rdp(tx) => ActiveDesktopCommand::Rdp(tx.clone()),
            };
            (cmd, session.clipboard_sync)
        })
    });
    let Some((cmd_tx, clipboard_sync)) = target else {
        return Ok(OperationResult::failure(rd_error(
            "SESSION_NOT_FOUND",
            "errors.sessionNotFound",
            false,
        )));
    };

    let send_ok = match (cmd_tx, event) {
        (
            ActiveDesktopCommand::Vnc(tx),
            RemoteDesktopInputEvent::Key {
                keysym, pressed, ..
            },
        ) => tx.send(VncCommand::Key { keysym, pressed }).await.is_ok(),
        (ActiveDesktopCommand::Vnc(tx), RemoteDesktopInputEvent::Pointer { x, y, button_mask }) => {
            tx.send(VncCommand::Pointer { x, y, button_mask })
                .await
                .is_ok()
        }
        (ActiveDesktopCommand::Vnc(tx), RemoteDesktopInputEvent::Wheel { x, y, delta_y, .. }) => {
            let btn = if delta_y < 0 { 8 } else { 16 };
            let _ = tx
                .send(VncCommand::Pointer {
                    x,
                    y,
                    button_mask: btn,
                })
                .await;
            tx.send(VncCommand::Pointer {
                x,
                y,
                button_mask: 0,
            })
            .await
            .is_ok()
        }
        (ActiveDesktopCommand::Vnc(tx), RemoteDesktopInputEvent::Clipboard { text }) => {
            if clipboard_sync {
                tx.send(VncCommand::Clipboard(text)).await.is_ok()
            } else {
                true
            }
        }
        (ActiveDesktopCommand::Vnc(tx), RemoteDesktopInputEvent::Resize { .. }) => {
            tx.send(VncCommand::RefreshFull).await.is_ok()
        }
        (ActiveDesktopCommand::Vnc(tx), RemoteDesktopInputEvent::SpecialCombo { combo }) => {
            let keysyms: &[u32] = match combo {
                RemoteDesktopSpecialCombo::CtrlAltDel => &[0xFFE3, 0xFFE9, 0xFFFF],
                RemoteDesktopSpecialCombo::CtrlAltBackspace => &[0xFFE3, 0xFFE9, 0xFF08],
                RemoteDesktopSpecialCombo::SuperKey => &[0xFFEB],
                RemoteDesktopSpecialCombo::AltTab => &[0xFFE9, 0xFF09],
            };
            for &ks in keysyms {
                let _ = tx
                    .send(VncCommand::Key {
                        keysym: ks,
                        pressed: true,
                    })
                    .await;
            }
            for &ks in keysyms.iter().rev() {
                let _ = tx
                    .send(VncCommand::Key {
                        keysym: ks,
                        pressed: false,
                    })
                    .await;
            }
            true
        }
        (
            ActiveDesktopCommand::Rdp(tx),
            RemoteDesktopInputEvent::Key {
                scancode,
                extended,
                pressed,
                ..
            },
        ) => tx
            .send(RdpCommand::Key {
                scancode,
                extended,
                pressed,
            })
            .await
            .is_ok(),
        (ActiveDesktopCommand::Rdp(tx), RemoteDesktopInputEvent::Pointer { x, y, button_mask }) => {
            let mut flags: u16 = 0x0800; // PTRFLAGS_MOVE
            if button_mask & 1 != 0 {
                flags |= 0x1000 | 0x8000; // LBUTTON | DOWN
            }
            if button_mask & 4 != 0 {
                flags |= 0x2000 | 0x8000; // RBUTTON | DOWN
            }
            if button_mask & 2 != 0 {
                flags |= 0x4000 | 0x8000; // MBUTTON | DOWN
            }
            tx.send(RdpCommand::Pointer { x, y, flags }).await.is_ok()
        }
        (ActiveDesktopCommand::Rdp(tx), RemoteDesktopInputEvent::Wheel { x, y, delta_y, .. }) => {
            let mut flags: u16 = 0x0200; // PTRFLAGS_WHEEL
            if delta_y > 0 {
                flags |= 0x0100 | 0x0078; // NEGATIVE + 120
            } else {
                flags |= 0x0078;
            }
            tx.send(RdpCommand::Pointer { x, y, flags }).await.is_ok()
        }
        (ActiveDesktopCommand::Rdp(tx), RemoteDesktopInputEvent::Resize { width, height }) => {
            tx.send(RdpCommand::Resize { width, height }).await.is_ok()
        }
        (ActiveDesktopCommand::Rdp(tx), RemoteDesktopInputEvent::Clipboard { text }) => {
            if clipboard_sync {
                tx.send(RdpCommand::Clipboard(text)).await.is_ok()
            } else {
                true
            }
        }
        (ActiveDesktopCommand::Rdp(tx), RemoteDesktopInputEvent::SpecialCombo { combo }) => {
            let scancodes: &[(u16, bool)] = match combo {
                RemoteDesktopSpecialCombo::CtrlAltDel => {
                    &[(0x1D, false), (0x38, false), (0x53, true)]
                }
                RemoteDesktopSpecialCombo::CtrlAltBackspace => {
                    &[(0x1D, false), (0x38, false), (0x0E, false)]
                }
                RemoteDesktopSpecialCombo::SuperKey => &[(0x5B, true)],
                RemoteDesktopSpecialCombo::AltTab => &[(0x38, false), (0x0F, false)],
            };
            for &(sc, ext) in scancodes {
                let _ = tx
                    .send(RdpCommand::Key {
                        scancode: sc,
                        extended: ext,
                        pressed: true,
                    })
                    .await;
            }
            for &(sc, ext) in scancodes.iter().rev() {
                let _ = tx
                    .send(RdpCommand::Key {
                        scancode: sc,
                        extended: ext,
                        pressed: false,
                    })
                    .await;
            }
            true
        }
    };

    if send_ok {
        Ok(OperationResult::success(()))
    } else {
        Ok(OperationResult::failure(rd_error(
            "REMOTE_DESKTOP_CLOSED",
            "errors.remoteDesktopClosed",
            false,
        )))
    }
}

#[tauri::command]
pub(crate) fn disconnect_remote_desktop(
    session_id: String,
    runtime: State<'_, RemoteDesktopRuntime>,
) -> OperationResult<()> {
    let removed = runtime
        .sessions
        .lock()
        .ok()
        .and_then(|mut map| map.remove(&session_id));
    if let Some(session) = removed {
        match session.command_tx {
            ActiveDesktopCommand::Vnc(tx) => {
                let _ = tx.try_send(VncCommand::Close);
            }
            ActiveDesktopCommand::Rdp(tx) => {
                let _ = tx.try_send(RdpCommand::Close);
            }
        }
    }
    OperationResult::success(())
}
