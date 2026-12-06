use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use filex_contracts::{
    AppError, CreateFtpProfileInput, CreateSerialProfileInput, CreateTelnetProfileInput,
    FtpProbeResult, FtpProfile, FtpSecurityMode, HostTrustSource, OperationResult,
    RecordHostTrustInput, RemoteFileEntry, RemoteState, SerialPortInfo, SerialProfile, SessionKind,
    SessionState, SessionSummary, TelnetProfile, TrustProtocol, UpdateFtpProfileInput,
    UpdateSerialProfileInput, UpdateTelnetProfileInput, capabilities_for_ftp,
    capabilities_for_serial, capabilities_for_telnet,
};
use filex_core::{
    FtpProfileService, HostTrustService, ProxyProfileService, SerialProfileService,
    TelnetProfileService,
};
use filex_credentials::{CredentialKind, CredentialStore, SystemCredentialStore};
use filex_ftp::{FtpClient, FtpConnectOptions, FtpError};
use filex_serial::{
    SerialCommand, SerialOpenConfig, SerialOutputEvent, list_serial_ports as discover_serial_ports,
    open_serial_session,
};
use filex_ssh::{ProxyConnectionSpec, connect_via_proxy};
use filex_telnet::{TelnetCommand, TelnetOutputEvent, spawn_telnet_session};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::{
    net::TcpStream,
    sync::{Mutex as AsyncMutex, mpsc},
};
use zeroize::Zeroizing;

use crate::{
    TerminalEventPayload, key_proxy_library::resolve_proxy_spec,
    mcp_diagnostics::TerminalOutputRing, terminal_logging::TerminalLogRuntime,
};

struct ActiveFtpSession {
    client: Arc<AsyncMutex<FtpClient>>,
}

#[derive(Default)]
pub(crate) struct NonSshRuntime {
    ftp_sessions: Mutex<HashMap<String, ActiveFtpSession>>,
    telnet_sessions: Mutex<HashMap<String, mpsc::Sender<TelnetCommand>>>,
    serial_sessions: Mutex<HashMap<String, mpsc::Sender<SerialCommand>>>,
}

impl NonSshRuntime {
    pub(crate) async fn shutdown(&self) {
        let telnets: Vec<mpsc::Sender<TelnetCommand>> = self
            .telnet_sessions
            .lock()
            .map(|mut map| map.drain().map(|(_, tx)| tx).collect())
            .unwrap_or_default();
        for tx in telnets {
            let _ = tx.try_send(TelnetCommand::Close);
        }

        let serials: Vec<mpsc::Sender<SerialCommand>> = self
            .serial_sessions
            .lock()
            .map(|mut map| map.drain().map(|(_, tx)| tx).collect())
            .unwrap_or_default();
        for tx in serials {
            let _ = tx.try_send(SerialCommand::Close);
        }

        let ftps: Vec<Arc<AsyncMutex<FtpClient>>> = self
            .ftp_sessions
            .lock()
            .map(|mut map| map.drain().map(|(_, s)| s.client).collect())
            .unwrap_or_default();
        drop(ftps);
    }
}

fn proto_error(code: &str, message_key: &str, retryable: bool) -> AppError {
    AppError {
        code: code.to_owned(),
        message_key: message_key.to_owned(),
        retryable,
        remote_state: RemoteState::Unchanged,
        field: None,
    }
}

fn map_ftp_error(error: &FtpError) -> AppError {
    match error {
        FtpError::Timeout => proto_error("FTP_TIMEOUT", "errors.ftpTimeout", true),
        FtpError::AuthenticationFailed => {
            proto_error("FTP_AUTH_FAILED", "errors.ftpAuthFailed", false)
        }
        FtpError::InsecurePlainNotAllowed => {
            proto_error("FTP_INSECURE_BLOCKED", "errors.ftpInsecureBlocked", false)
        }
        FtpError::Tls(filex_tls::TlsTrustError::CertificateMismatch) => {
            proto_error("TLS_CERT_CHANGED", "errors.ftpsCertChanged", false)
        }
        _ => proto_error("FTP_OPERATION_FAILED", "errors.ftpOperationFailed", true),
    }
}

fn now_epoch_str() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        .to_string()
}

async fn dial_tcp_or_proxy(
    host: &str,
    port: u16,
    proxy_spec: Option<&ProxyConnectionSpec>,
    timeout: Duration,
) -> Result<TcpStream, AppError> {
    if let Some(spec) = proxy_spec {
        return connect_via_proxy(spec, host, port, timeout)
            .await
            .map_err(|_| proto_error("PROXY_CONNECT_FAILED", "errors.proxyConnectFailed", true));
    }
    tokio::time::timeout(timeout, TcpStream::connect((host, port)))
        .await
        .map_err(|_| proto_error("CONNECT_TIMEOUT", "errors.sshConnectTimeout", true))?
        .map_err(|_| proto_error("CONNECT_FAILED", "errors.sshTransportFailed", true))
}

// ── FTP / FTPS Commands ─────────────────────────────────────────────────────

#[tauri::command]
pub(crate) fn list_ftp_profiles(
    service: State<'_, FtpProfileService>,
) -> OperationResult<Vec<FtpProfile>> {
    match service.list() {
        Ok(list) => OperationResult::success(list),
        Err(error) => OperationResult::failure(error),
    }
}

#[tauri::command]
pub(crate) fn create_ftp_profile(
    input: CreateFtpProfileInput,
    service: State<'_, FtpProfileService>,
) -> OperationResult<FtpProfile> {
    match service.create(input) {
        Ok(profile) => OperationResult::success(profile),
        Err(error) => OperationResult::failure(error),
    }
}

#[tauri::command]
pub(crate) fn update_ftp_profile(
    id: String,
    input: UpdateFtpProfileInput,
    service: State<'_, FtpProfileService>,
) -> OperationResult<FtpProfile> {
    match service.update(&id, input) {
        Ok(profile) => OperationResult::success(profile),
        Err(error) => OperationResult::failure(error),
    }
}

#[tauri::command]
pub(crate) fn delete_ftp_profile(
    id: String,
    service: State<'_, FtpProfileService>,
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
pub(crate) async fn probe_ftp_profile(
    profile_id: String,
    service: State<'_, FtpProfileService>,
    proxies: State<'_, ProxyProfileService>,
    credentials: State<'_, SystemCredentialStore>,
    trust: State<'_, HostTrustService>,
) -> Result<OperationResult<FtpProbeResult>, ()> {
    let result: Result<FtpProbeResult, AppError> = async {
        let profile = service.get(&profile_id)?;
        let proxy_spec =
            resolve_proxy_spec(profile.proxy_profile_id.as_deref(), &proxies, &credentials)?;
        let timeout = Duration::from_secs(15);
        let tcp =
            dial_tcp_or_proxy(&profile.host, profile.port, proxy_spec.as_ref(), timeout).await?;
        let probe = FtpClient::probe_stream(tcp, &profile.host, profile.security_mode, timeout)
            .await
            .map_err(|err| map_ftp_error(&err))?;

        let (evaluation, previous) = if let Some(cert) = probe.presented_cert.as_ref() {
            let eval = trust.evaluate_for_protocol(
                TrustProtocol::FtpsTls,
                &profile.host,
                profile.port,
                &cert.algorithm,
                &cert.fingerprint_sha256,
            )?;
            let prev = trust
                .latest_for_protocol(
                    TrustProtocol::FtpsTls,
                    &profile.host,
                    profile.port,
                    &cert.algorithm,
                )?
                .map(|r| r.fingerprint_sha256);
            (Some(eval), prev)
        } else {
            (None, None)
        };

        Ok(FtpProbeResult {
            profile_id: profile.id,
            host: profile.host,
            port: profile.port,
            security_mode: profile.security_mode,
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
            requires_insecure_confirmation: profile.security_mode == FtpSecurityMode::PlainInsecure,
        })
    }
    .await;

    Ok(match result {
        Ok(data) => OperationResult::success(data),
        Err(error) => OperationResult::failure(error),
    })
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn connect_ftp_profile(
    profile_id: String,
    password: Option<String>,
    save_password: bool,
    accept_trust: bool,
    allow_insecure_plain: bool,
    expected_fingerprint_sha256: Option<String>,
    expected_algorithm: Option<String>,
    cert_subject: Option<String>,
    cert_not_after: Option<String>,
    service: State<'_, FtpProfileService>,
    proxies: State<'_, ProxyProfileService>,
    credentials: State<'_, SystemCredentialStore>,
    trust: State<'_, HostTrustService>,
    runtime: State<'_, NonSshRuntime>,
) -> Result<OperationResult<SessionSummary>, ()> {
    let secret = password.map(Zeroizing::new);
    let result: Result<SessionSummary, AppError> = async {
        let profile = service.get(&profile_id)?;
        if accept_trust
            && let (Some(fp), Some(alg)) = (
                expected_fingerprint_sha256.as_deref(),
                expected_algorithm.as_deref(),
            )
        {
            trust.record(RecordHostTrustInput {
                protocol: TrustProtocol::FtpsTls,
                host: profile.host.clone(),
                port: profile.port,
                algorithm: alg.to_owned(),
                fingerprint_sha256: fp.to_owned(),
                cert_subject,
                cert_not_after,
                source: HostTrustSource::FilexDecision,
                observed_at: now_epoch_str(),
            })?;
        }

        let resolved_password = if let Some(pwd) = secret.filter(|p| !p.is_empty()) {
            if save_password
                && let Ok(reference) = credentials.put(CredentialKind::Password, pwd.as_str())
            {
                let _ = service.bind_credential(&profile.id, Some(&reference));
            }
            pwd
        } else if let Some(reference) = profile.credential_ref.as_deref() {
            let lease = credentials
                .get(reference)
                .map_err(|err| crate::map_credential_error(&err))?;
            Zeroizing::new(lease.expose().to_owned())
        } else {
            Zeroizing::new(String::new())
        };

        let proxy_spec =
            resolve_proxy_spec(profile.proxy_profile_id.as_deref(), &proxies, &credentials)?;
        let timeout = Duration::from_secs(15);
        let tcp =
            dial_tcp_or_proxy(&profile.host, profile.port, proxy_spec.as_ref(), timeout).await?;

        let client = FtpClient::connect_stream(
            tcp,
            FtpConnectOptions {
                host: profile.host.clone(),
                port: profile.port,
                username: profile.username.clone(),
                password: resolved_password.to_string(),
                security_mode: profile.security_mode,
                expected_fingerprint_sha256,
                allow_insecure_plain,
                timeout,
            },
        )
        .await
        .map_err(|err| map_ftp_error(&err))?;

        let session_id = uuid::Uuid::new_v4().to_string();
        let session_kind = if profile.security_mode == FtpSecurityMode::PlainInsecure {
            SessionKind::Ftp
        } else {
            SessionKind::Ftps
        };
        let summary = SessionSummary {
            id: session_id.clone(),
            generation: 1,
            profile_id: profile.id.clone(),
            session_kind,
            capabilities: capabilities_for_ftp(),
            state: SessionState::Connected,
            host: profile.host.clone(),
            port: profile.port,
            username: profile.username.clone(),
            last_error: None,
        };
        runtime
            .ftp_sessions
            .lock()
            .map_err(|_| proto_error("SESSION_LOCKED", "errors.sessionLockFailed", true))?
            .insert(
                session_id,
                ActiveFtpSession {
                    client: Arc::new(AsyncMutex::new(client)),
                },
            );
        let _ = service.mark_used(&profile.id);
        Ok(summary)
    }
    .await;

    Ok(match result {
        Ok(summary) => OperationResult::success(summary),
        Err(error) => OperationResult::failure(error),
    })
}

#[tauri::command]
pub(crate) async fn list_ftp_directory(
    session_id: String,
    path: String,
    runtime: State<'_, NonSshRuntime>,
) -> Result<OperationResult<Vec<RemoteFileEntry>>, ()> {
    let client = runtime
        .ftp_sessions
        .lock()
        .ok()
        .and_then(|map| map.get(&session_id).map(|s| s.client.clone()));
    let Some(client) = client else {
        return Ok(OperationResult::failure(proto_error(
            "SESSION_NOT_FOUND",
            "errors.sessionNotFound",
            false,
        )));
    };
    let mut guard = client.lock().await;
    Ok(match guard.list_directory(&path).await {
        Ok(entries) => OperationResult::success(entries),
        Err(err) => OperationResult::failure(map_ftp_error(&err)),
    })
}

#[tauri::command]
pub(crate) async fn create_ftp_directory(
    session_id: String,
    path: String,
    runtime: State<'_, NonSshRuntime>,
) -> Result<OperationResult<()>, ()> {
    let client = runtime
        .ftp_sessions
        .lock()
        .ok()
        .and_then(|map| map.get(&session_id).map(|s| s.client.clone()));
    let Some(client) = client else {
        return Ok(OperationResult::failure(proto_error(
            "SESSION_NOT_FOUND",
            "errors.sessionNotFound",
            false,
        )));
    };
    let mut guard = client.lock().await;
    Ok(match guard.mkdir(&path).await {
        Ok(()) => OperationResult::success(()),
        Err(err) => OperationResult::failure(map_ftp_error(&err)),
    })
}

#[tauri::command]
pub(crate) async fn delete_ftp_entry(
    session_id: String,
    path: String,
    is_directory: bool,
    runtime: State<'_, NonSshRuntime>,
) -> Result<OperationResult<()>, ()> {
    let client = runtime
        .ftp_sessions
        .lock()
        .ok()
        .and_then(|map| map.get(&session_id).map(|s| s.client.clone()));
    let Some(client) = client else {
        return Ok(OperationResult::failure(proto_error(
            "SESSION_NOT_FOUND",
            "errors.sessionNotFound",
            false,
        )));
    };
    let mut guard = client.lock().await;
    let res = if is_directory {
        guard.delete_dir(&path).await
    } else {
        guard.delete_file(&path).await
    };
    Ok(match res {
        Ok(()) => OperationResult::success(()),
        Err(err) => OperationResult::failure(map_ftp_error(&err)),
    })
}

#[tauri::command]
pub(crate) async fn rename_ftp_entry(
    session_id: String,
    from: String,
    to: String,
    runtime: State<'_, NonSshRuntime>,
) -> Result<OperationResult<()>, ()> {
    let client = runtime
        .ftp_sessions
        .lock()
        .ok()
        .and_then(|map| map.get(&session_id).map(|s| s.client.clone()));
    let Some(client) = client else {
        return Ok(OperationResult::failure(proto_error(
            "SESSION_NOT_FOUND",
            "errors.sessionNotFound",
            false,
        )));
    };
    let mut guard = client.lock().await;
    Ok(match guard.rename(&from, &to).await {
        Ok(()) => OperationResult::success(()),
        Err(err) => OperationResult::failure(map_ftp_error(&err)),
    })
}

#[tauri::command]
pub(crate) async fn download_ftp_file(
    session_id: String,
    remote_path: String,
    local_path: String,
    runtime: State<'_, NonSshRuntime>,
) -> Result<OperationResult<u64>, ()> {
    let client = runtime
        .ftp_sessions
        .lock()
        .ok()
        .and_then(|map| map.get(&session_id).map(|s| s.client.clone()));
    let Some(client) = client else {
        return Ok(OperationResult::failure(proto_error(
            "SESSION_NOT_FOUND",
            "errors.sessionNotFound",
            false,
        )));
    };
    let bytes = {
        let mut guard = client.lock().await;
        match guard.download_bytes(&remote_path, 64 * 1024 * 1024).await {
            Ok(bytes) => bytes,
            Err(err) => return Ok(OperationResult::failure(map_ftp_error(&err))),
        }
    };
    let len = bytes.len() as u64;
    Ok(match tokio::fs::write(&local_path, &bytes).await {
        Ok(()) => OperationResult::success(len),
        Err(_) => OperationResult::failure(proto_error(
            "LOCAL_WRITE_FAILED",
            "errors.localFileWriteFailed",
            false,
        )),
    })
}

#[tauri::command]
pub(crate) async fn upload_ftp_file(
    session_id: String,
    local_path: String,
    remote_path: String,
    runtime: State<'_, NonSshRuntime>,
) -> Result<OperationResult<u64>, ()> {
    let client = runtime
        .ftp_sessions
        .lock()
        .ok()
        .and_then(|map| map.get(&session_id).map(|s| s.client.clone()));
    let Some(client) = client else {
        return Ok(OperationResult::failure(proto_error(
            "SESSION_NOT_FOUND",
            "errors.sessionNotFound",
            false,
        )));
    };
    let bytes = match tokio::fs::read(&local_path).await {
        Ok(bytes) if bytes.len() <= 64 * 1024 * 1024 => bytes,
        _ => {
            return Ok(OperationResult::failure(proto_error(
                "LOCAL_READ_FAILED",
                "errors.localFileReadFailed",
                false,
            )));
        }
    };
    let len = bytes.len() as u64;
    let mut guard = client.lock().await;
    Ok(match guard.upload_bytes(&remote_path, &bytes).await {
        Ok(()) => OperationResult::success(len),
        Err(err) => OperationResult::failure(map_ftp_error(&err)),
    })
}

#[tauri::command]
pub(crate) fn disconnect_ftp_session(
    session_id: String,
    runtime: State<'_, NonSshRuntime>,
) -> OperationResult<()> {
    if let Ok(mut map) = runtime.ftp_sessions.lock() {
        map.remove(&session_id);
    }
    OperationResult::success(())
}

// ── Telnet Commands ─────────────────────────────────────────────────────────

#[tauri::command]
pub(crate) fn list_telnet_profiles(
    service: State<'_, TelnetProfileService>,
) -> OperationResult<Vec<TelnetProfile>> {
    match service.list() {
        Ok(list) => OperationResult::success(list),
        Err(error) => OperationResult::failure(error),
    }
}

#[tauri::command]
pub(crate) fn create_telnet_profile(
    input: CreateTelnetProfileInput,
    service: State<'_, TelnetProfileService>,
) -> OperationResult<TelnetProfile> {
    match service.create(input) {
        Ok(profile) => OperationResult::success(profile),
        Err(error) => OperationResult::failure(error),
    }
}

#[tauri::command]
pub(crate) fn update_telnet_profile(
    id: String,
    input: UpdateTelnetProfileInput,
    service: State<'_, TelnetProfileService>,
) -> OperationResult<TelnetProfile> {
    match service.update(&id, input) {
        Ok(profile) => OperationResult::success(profile),
        Err(error) => OperationResult::failure(error),
    }
}

#[tauri::command]
pub(crate) fn delete_telnet_profile(
    id: String,
    service: State<'_, TelnetProfileService>,
) -> OperationResult<()> {
    match service.delete(&id) {
        Ok(()) => OperationResult::success(()),
        Err(error) => OperationResult::failure(error),
    }
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn connect_telnet_profile(
    app: AppHandle,
    profile_id: String,
    columns: Option<u16>,
    rows: Option<u16>,
    service: State<'_, TelnetProfileService>,
    proxies: State<'_, ProxyProfileService>,
    credentials: State<'_, SystemCredentialStore>,
    runtime: State<'_, NonSshRuntime>,
) -> Result<OperationResult<SessionSummary>, ()> {
    let result: Result<SessionSummary, AppError> = async {
        let profile = service.get(&profile_id)?;
        let proxy_spec =
            resolve_proxy_spec(profile.proxy_profile_id.as_deref(), &proxies, &credentials)?;
        let tcp = dial_tcp_or_proxy(
            &profile.host,
            profile.port,
            proxy_spec.as_ref(),
            Duration::from_secs(15),
        )
        .await?;
        let (cmd_tx, mut out_rx) = spawn_telnet_session(
            tcp,
            profile.terminal_type.clone(),
            columns.unwrap_or(120),
            rows.unwrap_or(32),
        );
        let session_id = uuid::Uuid::new_v4().to_string();
        let summary = SessionSummary {
            id: session_id.clone(),
            generation: 1,
            profile_id: profile.id.clone(),
            session_kind: SessionKind::Telnet,
            capabilities: capabilities_for_telnet(),
            state: SessionState::Connected,
            host: profile.host.clone(),
            port: profile.port,
            username: "telnet".to_owned(),
            last_error: None,
        };
        runtime
            .telnet_sessions
            .lock()
            .map_err(|_| proto_error("SESSION_LOCKED", "errors.sessionLockFailed", true))?
            .insert(session_id.clone(), cmd_tx);
        let _ = service.mark_used(&profile.id);

        let emit_app = app.clone();
        let emit_id = session_id.clone();
        tauri::async_runtime::spawn(async move {
            while let Some(event) = out_rx.recv().await {
                let payload = match event {
                    TelnetOutputEvent::Data(data) => {
                        emit_app
                            .state::<TerminalLogRuntime>()
                            .append(&emit_app, &emit_id, &data);
                        emit_app
                            .state::<TerminalOutputRing>()
                            .append(&emit_id, &data);
                        TerminalEventPayload {
                            session_id: emit_id.clone(),
                            kind: "data",
                            data: Some(data),
                            exit_status: None,
                        }
                    }
                    TelnetOutputEvent::Closed => TerminalEventPayload {
                        session_id: emit_id.clone(),
                        kind: "closed",
                        data: None,
                        exit_status: None,
                    },
                };
                let is_closed = payload.kind == "closed";
                let _ = emit_app.emit("terminal-output", payload);
                if is_closed {
                    break;
                }
            }
        });
        Ok(summary)
    }
    .await;

    Ok(match result {
        Ok(summary) => OperationResult::success(summary),
        Err(error) => OperationResult::failure(error),
    })
}

#[tauri::command]
pub(crate) async fn write_telnet_input(
    session_id: String,
    data: Vec<u8>,
    runtime: State<'_, NonSshRuntime>,
) -> Result<OperationResult<()>, ()> {
    let tx = runtime
        .telnet_sessions
        .lock()
        .ok()
        .and_then(|map| map.get(&session_id).cloned());
    let Some(tx) = tx else {
        return Ok(OperationResult::failure(proto_error(
            "SESSION_NOT_FOUND",
            "errors.sessionNotFound",
            false,
        )));
    };
    Ok(if tx.send(TelnetCommand::Input(data)).await.is_ok() {
        OperationResult::success(())
    } else {
        OperationResult::failure(proto_error(
            "SESSION_CLOSED",
            "errors.sessionNotConnected",
            false,
        ))
    })
}

#[tauri::command]
pub(crate) async fn resize_telnet(
    session_id: String,
    columns: u16,
    rows: u16,
    runtime: State<'_, NonSshRuntime>,
) -> Result<OperationResult<()>, ()> {
    let tx = runtime
        .telnet_sessions
        .lock()
        .ok()
        .and_then(|map| map.get(&session_id).cloned());
    let Some(tx) = tx else {
        return Ok(OperationResult::success(()));
    };
    let _ = tx.send(TelnetCommand::Resize { columns, rows }).await;
    Ok(OperationResult::success(()))
}

#[tauri::command]
pub(crate) fn disconnect_telnet_session(
    session_id: String,
    runtime: State<'_, NonSshRuntime>,
) -> OperationResult<()> {
    if let Ok(mut map) = runtime.telnet_sessions.lock()
        && let Some(tx) = map.remove(&session_id)
    {
        let _ = tx.try_send(TelnetCommand::Close);
    }
    OperationResult::success(())
}

// ── Serial Commands ─────────────────────────────────────────────────────────

#[tauri::command]
pub(crate) fn list_serial_ports() -> OperationResult<Vec<SerialPortInfo>> {
    OperationResult::success(discover_serial_ports())
}

#[tauri::command]
pub(crate) fn list_serial_profiles(
    service: State<'_, SerialProfileService>,
) -> OperationResult<Vec<SerialProfile>> {
    match service.list() {
        Ok(list) => OperationResult::success(list),
        Err(error) => OperationResult::failure(error),
    }
}

#[tauri::command]
pub(crate) fn create_serial_profile(
    input: CreateSerialProfileInput,
    service: State<'_, SerialProfileService>,
) -> OperationResult<SerialProfile> {
    match service.create(input) {
        Ok(profile) => OperationResult::success(profile),
        Err(error) => OperationResult::failure(error),
    }
}

#[tauri::command]
pub(crate) fn update_serial_profile(
    id: String,
    input: UpdateSerialProfileInput,
    service: State<'_, SerialProfileService>,
) -> OperationResult<SerialProfile> {
    match service.update(&id, input) {
        Ok(profile) => OperationResult::success(profile),
        Err(error) => OperationResult::failure(error),
    }
}

#[tauri::command]
pub(crate) fn delete_serial_profile(
    id: String,
    service: State<'_, SerialProfileService>,
) -> OperationResult<()> {
    match service.delete(&id) {
        Ok(()) => OperationResult::success(()),
        Err(error) => OperationResult::failure(error),
    }
}

#[tauri::command]
pub(crate) fn connect_serial_profile(
    app: AppHandle,
    profile_id: String,
    service: State<'_, SerialProfileService>,
    runtime: State<'_, NonSshRuntime>,
) -> OperationResult<SessionSummary> {
    let profile = match service.get(&profile_id) {
        Ok(p) => p,
        Err(error) => return OperationResult::failure(error),
    };
    let (cmd_tx, mut out_rx) = match open_serial_session(SerialOpenConfig {
        port_name: profile.port_name.clone(),
        baud_rate: profile.baud_rate,
        data_bits: profile.data_bits,
        stop_bits: profile.stop_bits,
        parity: profile.parity,
        flow_control: profile.flow_control,
    }) {
        Ok(pair) => pair,
        Err(_) => {
            return OperationResult::failure(proto_error(
                "SERIAL_OPEN_FAILED",
                "errors.serialOpenFailed",
                true,
            ));
        }
    };

    let session_id = uuid::Uuid::new_v4().to_string();
    let summary = SessionSummary {
        id: session_id.clone(),
        generation: 1,
        profile_id: profile.id.clone(),
        session_kind: SessionKind::Serial,
        capabilities: capabilities_for_serial(),
        state: SessionState::Connected,
        host: profile.port_name.clone(),
        port: 0,
        username: format!("{} baud", profile.baud_rate),
        last_error: None,
    };
    if let Ok(mut map) = runtime.serial_sessions.lock() {
        map.insert(session_id.clone(), cmd_tx);
    }
    let _ = service.mark_used(&profile.id);

    let emit_app = app.clone();
    let emit_id = session_id.clone();
    tauri::async_runtime::spawn(async move {
        while let Some(event) = out_rx.recv().await {
            let payload = match event {
                SerialOutputEvent::Data(data) => {
                    emit_app
                        .state::<TerminalLogRuntime>()
                        .append(&emit_app, &emit_id, &data);
                    emit_app
                        .state::<TerminalOutputRing>()
                        .append(&emit_id, &data);
                    TerminalEventPayload {
                        session_id: emit_id.clone(),
                        kind: "data",
                        data: Some(data),
                        exit_status: None,
                    }
                }
                SerialOutputEvent::Closed => TerminalEventPayload {
                    session_id: emit_id.clone(),
                    kind: "closed",
                    data: None,
                    exit_status: None,
                },
            };
            let is_closed = payload.kind == "closed";
            let _ = emit_app.emit("terminal-output", payload);
            if is_closed {
                break;
            }
        }
    });

    OperationResult::success(summary)
}

#[tauri::command]
pub(crate) async fn write_serial_input(
    session_id: String,
    data: Vec<u8>,
    runtime: State<'_, NonSshRuntime>,
) -> Result<OperationResult<()>, ()> {
    let tx = runtime
        .serial_sessions
        .lock()
        .ok()
        .and_then(|map| map.get(&session_id).cloned());
    let Some(tx) = tx else {
        return Ok(OperationResult::failure(proto_error(
            "SESSION_NOT_FOUND",
            "errors.sessionNotFound",
            false,
        )));
    };
    Ok(if tx.send(SerialCommand::Write(data)).await.is_ok() {
        OperationResult::success(())
    } else {
        OperationResult::failure(proto_error(
            "SESSION_CLOSED",
            "errors.sessionNotConnected",
            false,
        ))
    })
}

#[tauri::command]
pub(crate) fn disconnect_serial_session(
    session_id: String,
    runtime: State<'_, NonSshRuntime>,
) -> OperationResult<()> {
    if let Ok(mut map) = runtime.serial_sessions.lock()
        && let Some(tx) = map.remove(&session_id)
    {
        let _ = tx.try_send(SerialCommand::Close);
    }
    OperationResult::success(())
}
