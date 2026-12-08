use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    io::SeekFrom,
    net::IpAddr,
    path::PathBuf,
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use crate::remote_ops::{
    DOCKER_LOGS_OUTPUT_BYTES, DOCKER_PROBE_OUTPUT_BYTES, DOCKER_SNAPSHOT_PROBE,
    OPS_PROBE_OUTPUT_BYTES, docker_action_command, docker_action_error, docker_logs_command,
    docker_probe_error, ops_probe_command, parse_docker_logs, parse_docker_snapshot,
    parse_ops_snapshot, posix_signal_flag,
};
use crate::transfer_resume::{
    ResumePlan, TransferRuntimeEvent, deterministic_local_staging_path,
    deterministic_remote_staging_path, evaluate_resume_plan, should_preserve_staging_on_error,
    source_identity_matches, system_time_to_ms, transfer_identity_changed_error,
    transfer_interrupted_error, transfer_size_mismatch_error,
};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use filex_contracts::{
    AppError, AuthenticationMethod, ConflictPolicy, ConnectionProfile, CreateLocalTunnelInput,
    DirectorySyncChangeKind, DirectorySyncEntryKind, DirectorySyncPreview,
    DirectorySyncPreviewEntry, DockerAvailability, DockerContainerAction, DockerLogsSnapshot,
    DockerSnapshot, FileChecksumComparison, HostKeyChallenge, HostTrustEvaluation, LinkTargetKind,
    MonitorState, NetworkEndpoint, NetworkInterface, NetworkPlatform, NetworkSnapshot, OpsCategory,
    OpsSnapshot, ProcessEntry, ProcessPlatform, ProcessSignal, ProcessSnapshot, ProcessSortBy,
    RemoteDirectoryListing, RemoteDirectoryUsage, RemoteFileEntry, RemotePermissionScope,
    RemotePermissionUpdateResult, RemoteState, RemoteTextPreview, RemoteTextSaveResult,
    ResolvedLinkTarget, RouteEntry, SafeSettings, SessionConnectionProgress, SessionKind,
    SessionState, SessionSummary, SystemMonitorSnapshot, TransferDirection, TransferResumeState,
    TransferTask, TunnelKind, TunnelState, TunnelSummary, capabilities_for_ssh,
};
use filex_core::{HostTrustService, SessionMachine, next_copy_candidate_name, parse_monitor_probe};
use filex_ssh::{
    ConnectedSshSession, ExecStreamEvent, PreparedPrivateKey, PresentedHostKey, ProbedSshHandle,
    ProxyConnectionSpec, RusshEngine, SftpDirectoryReader, SshError, TerminalInput, TerminalOutput,
    X11ForwardingRequest, connect_via_proxy,
};
use russh_sftp::protocol::{FileAttributes, OpenFlags};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeekExt, AsyncWrite, AsyncWriteExt, copy};
use tokio::sync::{Mutex as AsyncMutex, Notify};
use tokio::{io::copy_bidirectional, net::TcpListener};
use tokio_util::sync::CancellationToken;
use zeroize::Zeroizing;

const FILE_CHECKSUM_MAX_BYTES: u64 = 8 * 1024 * 1024 * 1024;
const FILE_CHECKSUM_BUFFER_BYTES: usize = 64 * 1024;
const FILE_CHECKSUM_TIMEOUT_SECONDS: u64 = 600;
const FILE_CHECKSUM_MAX_CONCURRENT: usize = 2;
const REMOTE_COPY_MAX_BYTES: u64 = 8 * 1024 * 1024 * 1024;
const REMOTE_COPY_TIMEOUT_SECONDS: u64 = 600;
const DIRECTORY_SYNC_MAX_ENTRIES: usize = 5_000;
const DIRECTORY_SYNC_MAX_DEPTH: usize = 16;
const DIRECTORY_SYNC_MAX_RESULTS: usize = 1_000;
const DIRECTORY_SYNC_TIMEOUT_SECONDS: u64 = 180;
const TUNNEL_MAX_CONNECTIONS: usize = 64;
const REMOTE_TREE_MAX_ENTRIES: usize = 5_000;
const REMOTE_TREE_MAX_DEPTH: usize = 16;
const EXTERNAL_EDIT_MAX_BYTES: u64 = 32 * 1024 * 1024;
const EXTERNAL_EDIT_SYNC_TIMEOUT_SECONDS: u64 = 60;
pub(crate) const REMOTE_DU_MAX_OUTPUT_BYTES: usize = 2 * 1024 * 1024;
pub(crate) const REMOTE_DU_TIMEOUT: Duration = Duration::from_secs(30);

pub struct SessionRuntime {
    engine: RwLock<RusshEngine>,
    terminal_anti_idle_seconds: Arc<AtomicU16>,
    machines: Mutex<HashMap<String, SessionMachine>>,
    presented_keys: Mutex<HashMap<String, PresentedHostKey>>,
    probed_handles: AsyncMutex<HashMap<String, ProbedSshHandle>>,
    routes: AsyncMutex<HashMap<String, SessionRouteProgress>>,
    connections: AsyncMutex<HashMap<String, RuntimeConnection>>,
    quick_profiles: Mutex<HashMap<String, ConnectionProfile>>,
    quick_secrets: Mutex<HashMap<String, Zeroizing<String>>>,
    transfer_controls: Mutex<HashMap<String, Arc<TransferControl>>>,
    tunnels: AsyncMutex<HashMap<String, TunnelRuntime>>,
    process_snapshots: Mutex<HashMap<String, CachedProcessSnapshot>>,
    checksum_cancellations: Mutex<HashMap<String, CancellationToken>>,
    sync_preview_cancellations: Mutex<HashMap<String, CancellationToken>>,
    directory_usage_cancellations: Mutex<HashMap<String, (u64, CancellationToken)>>,
    next_usage_id: AtomicU64,
    elevated_access: crate::elevated_access::ElevatedAccessManager,
}

struct RuntimeConnection {
    session: Arc<ConnectedSshSession>,
    terminal: Arc<AsyncMutex<TerminalInput>>,
    upstream_sessions: Vec<Arc<ConnectedSshSession>>,
    last_terminal_input_ms: Arc<AtomicU64>,
    has_unsubmitted_input: Arc<AtomicBool>,
    prompt_state: Arc<Mutex<TerminalPromptState>>,
    anti_idle_task: tokio::task::JoinHandle<()>,
}

impl Drop for RuntimeConnection {
    fn drop(&mut self) {
        self.anti_idle_task.abort();
    }
}

const TERMINAL_PROMPT_TAIL_LIMIT: usize = 512;
const TERMINAL_ESCAPE_OVERLAP_LIMIT: usize = 16;

#[derive(Default)]
struct TerminalPromptState {
    tail: Vec<u8>,
    escape_overlap: Vec<u8>,
    in_alternate_screen: bool,
}

impl TerminalPromptState {
    fn observe_output(&mut self, chunk: &[u8]) {
        if chunk.is_empty() {
            return;
        }
        let mut scan = Vec::with_capacity(self.escape_overlap.len() + chunk.len());
        scan.extend_from_slice(&self.escape_overlap);
        scan.extend_from_slice(chunk);
        self.update_alternate_screen(&scan);
        let overlap_start = scan.len().saturating_sub(TERMINAL_ESCAPE_OVERLAP_LIMIT);
        self.escape_overlap.clear();
        self.escape_overlap
            .extend_from_slice(&scan[overlap_start..]);

        if chunk.len() >= TERMINAL_PROMPT_TAIL_LIMIT {
            self.tail.clear();
            self.tail
                .extend_from_slice(&chunk[chunk.len() - TERMINAL_PROMPT_TAIL_LIMIT..]);
        } else {
            let overflow =
                (self.tail.len() + chunk.len()).saturating_sub(TERMINAL_PROMPT_TAIL_LIMIT);
            if overflow > 0 {
                self.tail.drain(..overflow);
            }
            self.tail.extend_from_slice(chunk);
        }
    }

    fn update_alternate_screen(&mut self, bytes: &[u8]) {
        const ENTER_SEQS: &[&[u8]] = &[b"\x1b[?1049h", b"\x1b[?1047h", b"\x1b[?47h"];
        const LEAVE_SEQS: &[&[u8]] = &[b"\x1b[?1049l", b"\x1b[?1047l", b"\x1b[?47l"];
        let mut index = 0;
        while index < bytes.len() {
            if bytes[index] == 0x1b {
                let rest = &bytes[index..];
                if let Some(seq) = ENTER_SEQS.iter().find(|seq| rest.starts_with(seq)) {
                    self.in_alternate_screen = true;
                    index += seq.len();
                    continue;
                }
                if let Some(seq) = LEAVE_SEQS.iter().find(|seq| rest.starts_with(seq)) {
                    self.in_alternate_screen = false;
                    index += seq.len();
                    continue;
                }
            }
            index += 1;
        }
    }

    fn is_at_shell_prompt(&self) -> bool {
        if self.in_alternate_screen || self.tail.is_empty() {
            return false;
        }
        let raw = String::from_utf8_lossy(&self.tail);
        let stripped = strip_terminal_escape_sequences(&raw);
        let after_newline = stripped.rsplit('\n').next().unwrap_or("");
        let visible_line = after_newline.rsplit('\r').next().unwrap_or("");
        let trimmed = visible_line.trim_end_matches([' ', '\t']);
        if trimmed.chars().count() < 2 {
            return false;
        }
        let lowered = trimmed.to_ascii_lowercase();
        if lowered.contains("--more--")
            || trimmed.ends_with(':')
            || trimmed.ends_with('?')
            || trimmed.ends_with(']')
        {
            return false;
        }
        trimmed.ends_with(['#', '$', '%', '❯', '➜', 'λ'])
    }
}

fn strip_terminal_escape_sequences(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            match chars.peek().copied() {
                Some('[') => {
                    chars.next();
                    for next in chars.by_ref() {
                        if ('@'..='~').contains(&next) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    while let Some(next) = chars.next() {
                        if next == '\x07' {
                            break;
                        }
                        if next == '\x1b' && matches!(chars.peek(), Some('\\')) {
                            chars.next();
                            break;
                        }
                    }
                }
                Some(_) => {
                    chars.next();
                }
                None => {}
            }
            continue;
        }
        if ch == '\r' || ch == '\n' || ch == '\t' || !ch.is_control() {
            out.push(ch);
        }
    }
    out
}

fn update_unsubmitted_input(mut has_unsubmitted: bool, bytes: &[u8]) -> bool {
    for &byte in bytes {
        match byte {
            b'\r' | b'\n' | 0x03 | 0x15 => has_unsubmitted = false,
            0x00 => {}
            _ => has_unsubmitted = true,
        }
    }
    has_unsubmitted
}

fn spawn_terminal_anti_idle_task(
    session: Arc<ConnectedSshSession>,
    terminal: Arc<AsyncMutex<TerminalInput>>,
    last_terminal_input_ms: Arc<AtomicU64>,
    has_unsubmitted_input: Arc<AtomicBool>,
    prompt_state: Arc<Mutex<TerminalPromptState>>,
    anti_idle_seconds: Arc<AtomicU16>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(10));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        ticker.tick().await;
        loop {
            ticker.tick().await;
            if session.is_closed() {
                break;
            }
            let interval_secs = anti_idle_seconds.load(Ordering::Relaxed);
            if interval_secs == 0 {
                continue;
            }
            let now_ms = crate::elevated_access::current_epoch_ms();
            let last_ms = last_terminal_input_ms.load(Ordering::Relaxed);
            if now_ms.saturating_sub(last_ms) < u64::from(interval_secs) * 1_000 {
                continue;
            }
            if has_unsubmitted_input.load(Ordering::Relaxed) {
                continue;
            }
            let at_prompt = prompt_state
                .lock()
                .ok()
                .is_some_and(|state| state.is_at_shell_prompt());
            if !at_prompt {
                continue;
            }
            let Ok(guard) = tokio::time::timeout(Duration::from_secs(2), terminal.lock()).await
            else {
                continue;
            };
            if has_unsubmitted_input.load(Ordering::Relaxed)
                || !prompt_state
                    .lock()
                    .ok()
                    .is_some_and(|state| state.is_at_shell_prompt())
            {
                continue;
            }
            if guard.write(vec![b'\r']).await.is_err() {
                break;
            }
            last_terminal_input_ms.store(
                crate::elevated_access::current_epoch_ms(),
                Ordering::Relaxed,
            );
        }
    })
}

pub(crate) struct ExternalEditCopy {
    pub path: PathBuf,
    pub revision: String,
    pub bytes: u64,
}

pub(crate) struct ExternalEditUpload {
    pub revision: String,
    pub bytes: u64,
    pub uploaded: bool,
}

pub struct McpUploadRequest<'a> {
    pub session_id: &'a str,
    pub local_path: &'a std::path::Path,
    pub remote_path: &'a str,
    pub overwrite: bool,
    pub max_bytes: u64,
    pub timeout: Duration,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpUploadResult {
    pub session_id: String,
    pub local_path: String,
    pub remote_path: String,
    pub bytes_uploaded: u64,
    pub overwritten: bool,
    pub duration_ms: u64,
}

#[derive(Clone)]
struct RemoteTreeEntry {
    path: String,
    is_directory: bool,
    is_regular: bool,
    is_symlink: bool,
}

struct SessionRouteProgress {
    profile_ids: Vec<String>,
    profile_snapshots: Vec<RouteProfileSnapshot>,
    current_hop_index: usize,
    upstream_sessions: Vec<Arc<ConnectedSshSession>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RouteProfileSnapshot {
    id: String,
    name: String,
    host: String,
    port: u16,
    username: String,
    authentication_method: AuthenticationMethod,
    identity_file: Option<String>,
    key_id: Option<String>,
    proxy_jump_profile_ids: Vec<String>,
    proxy_profile_id: Option<String>,
}

impl From<&ConnectionProfile> for RouteProfileSnapshot {
    fn from(profile: &ConnectionProfile) -> Self {
        Self {
            id: profile.id.clone(),
            name: profile.name.clone(),
            host: profile.host.clone(),
            port: profile.port,
            username: profile.username.clone(),
            authentication_method: profile.authentication_method.clone(),
            identity_file: profile.identity_file.clone(),
            key_id: profile.key_id.clone(),
            proxy_jump_profile_ids: profile.proxy_jump_profile_ids.clone(),
            proxy_profile_id: profile.proxy_profile_id.clone(),
        }
    }
}

impl RouteProfileSnapshot {
    fn matches(&self, profile: &ConnectionProfile) -> bool {
        self == &Self::from(profile)
    }
}

enum RouteAuthentication<'a> {
    Password(&'a str),
    PrivateKey(Option<&'a str>),
    Agent,
}

struct TunnelRuntime {
    summary: Arc<Mutex<TunnelSummary>>,
    cancellation: CancellationToken,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TransferExecutionState {
    Running,
    Paused,
    Committing,
    Interrupted,
    Cancelled,
    Finished,
}

pub(crate) struct TransferControl {
    session_id: String,
    destination_session_id: Option<String>,
    state: Mutex<TransferExecutionState>,
    changed: Notify,
    pub(crate) cancellation: CancellationToken,
    pub(crate) bytes_transferred: AtomicU64,
}

#[derive(Clone)]
pub struct CopyOperationControl {
    state: Arc<Mutex<CopyExecutionState>>,
    cancellation: CancellationToken,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CopyExecutionState {
    Running,
    Cancelled,
    Committing,
    Finished,
}

impl CopyOperationControl {
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(CopyExecutionState::Running)),
            cancellation: CancellationToken::new(),
        }
    }

    pub fn cancel(&self) -> Result<(), AppError> {
        let mut state = self.state.lock().map_err(|_| session_lock_error())?;
        match *state {
            CopyExecutionState::Running => {
                *state = CopyExecutionState::Cancelled;
                self.cancellation.cancel();
                Ok(())
            }
            CopyExecutionState::Cancelled => Ok(()),
            CopyExecutionState::Committing | CopyExecutionState::Finished => {
                Err(copy_commit_in_progress_error())
            }
        }
    }

    pub fn check_cancelled(&self) -> Result<(), AppError> {
        if self.cancellation.is_cancelled() {
            Err(transfer_cancelled_error())
        } else {
            Ok(())
        }
    }

    pub fn cancellation_token(&self) -> &CancellationToken {
        &self.cancellation
    }

    pub fn begin_commit(&self) -> Result<(), AppError> {
        let mut state = self.state.lock().map_err(|_| session_lock_error())?;
        match *state {
            CopyExecutionState::Running => {
                *state = CopyExecutionState::Committing;
                Ok(())
            }
            CopyExecutionState::Cancelled => Err(transfer_cancelled_error()),
            CopyExecutionState::Committing | CopyExecutionState::Finished => {
                Err(transfer_control_transition_error())
            }
        }
    }

    pub fn finish(&self) {
        if let Ok(mut state) = self.state.lock()
            && *state != CopyExecutionState::Cancelled
        {
            *state = CopyExecutionState::Finished;
        }
    }
}

impl TransferControl {
    fn new(session_id: String, destination_session_id: Option<String>) -> Self {
        Self {
            session_id,
            destination_session_id,
            state: Mutex::new(TransferExecutionState::Running),
            changed: Notify::new(),
            cancellation: CancellationToken::new(),
            bytes_transferred: AtomicU64::new(0),
        }
    }

    fn matches_sessions(&self, session_id: &str, destination_session_id: Option<&str>) -> bool {
        self.session_id == session_id
            && self.destination_session_id.as_deref() == destination_session_id
    }

    fn involves_session(&self, session_id: &str) -> bool {
        self.session_id == session_id || self.destination_session_id.as_deref() == Some(session_id)
    }

    fn pause(&self) -> Result<(), AppError> {
        let mut state = self.state.lock().map_err(|_| session_lock_error())?;
        match *state {
            TransferExecutionState::Running => {
                *state = TransferExecutionState::Paused;
                Ok(())
            }
            TransferExecutionState::Paused => Ok(()),
            TransferExecutionState::Committing
            | TransferExecutionState::Interrupted
            | TransferExecutionState::Cancelled
            | TransferExecutionState::Finished => Err(transfer_control_transition_error()),
        }
    }

    fn resume(&self) -> Result<(), AppError> {
        let mut state = self.state.lock().map_err(|_| session_lock_error())?;
        if *state != TransferExecutionState::Paused {
            return Err(transfer_control_transition_error());
        }
        *state = TransferExecutionState::Running;
        self.changed.notify_one();
        Ok(())
    }

    fn cancel(&self) -> Result<(), AppError> {
        let mut state = self.state.lock().map_err(|_| session_lock_error())?;
        match *state {
            TransferExecutionState::Running
            | TransferExecutionState::Paused
            | TransferExecutionState::Interrupted => {
                *state = TransferExecutionState::Cancelled;
                self.cancellation.cancel();
                self.changed.notify_one();
                Ok(())
            }
            TransferExecutionState::Cancelled => Ok(()),
            TransferExecutionState::Committing | TransferExecutionState::Finished => {
                Err(transfer_control_transition_error())
            }
        }
    }

    fn interrupt(&self) -> Result<(), AppError> {
        let mut state = self.state.lock().map_err(|_| session_lock_error())?;
        match *state {
            TransferExecutionState::Running | TransferExecutionState::Paused => {
                *state = TransferExecutionState::Interrupted;
                self.cancellation.cancel();
                self.changed.notify_one();
                Ok(())
            }
            TransferExecutionState::Interrupted
            | TransferExecutionState::Cancelled
            | TransferExecutionState::Finished => Ok(()),
            TransferExecutionState::Committing => Err(transfer_control_transition_error()),
        }
    }

    pub(crate) fn cancellation_error(&self) -> AppError {
        if let Ok(state) = self.state.lock()
            && *state == TransferExecutionState::Interrupted
        {
            return transfer_interrupted_error();
        }
        transfer_cancelled_error()
    }

    pub(crate) async fn wait_until_running(&self) -> Result<(), AppError> {
        loop {
            let notified = self.changed.notified();
            let wait_for_resume = {
                let state = self.state.lock().map_err(|_| session_lock_error())?;
                match *state {
                    TransferExecutionState::Running => return Ok(()),
                    TransferExecutionState::Paused => true,
                    TransferExecutionState::Interrupted => return Err(transfer_interrupted_error()),
                    TransferExecutionState::Cancelled => return Err(transfer_cancelled_error()),
                    TransferExecutionState::Committing | TransferExecutionState::Finished => {
                        return Err(transfer_control_transition_error());
                    }
                }
            };
            if wait_for_resume {
                notified.await;
            }
        }
    }

    pub(crate) async fn begin_commit(&self) -> Result<(), AppError> {
        loop {
            let notified = self.changed.notified();
            let wait_for_resume = {
                let mut state = self.state.lock().map_err(|_| session_lock_error())?;
                match *state {
                    TransferExecutionState::Running => {
                        *state = TransferExecutionState::Committing;
                        return Ok(());
                    }
                    TransferExecutionState::Paused => true,
                    TransferExecutionState::Interrupted => return Err(transfer_interrupted_error()),
                    TransferExecutionState::Cancelled => return Err(transfer_cancelled_error()),
                    TransferExecutionState::Committing | TransferExecutionState::Finished => {
                        return Err(transfer_control_transition_error());
                    }
                }
            };
            if wait_for_resume {
                notified.await;
            }
        }
    }

    pub(crate) fn end_commit(&self) -> Result<(), AppError> {
        let mut state = self.state.lock().map_err(|_| session_lock_error())?;
        if *state != TransferExecutionState::Committing {
            return Err(transfer_control_transition_error());
        }
        *state = TransferExecutionState::Running;
        self.changed.notify_one();
        Ok(())
    }

    fn finish(&self) -> Result<(), AppError> {
        let mut state = self.state.lock().map_err(|_| session_lock_error())?;
        if !matches!(
            *state,
            TransferExecutionState::Cancelled | TransferExecutionState::Interrupted
        ) {
            *state = TransferExecutionState::Finished;
        }
        self.changed.notify_one();
        Ok(())
    }

    fn is_terminal(&self) -> Result<bool, AppError> {
        let state = self.state.lock().map_err(|_| session_lock_error())?;
        Ok(matches!(
            *state,
            TransferExecutionState::Interrupted
                | TransferExecutionState::Cancelled
                | TransferExecutionState::Finished
        ))
    }

    pub(crate) fn set_bytes_transferred(&self, bytes: u64) {
        self.bytes_transferred.store(bytes, Ordering::Release);
    }

    pub(crate) fn bytes_transferred(&self) -> u64 {
        self.bytes_transferred.load(Ordering::Acquire)
    }
}

struct CachedProcessSnapshot {
    id: String,
    platform: ProcessPlatform,
    collected_at_ms: u64,
    identities: HashMap<u32, ProcessIdentity>,
}

struct LocalTransferEntry {
    source_path: PathBuf,
    relative_path: String,
    is_directory: bool,
    size: u64,
}

pub(crate) struct RemoteTransferEntry {
    pub(crate) remote_path: String,
    pub(crate) relative_path: String,
    pub(crate) is_directory: bool,
    pub(crate) size: Option<u64>,
    pub(crate) permissions: Option<u32>,
}

struct ParsedProcesses {
    processes: Vec<ProcessEntry>,
    identities: HashMap<u32, ProcessIdentity>,
    truncated: bool,
}

#[derive(Clone)]
struct DirectorySyncNode {
    kind: DirectorySyncEntryKind,
    size: Option<u64>,
    modified_at_ms: Option<u64>,
}

#[derive(Clone)]
enum ProcessIdentity {
    Posix {
        start_marker_hex: String,
        name_marker_hex: String,
    },
    Windows {
        start_time_ticks: u64,
    },
}

impl Default for SessionRuntime {
    fn default() -> Self {
        Self {
            engine: RwLock::new(RusshEngine::default()),
            terminal_anti_idle_seconds: Arc::new(AtomicU16::new(180)),
            machines: Mutex::new(HashMap::new()),
            presented_keys: Mutex::new(HashMap::new()),
            probed_handles: AsyncMutex::new(HashMap::new()),
            routes: AsyncMutex::new(HashMap::new()),
            connections: AsyncMutex::new(HashMap::new()),
            quick_profiles: Mutex::new(HashMap::new()),
            quick_secrets: Mutex::new(HashMap::new()),
            transfer_controls: Mutex::new(HashMap::new()),
            tunnels: AsyncMutex::new(HashMap::new()),
            process_snapshots: Mutex::new(HashMap::new()),
            checksum_cancellations: Mutex::new(HashMap::new()),
            sync_preview_cancellations: Mutex::new(HashMap::new()),
            directory_usage_cancellations: Mutex::new(HashMap::new()),
            next_usage_id: AtomicU64::new(1),
            elevated_access: crate::elevated_access::ElevatedAccessManager::default(),
        }
    }
}

impl SessionRuntime {
    pub fn elevated_access(&self) -> &crate::elevated_access::ElevatedAccessManager {
        &self.elevated_access
    }

    fn cancel_directory_usage(&self, session_id: &str) {
        if let Ok(mut pending) = self.directory_usage_cancellations.lock()
            && let Some((_, token)) = pending.remove(session_id)
        {
            token.cancel();
        }
    }

    fn cancel_all_directory_usage(&self) {
        if let Ok(mut pending) = self.directory_usage_cancellations.lock() {
            for (_, (_, token)) in pending.drain() {
                token.cancel();
            }
        }
    }

    pub(crate) async fn connected_ssh_target(
        &self,
        session_id: &str,
    ) -> Result<(SessionSummary, Arc<ConnectedSshSession>), AppError> {
        let summary = self.summary(session_id)?;
        let session = self.session_handle(session_id).await?;
        Ok((summary, session))
    }

    fn decorate_summary(&self, mut summary: SessionSummary) -> SessionSummary {
        if summary.session_kind == SessionKind::Ssh {
            let elevated = self
                .elevated_access
                .is_active(&summary, crate::elevated_access::current_epoch_ms());
            summary.capabilities = capabilities_for_ssh(elevated);
        }
        summary
    }

    async fn session_handle(&self, session_id: &str) -> Result<Arc<ConnectedSshSession>, AppError> {
        let connections = self.connections.lock().await;
        connections
            .get(session_id)
            .map(|connection| connection.session.clone())
            .ok_or_else(session_not_found_error)
    }

    pub(crate) async fn open_direct_tcpip_for_session(
        &self,
        session_id: &str,
        target_host: &str,
        target_port: u16,
    ) -> Result<impl tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static, AppError>
    {
        let session = self.session_handle(session_id).await?;
        session
            .open_direct_tcpip(target_host, u32::from(target_port), "127.0.0.1", 0)
            .await
            .map_err(|error| ssh_error(&error))
    }

    pub(crate) async fn find_connected_session_id_for_profile(
        &self,
        profile_id: &str,
    ) -> Option<String> {
        let machines = self.machines.lock().ok()?;
        machines.values().find_map(|machine| {
            let summary = machine.summary();
            (summary.profile_id == profile_id && summary.state == SessionState::Connected)
                .then_some(summary.id)
        })
    }

    pub fn configure_ssh(
        &self,
        connect_timeout_seconds: u16,
        keepalive_seconds: u16,
    ) -> Result<(), AppError> {
        let keepalive =
            (keepalive_seconds > 0).then(|| Duration::from_secs(u64::from(keepalive_seconds)));
        *self.engine.write().map_err(|_| session_lock_error())? = RusshEngine::with_options(
            Duration::from_secs(u64::from(connect_timeout_seconds)),
            keepalive,
        );
        Ok(())
    }

    pub fn configure_from_settings(&self, settings: &SafeSettings) -> Result<(), AppError> {
        self.terminal_anti_idle_seconds
            .store(settings.terminal_anti_idle_seconds, Ordering::Relaxed);
        self.configure_ssh(
            settings.connection_timeout_seconds,
            settings.keepalive_seconds,
        )
    }

    fn build_runtime_connection(
        &self,
        session: Arc<ConnectedSshSession>,
        terminal: TerminalInput,
        upstream_sessions: Vec<Arc<ConnectedSshSession>>,
    ) -> RuntimeConnection {
        let terminal = Arc::new(AsyncMutex::new(terminal));
        let last_terminal_input_ms =
            Arc::new(AtomicU64::new(crate::elevated_access::current_epoch_ms()));
        let has_unsubmitted_input = Arc::new(AtomicBool::new(false));
        let prompt_state = Arc::new(Mutex::new(TerminalPromptState::default()));
        let anti_idle_task = spawn_terminal_anti_idle_task(
            session.clone(),
            terminal.clone(),
            last_terminal_input_ms.clone(),
            has_unsubmitted_input.clone(),
            prompt_state.clone(),
            self.terminal_anti_idle_seconds.clone(),
        );
        RuntimeConnection {
            session,
            terminal,
            upstream_sessions,
            last_terminal_input_ms,
            has_unsubmitted_input,
            prompt_state,
            anti_idle_task,
        }
    }

    pub async fn observe_terminal_output(&self, session_id: &str, chunk: &[u8]) {
        let prompt_state = {
            let connections = self.connections.lock().await;
            connections
                .get(session_id)
                .map(|connection| connection.prompt_state.clone())
        };
        if let Some(prompt_state) = prompt_state
            && let Ok(mut state) = prompt_state.lock()
        {
            state.observe_output(chunk);
        }
    }

    pub fn validate_profile_support(profile: &ConnectionProfile) -> Result<(), AppError> {
        if profile.authentication_method == AuthenticationMethod::PrivateKey
            && profile
                .identity_file
                .as_deref()
                .is_none_or(|path| path.trim().is_empty())
            && profile
                .key_id
                .as_deref()
                .is_none_or(|id| id.trim().is_empty())
        {
            return Err(private_key_path_required_error());
        }
        if profile.proxy_jump_profile_ids.len() > 4 {
            return Err(proxy_jump_too_many_hops_error());
        }
        let mut seen = HashSet::with_capacity(profile.proxy_jump_profile_ids.len());
        if profile.proxy_jump_profile_ids.iter().any(|profile_id| {
            profile_id.trim().is_empty()
                || profile_id.trim() != profile_id
                || profile_id == &profile.id
                || !seen.insert(profile_id.as_str())
        }) {
            return Err(proxy_jump_route_error());
        }
        if profile
            .proxy_jump
            .as_deref()
            .is_some_and(|proxy_jump| !proxy_jump.trim().is_empty())
            && profile.proxy_jump_profile_ids.is_empty()
        {
            return Err(proxy_jump_mapping_required_error());
        }
        if profile
            .proxy_profile_id
            .as_deref()
            .is_some_and(|id| !id.trim().is_empty())
            && (!profile.proxy_jump_profile_ids.is_empty()
                || profile
                    .proxy_jump
                    .as_deref()
                    .is_some_and(|proxy_jump| !proxy_jump.trim().is_empty()))
        {
            return Err(proxy_jump_route_error());
        }
        Ok(())
    }

    #[allow(dead_code)]
    fn validate_direct_profile_support(profile: &ConnectionProfile) -> Result<(), AppError> {
        Self::validate_profile_support(profile)?;
        if !profile.proxy_jump_profile_ids.is_empty() {
            return Err(proxy_jump_route_error());
        }
        Ok(())
    }

    #[allow(dead_code)]
    pub async fn probe(
        &self,
        profile: &ConnectionProfile,
        trust_service: &HostTrustService,
    ) -> Result<HostKeyChallenge, AppError> {
        Self::validate_direct_profile_support(profile)?;
        let mut machine = SessionMachine::new(profile);
        machine.start_attempt()?;
        machine.transition(SessionState::Connecting)?;
        machine.transition(SessionState::VerifyingHost)?;
        let session_id = machine.summary().id;
        self.machines
            .lock()
            .map_err(|_| session_lock_error())?
            .insert(session_id.clone(), machine);

        let engine = self
            .engine
            .read()
            .map_err(|_| session_lock_error())?
            .clone();
        let presented = match engine.probe_host_key(&profile.host, profile.port).await {
            Ok(presented) => presented,
            Err(error) => {
                self.fail(&session_id, ssh_error(&error))?;
                return Err(ssh_error(&error));
            }
        };
        let trust = trust_service.evaluate(
            &profile.host,
            profile.port,
            &presented.algorithm,
            &presented.fingerprint_sha256,
        )?;
        self.presented_keys
            .lock()
            .map_err(|_| session_lock_error())?
            .insert(session_id.clone(), presented.clone());
        let next = if trust == HostTrustEvaluation::Trusted {
            SessionState::ReadyToAuthenticate
        } else {
            SessionState::TrustRequired
        };
        let session = self.transition(&session_id, next)?;
        Ok(HostKeyChallenge {
            session,
            profile_id: profile.id.clone(),
            profile_name: profile.name.clone(),
            host: profile.host.clone(),
            port: profile.port,
            hop_index: 0,
            hop_count: 1,
            algorithm: presented.algorithm,
            fingerprint_sha256: presented.fingerprint_sha256,
            trust,
        })
    }

    #[allow(dead_code)]
    pub async fn reprobe(
        &self,
        session_id: &str,
        profile: &ConnectionProfile,
        trust_service: &HostTrustService,
    ) -> Result<HostKeyChallenge, AppError> {
        Self::validate_direct_profile_support(profile)?;
        {
            let mut machines = self.machines.lock().map_err(|_| session_lock_error())?;
            let machine = machines
                .get_mut(session_id)
                .ok_or_else(session_not_found_error)?;
            if machine.summary().profile_id != profile.id {
                return Err(session_not_found_error());
            }
            machine.start_attempt()?;
            machine.transition(SessionState::Connecting)?;
            machine.transition(SessionState::VerifyingHost)?;
        }
        let engine = self
            .engine
            .read()
            .map_err(|_| session_lock_error())?
            .clone();
        let presented = match engine.probe_host_key(&profile.host, profile.port).await {
            Ok(presented) => presented,
            Err(error) => {
                let app_error = ssh_error(&error);
                self.fail(session_id, app_error.clone())?;
                return Err(app_error);
            }
        };
        let trust = trust_service.evaluate(
            &profile.host,
            profile.port,
            &presented.algorithm,
            &presented.fingerprint_sha256,
        )?;
        self.presented_keys
            .lock()
            .map_err(|_| session_lock_error())?
            .insert(session_id.to_owned(), presented.clone());
        let next = if trust == HostTrustEvaluation::Trusted {
            SessionState::ReadyToAuthenticate
        } else {
            SessionState::TrustRequired
        };
        let session = self.transition(session_id, next)?;
        Ok(HostKeyChallenge {
            session,
            profile_id: profile.id.clone(),
            profile_name: profile.name.clone(),
            host: profile.host.clone(),
            port: profile.port,
            hop_index: 0,
            hop_count: 1,
            algorithm: presented.algorithm,
            fingerprint_sha256: presented.fingerprint_sha256,
            trust,
        })
    }

    #[allow(dead_code)]
    pub async fn connect_password(
        &self,
        session_id: &str,
        profile: &ConnectionProfile,
        password: &str,
        trust_service: &HostTrustService,
    ) -> Result<(SessionSummary, TerminalOutput), AppError> {
        Self::validate_direct_profile_support(profile)?;
        if profile.authentication_method != AuthenticationMethod::Password {
            return Err(authentication_method_mismatch_error());
        }
        let presented = self
            .presented_keys
            .lock()
            .map_err(|_| session_lock_error())?
            .get(session_id)
            .cloned()
            .ok_or_else(session_not_found_error)?;
        let evaluation = trust_service.evaluate(
            &profile.host,
            profile.port,
            &presented.algorithm,
            &presented.fingerprint_sha256,
        )?;
        if evaluation != HostTrustEvaluation::Trusted {
            return Err(host_key_untrusted_error(evaluation));
        }

        {
            let mut machines = self.machines.lock().map_err(|_| session_lock_error())?;
            let machine = machines
                .get_mut(session_id)
                .ok_or_else(session_not_found_error)?;
            if machine.summary().profile_id != profile.id {
                return Err(session_not_found_error());
            }
            if machine.summary().state == SessionState::TrustRequired {
                machine.transition(SessionState::ReadyToAuthenticate)?;
            }
            machine.transition(SessionState::Authenticating)?;
        }

        let engine = self
            .engine
            .read()
            .map_err(|_| session_lock_error())?
            .clone();
        let connected = match engine
            .connect_password(
                &profile.host,
                profile.port,
                &profile.username,
                password,
                presented,
            )
            .await
        {
            Ok(connected) => connected,
            Err(error) => {
                let app_error = ssh_error(&error);
                self.fail(session_id, app_error.clone())?;
                return Err(app_error);
            }
        };
        let (terminal, output) = match connected
            .open_terminal_with_x11(120, 32, x11_request_for_profile(profile))
            .await
        {
            Ok(terminal) => terminal,
            Err(error) => {
                let app_error = ssh_error(&error);
                self.fail(session_id, app_error.clone())?;
                return Err(app_error);
            }
        };
        self.connections.lock().await.insert(
            session_id.to_owned(),
            self.build_runtime_connection(Arc::new(connected), terminal, Vec::new()),
        );
        let summary = self.transition(session_id, SessionState::Connected)?;
        Ok((summary, output))
    }

    #[allow(dead_code)]
    pub async fn connect_private_key(
        &self,
        session_id: &str,
        profile: &ConnectionProfile,
        passphrase: Option<&str>,
        trust_service: &HostTrustService,
    ) -> Result<(SessionSummary, TerminalOutput), AppError> {
        Self::validate_direct_profile_support(profile)?;
        if profile.authentication_method != AuthenticationMethod::PrivateKey {
            return Err(authentication_method_mismatch_error());
        }
        let identity_file = profile
            .identity_file
            .as_deref()
            .filter(|path| !path.trim().is_empty())
            .ok_or_else(private_key_path_required_error)?;
        let presented = self
            .presented_keys
            .lock()
            .map_err(|_| session_lock_error())?
            .get(session_id)
            .cloned()
            .ok_or_else(session_not_found_error)?;
        let evaluation = trust_service.evaluate(
            &profile.host,
            profile.port,
            &presented.algorithm,
            &presented.fingerprint_sha256,
        )?;
        if evaluation != HostTrustEvaluation::Trusted {
            return Err(host_key_untrusted_error(evaluation));
        }
        let engine = self
            .engine
            .read()
            .map_err(|_| session_lock_error())?
            .clone();
        let key: PreparedPrivateKey = engine
            .load_private_key(identity_file, passphrase)
            .await
            .map_err(|error| ssh_error(&error))?;

        {
            let mut machines = self.machines.lock().map_err(|_| session_lock_error())?;
            let machine = machines
                .get_mut(session_id)
                .ok_or_else(session_not_found_error)?;
            if machine.summary().profile_id != profile.id {
                return Err(session_not_found_error());
            }
            if machine.summary().state == SessionState::TrustRequired {
                machine.transition(SessionState::ReadyToAuthenticate)?;
            }
            machine.transition(SessionState::Authenticating)?;
        }

        let connected = match engine
            .connect_private_key(
                &profile.host,
                profile.port,
                &profile.username,
                key,
                presented,
            )
            .await
        {
            Ok(connected) => connected,
            Err(error) => {
                let app_error = ssh_error(&error);
                self.fail(session_id, app_error.clone())?;
                return Err(app_error);
            }
        };
        let (terminal, output) = match connected
            .open_terminal_with_x11(120, 32, x11_request_for_profile(profile))
            .await
        {
            Ok(terminal) => terminal,
            Err(error) => {
                let app_error = ssh_error(&error);
                self.fail(session_id, app_error.clone())?;
                return Err(app_error);
            }
        };
        self.connections.lock().await.insert(
            session_id.to_owned(),
            self.build_runtime_connection(Arc::new(connected), terminal, Vec::new()),
        );
        let summary = self.transition(session_id, SessionState::Connected)?;
        Ok((summary, output))
    }

    #[allow(dead_code)]
    pub async fn connect_agent(
        &self,
        session_id: &str,
        profile: &ConnectionProfile,
        trust_service: &HostTrustService,
    ) -> Result<(SessionSummary, TerminalOutput), AppError> {
        Self::validate_direct_profile_support(profile)?;
        if profile.authentication_method != AuthenticationMethod::Agent {
            return Err(authentication_method_mismatch_error());
        }
        let presented = self
            .presented_keys
            .lock()
            .map_err(|_| session_lock_error())?
            .get(session_id)
            .cloned()
            .ok_or_else(session_not_found_error)?;
        let evaluation = trust_service.evaluate(
            &profile.host,
            profile.port,
            &presented.algorithm,
            &presented.fingerprint_sha256,
        )?;
        if evaluation != HostTrustEvaluation::Trusted {
            return Err(host_key_untrusted_error(evaluation));
        }

        {
            let mut machines = self.machines.lock().map_err(|_| session_lock_error())?;
            let machine = machines
                .get_mut(session_id)
                .ok_or_else(session_not_found_error)?;
            if machine.summary().profile_id != profile.id {
                return Err(session_not_found_error());
            }
            if machine.summary().state == SessionState::TrustRequired {
                machine.transition(SessionState::ReadyToAuthenticate)?;
            }
            machine.transition(SessionState::Authenticating)?;
        }

        let engine = self
            .engine
            .read()
            .map_err(|_| session_lock_error())?
            .clone();
        let connected = match engine
            .connect_agent(&profile.host, profile.port, &profile.username, presented)
            .await
        {
            Ok(connected) => connected,
            Err(error) => {
                let app_error = ssh_error(&error);
                self.fail(session_id, app_error.clone())?;
                return Err(app_error);
            }
        };
        let (terminal, output) = match connected
            .open_terminal_with_x11(120, 32, x11_request_for_profile(profile))
            .await
        {
            Ok(terminal) => terminal,
            Err(error) => {
                let app_error = ssh_error(&error);
                self.fail(session_id, app_error.clone())?;
                return Err(app_error);
            }
        };
        self.connections.lock().await.insert(
            session_id.to_owned(),
            self.build_runtime_connection(Arc::new(connected), terminal, Vec::new()),
        );
        let summary = self.transition(session_id, SessionState::Connected)?;
        Ok((summary, output))
    }

    pub async fn probe_route(
        &self,
        profile: &ConnectionProfile,
        route_profiles: &[ConnectionProfile],
        hop0_proxy: Option<&ProxyConnectionSpec>,
        trust_service: &HostTrustService,
    ) -> Result<HostKeyChallenge, AppError> {
        validate_route_profiles(profile, route_profiles)?;
        let mut machine = SessionMachine::new(profile);
        machine.start_attempt()?;
        machine.transition(SessionState::Connecting)?;
        let session_id = machine.summary().id;
        self.machines
            .lock()
            .map_err(|_| session_lock_error())?
            .insert(session_id.clone(), machine);
        self.routes.lock().await.insert(
            session_id.clone(),
            SessionRouteProgress {
                profile_ids: route_profiles
                    .iter()
                    .map(|route_profile| route_profile.id.clone())
                    .collect(),
                profile_snapshots: route_profiles
                    .iter()
                    .map(RouteProfileSnapshot::from)
                    .collect(),
                current_hop_index: 0,
                upstream_sessions: Vec::new(),
            },
        );
        if let Ok(mut presented) = self.presented_keys.lock() {
            presented.remove(&session_id);
        }
        self.transition(&session_id, SessionState::VerifyingHost)?;
        match self
            .probe_current_route_hop(&session_id, route_profiles, hop0_proxy, trust_service)
            .await
        {
            Ok(challenge) => Ok(challenge),
            Err(error) => {
                self.abort_route(&session_id).await;
                self.fail(&session_id, error.clone())?;
                self.machines
                    .lock()
                    .map_err(|_| session_lock_error())?
                    .remove(&session_id);
                Err(error)
            }
        }
    }

    pub async fn probe_external_route(
        &self,
        profile: &ConnectionProfile,
        trust_service: &HostTrustService,
    ) -> Result<HostKeyChallenge, AppError> {
        let route_profiles = std::slice::from_ref(profile);
        validate_route_profiles(profile, route_profiles)?;
        let mut machine = SessionMachine::new(profile);
        machine.start_attempt()?;
        machine.transition(SessionState::Connecting)?;
        let session_id = machine.summary().id;
        self.machines
            .lock()
            .map_err(|_| session_lock_error())?
            .insert(session_id.clone(), machine);
        self.routes.lock().await.insert(
            session_id.clone(),
            SessionRouteProgress {
                profile_ids: vec![profile.id.clone()],
                profile_snapshots: vec![RouteProfileSnapshot::from(profile)],
                current_hop_index: 0,
                upstream_sessions: Vec::new(),
            },
        );
        if let Ok(mut presented) = self.presented_keys.lock() {
            presented.remove(&session_id);
        }
        self.transition(&session_id, SessionState::VerifyingHost)?;
        let engine = self
            .engine
            .read()
            .map_err(|_| session_lock_error())?
            .clone();
        let probed = match engine
            .probe_host_key_keepalive(&profile.host, profile.port)
            .await
        {
            Ok(probed) => probed,
            Err(error) => {
                let app_error = ssh_error(&error);
                self.abort_route(&session_id).await;
                self.fail(&session_id, app_error.clone())?;
                self.machines
                    .lock()
                    .map_err(|_| session_lock_error())?
                    .remove(&session_id);
                return Err(app_error);
            }
        };
        let presented = probed.presented_host_key().clone();
        let trust = match trust_service.evaluate(
            &profile.host,
            profile.port,
            &presented.algorithm,
            &presented.fingerprint_sha256,
        ) {
            Ok(trust) => trust,
            Err(error) => {
                probed.disconnect().await;
                self.abort_route(&session_id).await;
                self.fail(&session_id, error.clone())?;
                self.machines
                    .lock()
                    .map_err(|_| session_lock_error())?
                    .remove(&session_id);
                return Err(error);
            }
        };
        let session = {
            self.presented_keys
                .lock()
                .map_err(|_| session_lock_error())?
                .insert(session_id.clone(), presented.clone());
            self.probed_handles
                .lock()
                .await
                .insert(session_id.clone(), probed);
            let next = if trust == HostTrustEvaluation::Trusted {
                SessionState::ReadyToAuthenticate
            } else {
                SessionState::TrustRequired
            };
            self.transition(&session_id, next)?
        };
        Ok(HostKeyChallenge {
            session,
            profile_id: profile.id.clone(),
            profile_name: profile.name.clone(),
            host: profile.host.clone(),
            port: profile.port,
            hop_index: 0,
            hop_count: 1,
            algorithm: presented.algorithm,
            fingerprint_sha256: presented.fingerprint_sha256,
            trust,
        })
    }

    pub async fn reprobe_route(
        &self,
        session_id: &str,
        profile: &ConnectionProfile,
        route_profiles: &[ConnectionProfile],
        hop0_proxy: Option<&ProxyConnectionSpec>,
        trust_service: &HostTrustService,
    ) -> Result<HostKeyChallenge, AppError> {
        self.abort_route(session_id).await;
        validate_route_profiles(profile, route_profiles)?;
        {
            let mut machines = self.machines.lock().map_err(|_| session_lock_error())?;
            let machine = machines
                .get_mut(session_id)
                .ok_or_else(session_not_found_error)?;
            if machine.summary().profile_id != profile.id {
                return Err(session_not_found_error());
            }
            machine.start_attempt()?;
            machine.transition(SessionState::Connecting)?;
        }
        self.routes.lock().await.insert(
            session_id.to_owned(),
            SessionRouteProgress {
                profile_ids: route_profiles
                    .iter()
                    .map(|route_profile| route_profile.id.clone())
                    .collect(),
                profile_snapshots: route_profiles
                    .iter()
                    .map(RouteProfileSnapshot::from)
                    .collect(),
                current_hop_index: 0,
                upstream_sessions: Vec::new(),
            },
        );
        self.transition(session_id, SessionState::VerifyingHost)?;
        match self
            .probe_current_route_hop(session_id, route_profiles, hop0_proxy, trust_service)
            .await
        {
            Ok(challenge) => Ok(challenge),
            Err(error) => {
                self.abort_route(session_id).await;
                self.fail(session_id, error.clone())?;
                Err(error)
            }
        }
    }

    pub async fn current_route_profile_id(&self, session_id: &str) -> Result<String, AppError> {
        let routes = self.routes.lock().await;
        let route = routes.get(session_id).ok_or_else(session_not_found_error)?;
        route
            .profile_ids
            .get(route.current_hop_index)
            .cloned()
            .ok_or_else(session_not_found_error)
    }

    pub async fn ensure_current_route_trusted(
        &self,
        session_id: &str,
        route_profiles: &[ConnectionProfile],
        trust_service: &HostTrustService,
    ) -> Result<(), AppError> {
        let destination = route_profiles.last().ok_or_else(proxy_jump_route_error)?;
        if let Err(error) = validate_route_profiles(destination, route_profiles) {
            self.abort_route(session_id).await;
            self.fail(session_id, error.clone())?;
            return Err(error);
        }
        if self.summary(session_id)?.profile_id != destination.id {
            return Err(session_not_found_error());
        }
        let (profile, route_changed) = {
            let routes = self.routes.lock().await;
            let route = routes.get(session_id).ok_or_else(session_not_found_error)?;
            if !route_matches_profiles(route, route_profiles) {
                (None, true)
            } else {
                (route_profiles.get(route.current_hop_index).cloned(), false)
            }
        };
        if route_changed {
            let error = proxy_jump_route_changed_error();
            self.abort_route(session_id).await;
            self.fail(session_id, error.clone())?;
            return Err(error);
        }
        let Some(profile) = profile else {
            return Err(session_not_found_error());
        };
        let presented = self
            .presented_keys
            .lock()
            .map_err(|_| session_lock_error())?
            .get(session_id)
            .cloned()
            .ok_or_else(session_not_found_error)?;
        let evaluation = trust_service.evaluate(
            &profile.host,
            profile.port,
            &presented.algorithm,
            &presented.fingerprint_sha256,
        )?;
        if evaluation != HostTrustEvaluation::Trusted {
            let error = host_key_untrusted_error(evaluation);
            self.abort_route(session_id).await;
            self.fail(session_id, error.clone())?;
            return Err(error);
        }
        Ok(())
    }

    pub async fn connect_route_password(
        &self,
        session_id: &str,
        route_profiles: &[ConnectionProfile],
        profile: &ConnectionProfile,
        password: &str,
        hop0_proxy: Option<&ProxyConnectionSpec>,
        trust_service: &HostTrustService,
    ) -> Result<(SessionConnectionProgress, Option<TerminalOutput>), AppError> {
        if profile.authentication_method != AuthenticationMethod::Password {
            return Err(authentication_method_mismatch_error());
        }
        self.connect_route_hop(
            session_id,
            route_profiles,
            profile,
            RouteAuthentication::Password(password),
            hop0_proxy,
            trust_service,
        )
        .await
    }

    pub async fn connect_route_private_key(
        &self,
        session_id: &str,
        route_profiles: &[ConnectionProfile],
        profile: &ConnectionProfile,
        passphrase: Option<&str>,
        hop0_proxy: Option<&ProxyConnectionSpec>,
        trust_service: &HostTrustService,
    ) -> Result<(SessionConnectionProgress, Option<TerminalOutput>), AppError> {
        if profile.authentication_method != AuthenticationMethod::PrivateKey {
            return Err(authentication_method_mismatch_error());
        }
        self.connect_route_hop(
            session_id,
            route_profiles,
            profile,
            RouteAuthentication::PrivateKey(passphrase),
            hop0_proxy,
            trust_service,
        )
        .await
    }

    pub async fn connect_route_agent(
        &self,
        session_id: &str,
        route_profiles: &[ConnectionProfile],
        profile: &ConnectionProfile,
        hop0_proxy: Option<&ProxyConnectionSpec>,
        trust_service: &HostTrustService,
    ) -> Result<(SessionConnectionProgress, Option<TerminalOutput>), AppError> {
        if profile.authentication_method != AuthenticationMethod::Agent {
            return Err(authentication_method_mismatch_error());
        }
        self.connect_route_hop(
            session_id,
            route_profiles,
            profile,
            RouteAuthentication::Agent,
            hop0_proxy,
            trust_service,
        )
        .await
    }

    pub async fn cancel_attempt(&self, session_id: &str) -> Result<(), AppError> {
        self.abort_route(session_id).await;
        let _ = self.remove_quick_profile(session_id)?;
        self.machines
            .lock()
            .map_err(|_| session_lock_error())?
            .remove(session_id);
        Ok(())
    }

    pub fn bind_quick_profile(
        &self,
        session_id: &str,
        profile: ConnectionProfile,
    ) -> Result<(), AppError> {
        self.quick_profiles
            .lock()
            .map_err(|_| session_lock_error())?
            .insert(session_id.to_owned(), profile);
        Ok(())
    }

    pub fn quick_profile(&self, session_id: &str) -> Result<Option<ConnectionProfile>, AppError> {
        Ok(self
            .quick_profiles
            .lock()
            .map_err(|_| session_lock_error())?
            .get(session_id)
            .cloned())
    }

    pub fn bind_quick_secret(
        &self,
        session_id: &str,
        secret: Zeroizing<String>,
    ) -> Result<(), AppError> {
        self.quick_secrets
            .lock()
            .map_err(|_| session_lock_error())?
            .insert(session_id.to_owned(), secret);
        Ok(())
    }

    pub fn take_quick_secret(
        &self,
        session_id: &str,
    ) -> Result<Option<Zeroizing<String>>, AppError> {
        Ok(self
            .quick_secrets
            .lock()
            .map_err(|_| session_lock_error())?
            .remove(session_id))
    }

    fn remove_quick_secret(&self, session_id: &str) -> Result<bool, AppError> {
        Ok(self
            .quick_secrets
            .lock()
            .map_err(|_| session_lock_error())?
            .remove(session_id)
            .is_some())
    }

    fn remove_quick_profile(&self, session_id: &str) -> Result<bool, AppError> {
        let removed_profile = self
            .quick_profiles
            .lock()
            .map_err(|_| session_lock_error())?
            .remove(session_id)
            .is_some();
        let removed_secret = self.remove_quick_secret(session_id)?;
        Ok(removed_profile || removed_secret)
    }

    async fn purge_quick_session_records(&self, session_id: &str) {
        self.routes.lock().await.remove(session_id);
        self.probed_handles.lock().await.remove(session_id);
        if let Ok(mut keys) = self.presented_keys.lock() {
            keys.remove(session_id);
        }
        if let Ok(mut machines) = self.machines.lock() {
            machines.remove(session_id);
        }
    }

    pub async fn duplicate_connected_session(
        &self,
        source_session_id: &str,
    ) -> Result<(SessionSummary, TerminalOutput), AppError> {
        let source_summary = self.summary(source_session_id)?;
        if source_summary.state != SessionState::Connected {
            return Err(session_not_found_error());
        }
        let (ssh_session, upstream_sessions) = {
            let connections = self.connections.lock().await;
            let connection = connections
                .get(source_session_id)
                .ok_or_else(session_not_found_error)?;
            (
                connection.session.clone(),
                connection.upstream_sessions.clone(),
            )
        };
        let (terminal, output) = ssh_session
            .open_terminal(120, 32)
            .await
            .map_err(|error| ssh_error(&error))?;
        let machine = SessionMachine::new_connected_channel(&source_summary);
        let summary = machine.summary();
        let new_session_id = summary.id.clone();
        self.machines
            .lock()
            .map_err(|_| session_lock_error())?
            .insert(new_session_id.clone(), machine);
        self.connections.lock().await.insert(
            new_session_id.clone(),
            self.build_runtime_connection(ssh_session, terminal, upstream_sessions),
        );
        if let Some(quick_profile) = self.quick_profile(source_session_id)?
            && let Err(error) = self.bind_quick_profile(&new_session_id, quick_profile)
        {
            let _ = self.disconnect(&new_session_id).await;
            let _ = self.cancel_attempt(&new_session_id).await;
            return Err(error);
        }
        Ok((self.decorate_summary(summary), output))
    }

    async fn connect_route_hop(
        &self,
        session_id: &str,
        route_profiles: &[ConnectionProfile],
        profile: &ConnectionProfile,
        authentication: RouteAuthentication<'_>,
        hop0_proxy: Option<&ProxyConnectionSpec>,
        trust_service: &HostTrustService,
    ) -> Result<(SessionConnectionProgress, Option<TerminalOutput>), AppError> {
        let destination = route_profiles.last().ok_or_else(proxy_jump_route_error)?;
        validate_route_profiles(destination, route_profiles)?;
        let (current_index, route_changed) = {
            let routes = self.routes.lock().await;
            let route = routes.get(session_id).ok_or_else(session_not_found_error)?;
            if route.profile_ids.len() != route_profiles.len()
                || !route
                    .profile_ids
                    .iter()
                    .zip(route_profiles)
                    .all(|(id, route_profile)| id == &route_profile.id)
                || !route_matches_profiles(route, route_profiles)
            {
                (None, true)
            } else {
                let index = route.current_hop_index;
                if route.profile_ids.get(index).map(String::as_str) != Some(profile.id.as_str()) {
                    return Err(session_not_found_error());
                }
                (Some(index), false)
            }
        };
        if route_changed {
            let error = proxy_jump_route_changed_error();
            self.abort_route(session_id).await;
            self.fail(session_id, error.clone())?;
            return Err(error);
        }
        let Some(current_index) = current_index else {
            return Err(session_not_found_error());
        };
        let presented = self
            .presented_keys
            .lock()
            .map_err(|_| session_lock_error())?
            .get(session_id)
            .cloned()
            .ok_or_else(session_not_found_error)?;
        let evaluation = trust_service.evaluate(
            &profile.host,
            profile.port,
            &presented.algorithm,
            &presented.fingerprint_sha256,
        )?;
        if evaluation != HostTrustEvaluation::Trusted {
            let error = host_key_untrusted_error(evaluation);
            self.abort_route(session_id).await;
            self.fail(session_id, error.clone())?;
            return Err(error);
        }

        let engine = self
            .engine
            .read()
            .map_err(|_| session_lock_error())?
            .clone();
        let prepared_key = match &authentication {
            RouteAuthentication::PrivateKey(passphrase) => {
                let identity_file = profile
                    .identity_file
                    .as_deref()
                    .filter(|path| !path.trim().is_empty())
                    .ok_or_else(private_key_path_required_error)?;
                Some(
                    engine
                        .load_private_key(identity_file, *passphrase)
                        .await
                        .map_err(|error| ssh_error(&error))?,
                )
            }
            RouteAuthentication::Password(_) | RouteAuthentication::Agent => None,
        };
        {
            let mut machines = self.machines.lock().map_err(|_| session_lock_error())?;
            let machine = machines
                .get_mut(session_id)
                .ok_or_else(session_not_found_error)?;
            if machine.summary().profile_id != destination.id {
                return Err(session_not_found_error());
            }
            if machine.summary().state == SessionState::TrustRequired {
                machine.transition(SessionState::ReadyToAuthenticate)?;
            }
            machine.transition(SessionState::Authenticating)?;
        }

        let connected_result = if current_index == 0 {
            if let Some(proxy_spec) = hop0_proxy {
                match connect_via_proxy(
                    proxy_spec,
                    &profile.host,
                    profile.port,
                    engine.connect_timeout(),
                )
                .await
                {
                    Ok(stream) => {
                        authenticate_stream(
                            &engine,
                            stream,
                            &profile.username,
                            authentication,
                            prepared_key,
                            presented,
                        )
                        .await
                    }
                    Err(error) => Err(error),
                }
            } else {
                let reusable = self.probed_handles.lock().await.remove(session_id);
                let live_probed = match reusable {
                    Some(probed)
                        if !probed.is_closed() && probed.presented_host_key() == &presented =>
                    {
                        Some(probed)
                    }
                    Some(stale) => {
                        stale.disconnect().await;
                        None
                    }
                    None => None,
                };
                match (live_probed, authentication) {
                    (Some(probed), RouteAuthentication::Password(password)) => {
                        probed
                            .authenticate_password(&profile.username, password)
                            .await
                    }
                    (Some(probed), RouteAuthentication::PrivateKey(_)) => {
                        probed
                            .authenticate_private_key(
                                &profile.username,
                                prepared_key.ok_or_else(private_key_path_required_error)?,
                            )
                            .await
                    }
                    (Some(probed), RouteAuthentication::Agent) => {
                        probed.disconnect().await;
                        engine
                            .connect_agent(
                                &profile.host,
                                profile.port,
                                &profile.username,
                                presented,
                            )
                            .await
                    }
                    (None, RouteAuthentication::Password(password)) => {
                        engine
                            .connect_password(
                                &profile.host,
                                profile.port,
                                &profile.username,
                                password,
                                presented,
                            )
                            .await
                    }
                    (None, RouteAuthentication::PrivateKey(_)) => {
                        engine
                            .connect_private_key(
                                &profile.host,
                                profile.port,
                                &profile.username,
                                prepared_key.ok_or_else(private_key_path_required_error)?,
                                presented,
                            )
                            .await
                    }
                    (None, RouteAuthentication::Agent) => {
                        engine
                            .connect_agent(
                                &profile.host,
                                profile.port,
                                &profile.username,
                                presented,
                            )
                            .await
                    }
                }
            }
        } else {
            let upstream = {
                let routes = self.routes.lock().await;
                routes
                    .get(session_id)
                    .and_then(|route| route.upstream_sessions.last())
                    .cloned()
                    .ok_or_else(session_not_found_error)?
            };
            match upstream
                .open_direct_tcpip(&profile.host, u32::from(profile.port), "127.0.0.1", 0)
                .await
            {
                Ok(stream) => {
                    authenticate_stream(
                        &engine,
                        stream,
                        &profile.username,
                        authentication,
                        prepared_key,
                        presented,
                    )
                    .await
                }
                Err(error) => Err(error),
            }
        };
        let connected = match connected_result {
            Ok(connected) => connected,
            Err(error) => {
                let app_error = ssh_error(&error);
                self.abort_route(session_id).await;
                self.fail(session_id, app_error.clone())?;
                return Err(app_error);
            }
        };

        if current_index + 1 < route_profiles.len() {
            let connected = Arc::new(connected);
            let route_error = {
                let mut routes = self.routes.lock().await;
                match routes.get_mut(session_id) {
                    Some(route) if route_matches_profiles(route, route_profiles) => {
                        route.upstream_sessions.push(connected.clone());
                        route.current_hop_index += 1;
                        None
                    }
                    Some(_) => Some(proxy_jump_route_changed_error()),
                    None => Some(session_not_found_error()),
                }
            };
            if let Some(error) = route_error {
                let _ = connected.disconnect().await;
                self.abort_route(session_id).await;
                let _ = self.fail(session_id, error.clone());
                return Err(error);
            }
            self.transition(session_id, SessionState::Connecting)?;
            self.transition(session_id, SessionState::VerifyingHost)?;
            return match self
                .probe_current_route_hop(session_id, route_profiles, None, trust_service)
                .await
            {
                Ok(challenge) => Ok((
                    SessionConnectionProgress {
                        session: challenge.session.clone(),
                        challenge: Some(challenge),
                        connected: false,
                    },
                    None,
                )),
                Err(error) => {
                    self.abort_route(session_id).await;
                    self.fail(session_id, error.clone())?;
                    Err(error)
                }
            };
        }

        let destination_x11 = route_profiles.last().and_then(x11_request_for_profile);
        let (terminal, output) = match connected
            .open_terminal_with_x11(120, 32, destination_x11)
            .await
        {
            Ok(terminal) => terminal,
            Err(error) => {
                let app_error = ssh_error(&error);
                let _ = connected.disconnect().await;
                self.abort_route(session_id).await;
                self.fail(session_id, app_error.clone())?;
                return Err(app_error);
            }
        };
        let (route, route_changed) = {
            let mut routes = self.routes.lock().await;
            if routes
                .get(session_id)
                .is_some_and(|route| !route_matches_profiles(route, route_profiles))
            {
                (None, true)
            } else {
                (routes.remove(session_id), false)
            }
        };
        let Some(route) = route else {
            let _ = terminal.close().await;
            let _ = connected.disconnect().await;
            let error = if route_changed {
                proxy_jump_route_changed_error()
            } else {
                session_not_found_error()
            };
            self.abort_route(session_id).await;
            let _ = self.fail(session_id, error.clone());
            return Err(error);
        };
        self.connections.lock().await.insert(
            session_id.to_owned(),
            self.build_runtime_connection(Arc::new(connected), terminal, route.upstream_sessions),
        );
        if let Ok(mut presented) = self.presented_keys.lock() {
            presented.remove(session_id);
        }
        let summary = self.transition(session_id, SessionState::Connected)?;
        Ok((
            SessionConnectionProgress {
                session: summary,
                challenge: None,
                connected: true,
            },
            Some(output),
        ))
    }

    async fn probe_current_route_hop(
        &self,
        session_id: &str,
        route_profiles: &[ConnectionProfile],
        hop0_proxy: Option<&ProxyConnectionSpec>,
        trust_service: &HostTrustService,
    ) -> Result<HostKeyChallenge, AppError> {
        let (index, upstream) = {
            let routes = self.routes.lock().await;
            let route = routes.get(session_id).ok_or_else(session_not_found_error)?;
            let index = route.current_hop_index;
            let Some(expected_id) = route.profile_ids.get(index) else {
                return Err(proxy_jump_route_error());
            };
            let Some(profile) = route_profiles.get(index) else {
                return Err(proxy_jump_route_error());
            };
            if expected_id != &profile.id || !route_matches_profiles(route, route_profiles) {
                return Err(proxy_jump_route_error());
            }
            let upstream = if index == 0 {
                None
            } else {
                Some(
                    route
                        .upstream_sessions
                        .last()
                        .cloned()
                        .ok_or_else(session_not_found_error)?,
                )
            };
            (index, upstream)
        };
        let profile = route_profiles
            .get(index)
            .ok_or_else(proxy_jump_route_error)?;
        let engine = self
            .engine
            .read()
            .map_err(|_| session_lock_error())?
            .clone();
        let presented = match (upstream, hop0_proxy) {
            (Some(upstream), _) => {
                let stream = upstream
                    .open_direct_tcpip(&profile.host, u32::from(profile.port), "127.0.0.1", 0)
                    .await
                    .map_err(|error| ssh_error(&error))?;
                engine.probe_host_key_stream(stream).await
            }
            (None, Some(proxy_spec)) => {
                let stream = connect_via_proxy(
                    proxy_spec,
                    &profile.host,
                    profile.port,
                    engine.connect_timeout(),
                )
                .await
                .map_err(|error| ssh_error(&error))?;
                engine.probe_host_key_stream(stream).await
            }
            (None, None) => engine.probe_host_key(&profile.host, profile.port).await,
        }
        .map_err(|error| ssh_error(&error))?;
        let trust = trust_service.evaluate(
            &profile.host,
            profile.port,
            &presented.algorithm,
            &presented.fingerprint_sha256,
        )?;
        let session = {
            let routes = self.routes.lock().await;
            let route = routes.get(session_id).ok_or_else(session_not_found_error)?;
            if route.current_hop_index != index || !route_matches_profiles(route, route_profiles) {
                return Err(proxy_jump_route_changed_error());
            }
            self.presented_keys
                .lock()
                .map_err(|_| session_lock_error())?
                .insert(session_id.to_owned(), presented.clone());
            let next = if trust == HostTrustEvaluation::Trusted {
                SessionState::ReadyToAuthenticate
            } else {
                SessionState::TrustRequired
            };
            self.transition(session_id, next)?
        };
        Ok(HostKeyChallenge {
            session,
            profile_id: profile.id.clone(),
            profile_name: profile.name.clone(),
            host: profile.host.clone(),
            port: profile.port,
            hop_index: u8::try_from(index).unwrap_or(4),
            hop_count: u8::try_from(route_profiles.len()).unwrap_or(5),
            algorithm: presented.algorithm,
            fingerprint_sha256: presented.fingerprint_sha256,
            trust,
        })
    }

    async fn abort_route(&self, session_id: &str) {
        let probed = self.probed_handles.lock().await.remove(session_id);
        if let Some(probed) = probed {
            probed.disconnect().await;
        }
        let route = self.routes.lock().await.remove(session_id);
        if let Ok(mut presented) = self.presented_keys.lock() {
            presented.remove(session_id);
        }
        if let Some(route) = route {
            for upstream in route.upstream_sessions.iter().rev() {
                let _ = tokio::time::timeout(Duration::from_secs(2), upstream.disconnect()).await;
            }
        }
    }

    pub async fn disconnect(&self, session_id: &str) -> Result<SessionSummary, AppError> {
        self.elevated_access.invalidate_session(session_id);
        self.cancel_directory_usage(session_id);
        self.transition(session_id, SessionState::Disconnecting)?;
        let was_quick = self.remove_quick_profile(session_id)?;
        self.invalidate_process_snapshot(session_id)?;
        self.cancel_session_transfers(session_id)?;
        self.stop_session_tunnels(session_id).await?;
        let (connection, transport_shared, unshared_upstreams) = {
            let mut connections = self.connections.lock().await;
            let connection = connections.remove(session_id);
            let shared = connection.as_ref().is_some_and(|removed| {
                connections
                    .values()
                    .any(|other| Arc::ptr_eq(&other.session, &removed.session))
            });
            let unshared_upstreams = connection
                .as_ref()
                .map(|removed| {
                    removed
                        .upstream_sessions
                        .iter()
                        .filter(|upstream| {
                            !connections.values().any(|other| {
                                other
                                    .upstream_sessions
                                    .iter()
                                    .any(|other_up| Arc::ptr_eq(other_up, upstream))
                            })
                        })
                        .cloned()
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            (connection, shared, unshared_upstreams)
        };
        if let Some(connection) = connection {
            {
                let terminal = connection.terminal.lock().await;
                let _ = terminal.close().await;
            }
            let mut first_error = if transport_shared {
                None
            } else {
                connection
                    .session
                    .disconnect()
                    .await
                    .err()
                    .map(|error| ssh_error(&error))
            };
            for upstream in unshared_upstreams.iter().rev() {
                match tokio::time::timeout(Duration::from_secs(2), upstream.disconnect()).await {
                    Ok(Ok(())) => {}
                    Ok(Err(error)) if first_error.is_none() => {
                        first_error = Some(ssh_error(&error));
                    }
                    Err(_) if first_error.is_none() => {
                        first_error = Some(session_shutdown_timeout_error());
                    }
                    _ => {}
                }
            }
            if let Some(app_error) = first_error {
                self.fail(session_id, app_error.clone())?;
                if was_quick {
                    self.purge_quick_session_records(session_id).await;
                }
                return Err(app_error);
            }
            self.mark_disconnected_remote_tunnels(session_id).await?;
        }
        let summary = self.transition(session_id, SessionState::Disconnected)?;
        if was_quick {
            self.purge_quick_session_records(session_id).await;
        }
        Ok(summary)
    }

    pub async fn shutdown(&self) -> Result<(), AppError> {
        let mut first_error = None;
        let session_ids: Vec<String> =
            match tokio::time::timeout(Duration::from_secs(1), self.connections.lock()).await {
                Ok(connections) => connections.keys().cloned().collect(),
                Err(_) => {
                    first_error = Some(session_shutdown_timeout_error());
                    Vec::new()
                }
            };
        let disconnects = session_ids.iter().map(|session_id| async move {
            tokio::time::timeout(Duration::from_secs(4), self.disconnect(session_id)).await
        });
        for result in futures_util::future::join_all(disconnects).await {
            let error = match result {
                Ok(Ok(_)) => None,
                Ok(Err(error)) => Some(error),
                Err(_) => Some(session_shutdown_timeout_error()),
            };
            if first_error.is_none() {
                first_error = error;
            }
        }

        let pending_route_ids =
            match tokio::time::timeout(Duration::from_secs(1), self.routes.lock()).await {
                Ok(routes) => routes.keys().cloned().collect::<Vec<_>>(),
                Err(_) => {
                    if first_error.is_none() {
                        first_error = Some(session_shutdown_timeout_error());
                    }
                    Vec::new()
                }
            };
        let route_cancellations = pending_route_ids.iter().map(|session_id| async move {
            tokio::time::timeout(Duration::from_secs(9), self.cancel_attempt(session_id)).await
        });
        for result in futures_util::future::join_all(route_cancellations).await {
            let error = match result {
                Ok(Ok(())) => None,
                Ok(Err(error)) => Some(error),
                Err(_) => Some(session_shutdown_timeout_error()),
            };
            if first_error.is_none() {
                first_error = error;
            }
        }

        self.stop_all_tunnels().await?;
        let deadline = Instant::now() + Duration::from_secs(6);
        loop {
            let has_live_tunnel = self.list_tunnels().await?.iter().any(|tunnel| {
                matches!(
                    &tunnel.state,
                    TunnelState::Starting | TunnelState::Listening | TunnelState::Stopping
                )
            });
            if !has_live_tunnel {
                break;
            }
            if Instant::now() >= deadline {
                if first_error.is_none() {
                    first_error = Some(session_shutdown_timeout_error());
                }
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let pending_probed = self
            .probed_handles
            .lock()
            .await
            .drain()
            .map(|(_, probed)| probed)
            .collect::<Vec<_>>();
        for probed in pending_probed {
            probed.disconnect().await;
        }
        self.quick_profiles
            .lock()
            .map_err(|_| session_lock_error())?
            .clear();
        self.quick_secrets
            .lock()
            .map_err(|_| session_lock_error())?
            .clear();
        self.cancel_all_directory_usage();
        self.elevated_access.clear_all();

        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    pub async fn write_terminal(
        &self,
        session_id: &str,
        data: Vec<u8>,
        encoding_label: &str,
    ) -> Result<(), AppError> {
        let data = crate::text_encoding::encode_terminal_bytes(&data, encoding_label)?;
        let (terminal, last_input_ms, has_unsubmitted_input) = {
            let connections = self.connections.lock().await;
            connections
                .get(session_id)
                .map(|connection| {
                    (
                        connection.terminal.clone(),
                        connection.last_terminal_input_ms.clone(),
                        connection.has_unsubmitted_input.clone(),
                    )
                })
                .ok_or_else(session_not_found_error)?
        };
        let next_unsubmitted =
            update_unsubmitted_input(has_unsubmitted_input.load(Ordering::Relaxed), &data);
        let terminal = terminal.lock().await;
        terminal
            .write(data)
            .await
            .map_err(|error| ssh_error(&error))?;
        has_unsubmitted_input.store(next_unsubmitted, Ordering::Relaxed);
        last_input_ms.store(
            crate::elevated_access::current_epoch_ms(),
            Ordering::Relaxed,
        );
        Ok(())
    }

    pub async fn resize_terminal(
        &self,
        session_id: &str,
        columns: u32,
        rows: u32,
    ) -> Result<(), AppError> {
        if columns == 0 || rows == 0 || columns > 1000 || rows > 1000 {
            return Err(invalid_terminal_size_error());
        }
        let (terminal, last_input_ms) = {
            let connections = self.connections.lock().await;
            connections
                .get(session_id)
                .map(|connection| {
                    (
                        connection.terminal.clone(),
                        connection.last_terminal_input_ms.clone(),
                    )
                })
                .ok_or_else(session_not_found_error)?
        };
        let terminal = terminal.lock().await;
        terminal
            .resize(columns, rows)
            .await
            .map_err(|error| ssh_error(&error))?;
        last_input_ms.store(
            crate::elevated_access::current_epoch_ms(),
            Ordering::Relaxed,
        );
        Ok(())
    }

    pub async fn remote_closed(&self, session_id: &str) -> Result<SessionSummary, AppError> {
        self.cancel_directory_usage(session_id);
        self.elevated_access.invalidate_session(session_id);
        let (connection, transport_shared, unshared_upstreams) = {
            let mut connections = self.connections.lock().await;
            let connection = connections.remove(session_id);
            let shared = connection.as_ref().is_some_and(|removed| {
                connections
                    .values()
                    .any(|other| Arc::ptr_eq(&other.session, &removed.session))
            });
            let unshared_upstreams = connection
                .as_ref()
                .map(|removed| {
                    removed
                        .upstream_sessions
                        .iter()
                        .filter(|upstream| {
                            !connections.values().any(|other| {
                                other
                                    .upstream_sessions
                                    .iter()
                                    .any(|other_up| Arc::ptr_eq(other_up, upstream))
                            })
                        })
                        .cloned()
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            (connection, shared, unshared_upstreams)
        };
        if let Some(connection) = connection {
            {
                let terminal = connection.terminal.lock().await;
                let _ = terminal.close().await;
            }
            if !transport_shared {
                let _ = connection.session.disconnect().await;
            }
            for upstream in unshared_upstreams.iter().rev() {
                let _ = tokio::time::timeout(Duration::from_secs(2), upstream.disconnect()).await;
            }
        }
        let was_quick = self.remove_quick_profile(session_id)?;
        let summary = self.summary(session_id)?;
        let final_summary = if summary.state == SessionState::Connected {
            self.transition(session_id, SessionState::Disconnecting)?;
            self.transition(session_id, SessionState::Disconnected)?
        } else {
            summary
        };
        if was_quick {
            self.purge_quick_session_records(session_id).await;
        }
        Ok(final_summary)
    }

    pub async fn list_remote_directory(
        &self,
        session_id: &str,
        path: &str,
    ) -> Result<RemoteDirectoryListing, AppError> {
        if path.is_empty() || path.contains('\0') {
            return Err(invalid_remote_path_error());
        }
        let session = self.session_handle(session_id).await?;
        let reader = session
            .open_sftp_directory_reader()
            .await
            .map_err(|error| ssh_error(&error))?;
        let operation = tokio::time::timeout(Duration::from_secs(20), async {
            let canonical_path = reader
                .canonicalize(path)
                .await
                .map_err(|error| ssh_error(&error))?;
            let entries = reader
                .read_dir_truncated(&canonical_path, 10_000)
                .await
                .map_err(|error| ssh_error(&error))?;
            let mut result = entries
                .into_iter()
                .map(|entry| {
                    let entry_path = if canonical_path.is_empty() {
                        entry.name.clone()
                    } else if canonical_path.ends_with('/') {
                        format!("{canonical_path}{}", entry.name)
                    } else {
                        format!("{canonical_path}/{}", entry.name)
                    };
                    let metadata = entry.attributes;
                    let is_symlink = metadata.is_symlink();
                    let is_directory = !is_symlink && metadata.is_dir();
                    RemoteFileEntry {
                        name: entry.name,
                        path: entry_path,
                        is_directory,
                        is_symlink,
                        size: if is_directory { None } else { metadata.size },
                        modified_at_ms: metadata.mtime.map(|seconds| u64::from(seconds) * 1000),
                        permissions_mode: if is_symlink {
                            None
                        } else {
                            metadata.permissions.map(|mode| mode & 0o7777)
                        },
                        uid: metadata.uid,
                        gid: metadata.gid,
                        symlink_target: None,
                    }
                })
                .collect::<Vec<_>>();
            let symlink_count = result.iter().filter(|entry| entry.is_symlink).count();
            if symlink_count > 0 && symlink_count <= 64 {
                for entry in &mut result {
                    if entry.is_symlink {
                        entry.symlink_target = reader.read_link(&entry.path).await.ok();
                    }
                }
            }
            result.sort_by(|left, right| {
                right
                    .is_directory
                    .cmp(&left.is_directory)
                    .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
            });
            Ok::<RemoteDirectoryListing, AppError>(RemoteDirectoryListing {
                path: canonical_path,
                entries: result,
            })
        })
        .await;
        let _ = reader.close();
        match operation {
            Ok(result) => result,
            Err(_) => Err(ssh_error(&SshError::Timeout)),
        }
    }

    pub async fn resolve_remote_link_target(
        &self,
        session_id: &str,
        path: &str,
    ) -> Result<ResolvedLinkTarget, AppError> {
        if path.is_empty() || path.len() > 4_096 || path.contains('\0') {
            return Err(invalid_remote_path_error());
        }
        let session = self.session_handle(session_id).await?;
        let sftp = session
            .open_sftp()
            .await
            .map_err(|error| ssh_error(&error))?;
        let result = async {
            let target_path = sftp
                .canonicalize(path)
                .await
                .map_err(|_| symlink_target_unavailable_error())?;
            let metadata = sftp
                .metadata(target_path.clone())
                .await
                .map_err(|_| symlink_target_unavailable_error())?;
            let target_kind = if metadata.is_dir() {
                LinkTargetKind::Directory
            } else if metadata.is_regular() {
                LinkTargetKind::File
            } else {
                LinkTargetKind::Unsupported
            };
            Ok(ResolvedLinkTarget {
                parent_path: posix_parent_path(&target_path),
                target_path,
                target_kind,
            })
        }
        .await;
        let _ = sftp.close().await;
        result
    }

    pub async fn calculate_remote_directory_usage(
        &self,
        session_id: &str,
        path: &str,
    ) -> Result<RemoteDirectoryUsage, AppError> {
        if path.is_empty() || path.len() > 4_096 || path.contains('\0') {
            return Err(invalid_remote_path_error());
        }
        let session = self.session_handle(session_id).await?;
        let command = build_remote_directory_usage_command(path);
        let usage_id = self.next_usage_id.fetch_add(1, Ordering::Relaxed);
        let cancellation = CancellationToken::new();
        {
            let mut pending = self
                .directory_usage_cancellations
                .lock()
                .map_err(|_| session_lock_error())?;
            if let Some((_, previous)) =
                pending.insert(session_id.to_owned(), (usage_id, cancellation.clone()))
            {
                previous.cancel();
            }
        }

        let operation = async {
            let (exec_control, mut exec_output) = session
                .open_exec_stream(&command)
                .await
                .map_err(|error| ssh_error(&error))?;
            let mut stdout = Vec::new();
            let mut exit_status = None;
            let deadline = tokio::time::sleep(REMOTE_DU_TIMEOUT);
            tokio::pin!(deadline);
            loop {
                tokio::select! {
                    biased;
                    () = cancellation.cancelled() => {
                        let _ = exec_control.signal_kill().await;
                        let _ = exec_control.close().await;
                        return Err(transfer_cancelled_error());
                    }
                    () = &mut deadline => {
                        let _ = exec_control.signal_kill().await;
                        let _ = exec_control.close().await;
                        return Err(directory_usage_failed_error());
                    }
                    event = exec_output.next() => match event {
                        ExecStreamEvent::Stdout(chunk) => {
                            if stdout.len().saturating_add(chunk.len()) > REMOTE_DU_MAX_OUTPUT_BYTES {
                                let _ = exec_control.signal_kill().await;
                                let _ = exec_control.close().await;
                                return Err(directory_usage_failed_error());
                            }
                            stdout.extend_from_slice(&chunk);
                        }
                        ExecStreamEvent::Stderr(_) => {}
                        ExecStreamEvent::ExitStatus(code) => exit_status = Some(code),
                        ExecStreamEvent::ExitSignal { .. } => {
                            let _ = exec_control.close().await;
                            return Err(directory_usage_failed_error());
                        }
                        ExecStreamEvent::Eof | ExecStreamEvent::Closed => break,
                    }
                }
            }
            let _ = exec_control.close().await;
            parse_remote_directory_usage_output(&stdout, exit_status)
        }
        .await;

        if let Ok(mut pending) = self.directory_usage_cancellations.lock()
            && pending
                .get(session_id)
                .is_some_and(|(current_id, _)| *current_id == usage_id)
        {
            pending.remove(session_id);
        }
        operation
    }

    pub async fn create_remote_file(
        &self,
        session_id: &str,
        parent_path: &str,
        name: &str,
    ) -> Result<(), AppError> {
        validate_remote_directory_name(parent_path, name)?;
        let session = self.session_handle(session_id).await?;
        let sftp = session
            .open_sftp()
            .await
            .map_err(|error| ssh_error(&error))?;
        let target = join_remote_path(parent_path, name);
        let result = match sftp
            .open_with_flags(
                target,
                OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE,
            )
            .await
        {
            Ok(file) => file.close().await.map_err(|_| remote_create_file_error()),
            Err(_) => Err(remote_create_file_error()),
        };
        let _ = sftp.close().await;
        result
    }

    pub async fn update_remote_entry_mode(
        &self,
        session_id: &str,
        path: &str,
        mode: u32,
    ) -> Result<(), AppError> {
        if path.is_empty() || path.contains('\0') {
            return Err(invalid_remote_path_error());
        }
        if mode > 0o7777 {
            return Err(remote_mode_error("REMOTE_MODE_INVALID"));
        }
        let session = self.session_handle(session_id).await?;
        let sftp = session
            .open_sftp()
            .await
            .map_err(|error| ssh_error(&error))?;
        let mut attributes = FileAttributes::empty();
        attributes.permissions = Some(mode);
        let result = sftp.set_metadata(path, attributes).await;
        let _ = sftp.close().await;
        result.map_err(|_| remote_mode_error("REMOTE_MODE_UPDATE_FAILED"))
    }

    pub async fn update_remote_entry_permissions(
        &self,
        session_id: &str,
        input: &filex_contracts::UpdateRemotePermissionsInput,
    ) -> Result<RemotePermissionUpdateResult, AppError> {
        validate_remote_permission_input(input)?;
        let session = self.session_handle(session_id).await?;
        let sftp = session
            .open_sftp()
            .await
            .map_err(|error| ssh_error(&error))?;
        let operation = async {
            let root = sftp
                .symlink_metadata(input.path.clone())
                .await
                .map_err(|_| remote_mode_error("REMOTE_MODE_UPDATE_FAILED"))?;
            if root.is_symlink() {
                return Err(remote_mode_error("REMOTE_MODE_UNSUPPORTED"));
            }
            let tree = if input.recursive && root.is_dir() {
                scan_remote_tree(&sftp, &input.path).await?
            } else {
                Vec::new()
            };
            let mut updated_count = 0_u32;
            let mut skipped_symlink_count = 0_u32;
            if permission_scope_matches(&input.scope, root.is_dir(), root.is_regular()) {
                set_remote_permission(&sftp, &input.path, &root, input.mode).await?;
                updated_count = updated_count.saturating_add(1);
            }
            for entry in tree {
                if entry.is_symlink {
                    skipped_symlink_count = skipped_symlink_count.saturating_add(1);
                    continue;
                }
                if permission_scope_matches(&input.scope, entry.is_directory, entry.is_regular) {
                    let metadata = sftp
                        .symlink_metadata(entry.path.clone())
                        .await
                        .map_err(|_| remote_mode_error("REMOTE_MODE_UPDATE_FAILED"))?;
                    set_remote_permission(&sftp, &entry.path, &metadata, input.mode).await?;
                    updated_count = updated_count.saturating_add(1);
                }
            }
            Ok(RemotePermissionUpdateResult {
                updated_count,
                skipped_symlink_count,
            })
        };
        let result = match tokio::time::timeout(
            Duration::from_secs(DIRECTORY_SYNC_TIMEOUT_SECONDS),
            operation,
        )
        .await
        {
            Ok(result) => result,
            Err(_) => Err(remote_mode_error("REMOTE_MODE_UPDATE_TIMEOUT")),
        };
        let _ = sftp.close().await;
        result
    }

    pub async fn delete_remote_entry_recursive(
        &self,
        session_id: &str,
        path: &str,
    ) -> Result<u32, AppError> {
        validate_remote_delete_path(path)?;
        let session = self.session_handle(session_id).await?;
        let sftp = session
            .open_sftp()
            .await
            .map_err(|error| ssh_error(&error))?;
        let operation = async {
            let root = sftp
                .symlink_metadata(path.to_owned())
                .await
                .map_err(|_| remote_quick_delete_error())?;
            if !root.is_dir() || root.is_symlink() {
                sftp.remove_file(path.to_owned())
                    .await
                    .map_err(|_| remote_quick_delete_error())?;
                return Ok(1);
            }
            let mut descendants = scan_remote_tree(&sftp, path).await?;
            descendants.sort_by(|left, right| {
                right
                    .path
                    .matches('/')
                    .count()
                    .cmp(&left.path.matches('/').count())
                    .then_with(|| right.path.len().cmp(&left.path.len()))
            });
            let mut deleted = 0_u32;
            for entry in descendants {
                let result = if entry.is_directory && !entry.is_symlink {
                    sftp.remove_dir(entry.path).await
                } else {
                    sftp.remove_file(entry.path).await
                };
                result.map_err(|_| remote_quick_delete_error())?;
                deleted = deleted.saturating_add(1);
            }
            sftp.remove_dir(path.to_owned())
                .await
                .map_err(|_| remote_quick_delete_error())?;
            Ok(deleted.saturating_add(1))
        };
        let result = match tokio::time::timeout(
            Duration::from_secs(DIRECTORY_SYNC_TIMEOUT_SECONDS),
            operation,
        )
        .await
        {
            Ok(result) => result,
            Err(_) => Err(remote_quick_delete_error()),
        };
        let _ = sftp.close().await;
        result
    }

    pub async fn preview_remote_text(
        &self,
        session_id: &str,
        path: &str,
        encoding_label: Option<&str>,
    ) -> Result<RemoteTextPreview, AppError> {
        if path.is_empty() || path.contains('\0') {
            return Err(invalid_remote_path_error());
        }
        let selected_encoding = encoding_label.unwrap_or("utf-8");
        crate::text_encoding::resolve_text_encoding(selected_encoding)?;
        let session = self.session_handle(session_id).await?;
        let sftp = session
            .open_sftp()
            .await
            .map_err(|error| ssh_error(&error))?;
        let result = async {
            let metadata = sftp.symlink_metadata(path).await.map_err(|_| {
                sftp_preview_error("SFTP_PREVIEW_FAILED", "errors.sftpPreviewFailed")
            })?;
            if metadata.is_symlink() || !metadata.is_regular() {
                return Err(sftp_preview_error(
                    "SFTP_PREVIEW_UNSUPPORTED",
                    "errors.sftpPreviewUnsupported",
                ));
            }

            let file = sftp.open(path).await.map_err(|_| {
                sftp_preview_error("SFTP_PREVIEW_FAILED", "errors.sftpPreviewFailed")
            })?;
            let mut bytes = Vec::with_capacity((REMOTE_TEXT_PREVIEW_MAX_BYTES + 4) as usize);
            let mut bounded = file.take(u64::from(REMOTE_TEXT_PREVIEW_MAX_BYTES) + 4);
            let read_failed = bounded.read_to_end(&mut bytes).await.is_err();
            let file = bounded.into_inner();
            let close_failed = file.close().await.is_err();
            if read_failed || close_failed {
                return Err(sftp_preview_error(
                    "SFTP_PREVIEW_FAILED",
                    "errors.sftpPreviewFailed",
                ));
            }

            let truncated = bytes.len() > REMOTE_TEXT_PREVIEW_MAX_BYTES as usize
                || metadata
                    .size
                    .is_some_and(|size| size > u64::from(REMOTE_TEXT_PREVIEW_MAX_BYTES));
            bytes.truncate(REMOTE_TEXT_PREVIEW_MAX_BYTES as usize);
            let content =
                crate::text_encoding::decode_text_bytes(&bytes, selected_encoding, truncated)?;
            Ok(RemoteTextPreview {
                path: path.to_owned(),
                bytes: u32::try_from(content.len()).unwrap_or(REMOTE_TEXT_PREVIEW_MAX_BYTES),
                revision: text_revision(content.as_bytes()),
                content,
                truncated,
            })
        }
        .await;
        let _ = sftp.close().await;
        result
    }

    pub async fn upload_local_file_for_mcp<F>(
        &self,
        request: McpUploadRequest<'_>,
        validate_resolved_remote: F,
    ) -> Result<McpUploadResult, AppError>
    where
        F: Fn(&str) -> Result<(), String>,
    {
        let McpUploadRequest {
            session_id,
            local_path,
            remote_path,
            overwrite,
            max_bytes,
            timeout,
        } = request;
        let trimmed_remote = remote_path.trim();
        if trimmed_remote.is_empty()
            || trimmed_remote.len() > 4_096
            || trimmed_remote.contains('\0')
            || trimmed_remote.split('/').any(|component| component == "..")
        {
            return Err(invalid_remote_path_error());
        }

        let local_metadata = tokio::fs::metadata(local_path)
            .await
            .map_err(|_| transfer_io_error("LOCAL_FILE_NOT_FOUND", "errors.localFileReadFailed"))?;
        if !local_metadata.is_file() {
            return Err(transfer_io_error(
                "LOCAL_FILE_NOT_REGULAR",
                "errors.localFileReadFailed",
            ));
        }
        if local_metadata.len() > max_bytes {
            return Err(transfer_io_error(
                "MCP_UPLOAD_TOO_LARGE",
                "errors.sftpFailed",
            ));
        }

        let local_file_name = local_path
            .file_name()
            .and_then(|name| name.to_str())
            .map(ToOwned::to_owned);

        let started_at = Instant::now();
        let session = self.session_handle(session_id).await?;
        let sftp = session
            .open_sftp()
            .await
            .map_err(|error| ssh_error(&error))?;

        let staging_cleanup = Mutex::new(None::<String>);
        let upload_future = async {
            let initial_meta = remote_transfer_metadata(&sftp, trimmed_remote).await?;
            let target_path = if trimmed_remote == "."
                || trimmed_remote.ends_with('/')
                || initial_meta.as_ref().is_some_and(|meta| meta.is_dir())
            {
                let Some(file_name) = local_file_name.as_deref().filter(|name| {
                    !name.is_empty()
                        && !name.contains('/')
                        && !name.contains('\\')
                        && !name.contains('\0')
                }) else {
                    return Err(invalid_remote_path_error());
                };
                join_remote_path(trimmed_remote, file_name)
            } else {
                trimmed_remote.to_owned()
            };

            if target_path.len() > 4_096
                || target_path.contains('\0')
                || target_path.split('/').any(|component| component == "..")
            {
                return Err(invalid_remote_path_error());
            }
            if validate_resolved_remote(&target_path).is_err() {
                return Err(transfer_io_error(
                    "MCP_REMOTE_PATH_BLOCKED",
                    "errors.sftpFailed",
                ));
            }

            let existing_meta = if target_path == trimmed_remote {
                initial_meta
            } else {
                remote_transfer_metadata(&sftp, &target_path).await?
            };
            if existing_meta.as_ref().is_some_and(|meta| meta.is_dir()) {
                return Err(transfer_io_error(
                    "SFTP_TARGET_IS_DIRECTORY",
                    "errors.sftpFailed",
                ));
            }
            if existing_meta.is_some() && !overwrite {
                return Err(transfer_conflict_error());
            }

            let (parent, _) = split_remote_parent(&target_path)?;
            let staging_path = join_remote_path(
                parent,
                &format!(".filex-mcp-upload-{}.part", uuid::Uuid::new_v4()),
            );
            if staging_path.len() > 4_096 {
                return Err(directory_tree_limit_error());
            }

            let mut local = tokio::fs::File::open(local_path).await.map_err(|_| {
                transfer_io_error("LOCAL_FILE_READ_FAILED", "errors.localFileReadFailed")
            })?;
            let mut remote = sftp
                .open_with_flags(
                    staging_path.clone(),
                    OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE,
                )
                .await
                .map_err(|_| transfer_io_error("SFTP_CREATE_FAILED", "errors.sftpFailed"))?;
            if let Ok(mut guard) = staging_cleanup.lock() {
                *guard = Some(staging_path.clone());
            }

            let mut buffer = vec![0_u8; 64 * 1024];
            let mut total_written = 0_u64;
            loop {
                let read_bytes = match local.read(&mut buffer).await {
                    Ok(0) => break,
                    Ok(n) => n,
                    Err(_) => {
                        let _ = tokio::time::timeout(Duration::from_secs(2), remote.close()).await;
                        return Err(transfer_io_error(
                            "LOCAL_FILE_READ_FAILED",
                            "errors.localFileReadFailed",
                        ));
                    }
                };
                total_written = total_written.saturating_add(read_bytes as u64);
                if total_written > max_bytes {
                    let _ = tokio::time::timeout(Duration::from_secs(2), remote.close()).await;
                    return Err(transfer_io_error(
                        "MCP_UPLOAD_TOO_LARGE",
                        "errors.sftpFailed",
                    ));
                }
                if remote.write_all(&buffer[..read_bytes]).await.is_err() {
                    let _ = tokio::time::timeout(Duration::from_secs(2), remote.close()).await;
                    return Err(transfer_io_error("SFTP_WRITE_FAILED", "errors.sftpFailed"));
                }
            }

            remote
                .shutdown()
                .await
                .map_err(|_| transfer_io_error("SFTP_FLUSH_FAILED", "errors.sftpFailed"))?;
            remote
                .close()
                .await
                .map_err(|_| transfer_io_error("SFTP_CLOSE_FAILED", "errors.sftpFailed"))?;

            let staged_meta = remote_transfer_metadata(&sftp, &staging_path).await?;
            if staged_meta.as_ref().and_then(|meta| meta.size) != Some(total_written) {
                return Err(transfer_size_mismatch_error());
            }

            let now_meta = remote_transfer_metadata(&sftp, &target_path).await?;
            if now_meta.as_ref().is_some_and(|meta| meta.is_dir()) {
                return Err(transfer_io_error(
                    "SFTP_TARGET_IS_DIRECTORY",
                    "errors.sftpFailed",
                ));
            }
            let overwritten = now_meta.is_some();
            if overwritten && !overwrite {
                return Err(transfer_conflict_error());
            }

            atomic_commit_remote_file(&sftp, &staging_path, &target_path, overwritten && overwrite)
                .await?;
            if let Ok(mut guard) = staging_cleanup.lock() {
                *guard = None;
            }

            Ok(McpUploadResult {
                session_id: session_id.to_owned(),
                local_path: crate::normalize_local_display_path(local_path),
                remote_path: target_path,
                bytes_uploaded: total_written,
                overwritten,
                duration_ms: u64::try_from(started_at.elapsed().as_millis()).unwrap_or(u64::MAX),
            })
        };

        let result = match tokio::time::timeout(timeout, upload_future).await {
            Ok(outcome) => outcome,
            Err(_) => Err(transfer_io_error("MCP_UPLOAD_TIMEOUT", "errors.sftpFailed")),
        };

        if result.is_err() {
            let leftover = staging_cleanup
                .lock()
                .ok()
                .and_then(|mut guard| guard.take());
            if let Some(staging_path) = leftover {
                let _ =
                    tokio::time::timeout(Duration::from_secs(3), sftp.remove_file(staging_path))
                        .await;
            }
        }
        let _ = sftp.close().await;
        result
    }

    pub async fn create_external_open_copy(
        &self,
        session_id: &str,
        remote_path: &str,
        cache_directory: &std::path::Path,
    ) -> Result<PathBuf, AppError> {
        if remote_path.is_empty()
            || remote_path.contains('\0')
            || remote_path.split('/').any(|component| component == "..")
        {
            return Err(invalid_remote_path_error());
        }
        let session = self.session_handle(session_id).await?;
        let sftp = session
            .open_sftp()
            .await
            .map_err(|error| ssh_error(&error))?;
        let mut temporary_for_cleanup = None;
        let result = async {
            let metadata = sftp
                .symlink_metadata(remote_path)
                .await
                .map_err(|_| external_open_error())?;
            if metadata.is_symlink() || !metadata.is_regular() {
                return Err(sftp_preview_error(
                    "SFTP_PREVIEW_UNSUPPORTED",
                    "errors.sftpPreviewUnsupported",
                ));
            }
            if metadata
                .size
                .is_some_and(|size| size > EXTERNAL_OPEN_MAX_BYTES)
            {
                return Err(external_open_too_large_error());
            }

            tokio::fs::create_dir_all(cache_directory)
                .await
                .map_err(|_| external_open_error())?;
            let file_id = uuid::Uuid::new_v4();
            let extension = remote_path
                .rsplit('/')
                .next()
                .and_then(|name| name.rsplit_once('.').map(|(_, extension)| extension))
                .filter(|extension| {
                    !extension.is_empty()
                        && extension.len() <= 16
                        && extension
                            .chars()
                            .all(|character| character.is_ascii_alphanumeric())
                })
                .map(|extension| format!(".{extension}"))
                .unwrap_or_default();
            let temporary_path = cache_directory.join(format!(".filex-open-{file_id}.part"));
            let final_path = cache_directory.join(format!("filex-open-{file_id}{extension}"));
            temporary_for_cleanup = Some(temporary_path.clone());

            let mut local = tokio::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temporary_path)
                .await
                .map_err(|_| external_open_error())?;
            let remote = match sftp.open(remote_path.to_owned()).await {
                Ok(remote) => remote,
                Err(_) => {
                    drop(local);
                    return Err(external_open_error());
                }
            };
            let mut bounded_remote = remote.take(EXTERNAL_OPEN_MAX_BYTES + 1);
            let copy_result = copy(&mut bounded_remote, &mut local).await;
            let remote = bounded_remote.into_inner();
            let close_result = remote.close().await;
            let bytes = copy_result.map_err(|_| external_open_error())?;
            close_result.map_err(|_| external_open_error())?;
            if bytes > EXTERNAL_OPEN_MAX_BYTES {
                return Err(external_open_too_large_error());
            }
            local.flush().await.map_err(|_| external_open_error())?;
            local.sync_all().await.map_err(|_| external_open_error())?;
            drop(local);
            tokio::fs::rename(&temporary_path, &final_path)
                .await
                .map_err(|_| external_open_error())?;
            temporary_for_cleanup = None;
            Ok(final_path)
        }
        .await;
        if let Some(temporary_path) = temporary_for_cleanup {
            let _ = tokio::fs::remove_file(temporary_path).await;
        }
        let _ = sftp.close().await;
        result
    }

    pub(crate) async fn create_external_edit_copy(
        &self,
        session_id: &str,
        remote_path: &str,
        cache_directory: &std::path::Path,
    ) -> Result<ExternalEditCopy, AppError> {
        let path = self
            .create_external_open_copy(session_id, remote_path, cache_directory)
            .await?;
        let local = read_external_edit_local(&path, None).await;
        match local {
            Ok((bytes, revision)) => Ok(ExternalEditCopy {
                path,
                revision,
                bytes: bytes.len() as u64,
            }),
            Err(error) => {
                let _ = tokio::fs::remove_file(path).await;
                Err(error)
            }
        }
    }

    pub(crate) async fn sync_external_edit_file(
        &self,
        session_id: &str,
        remote_path: &str,
        local_path: &std::path::Path,
        last_local_revision: &str,
        expected_remote_revision: &str,
    ) -> Result<ExternalEditUpload, AppError> {
        if remote_path.is_empty()
            || remote_path.contains('\0')
            || remote_path.split('/').any(|component| component == "..")
        {
            return Err(invalid_remote_path_error());
        }
        let operation = async {
            let (local_bytes, local_revision) =
                read_external_edit_local(local_path, Some(last_local_revision)).await?;
            if local_revision == last_local_revision {
                return Ok(ExternalEditUpload {
                    revision: local_revision,
                    bytes: local_bytes.len() as u64,
                    uploaded: false,
                });
            }
            let session = self.session_handle(session_id).await?;
            let sftp = session
                .open_sftp()
                .await
                .map_err(|error| ssh_error(&error))?;
            let result = async {
                let (remote_revision, metadata) =
                    read_external_edit_remote(&sftp, remote_path).await?;
                if remote_revision != expected_remote_revision {
                    return Err(external_edit_remote_changed_error());
                }
                if local_revision == remote_revision {
                    return Ok(ExternalEditUpload {
                        revision: remote_revision,
                        bytes: local_bytes.len() as u64,
                        uploaded: false,
                    });
                }
                replace_external_edit_remote(
                    &sftp,
                    remote_path,
                    &metadata,
                    &local_bytes,
                    expected_remote_revision,
                )
                .await
            }
            .await;
            let _ = sftp.close().await;
            result
        };
        match tokio::time::timeout(
            Duration::from_secs(EXTERNAL_EDIT_SYNC_TIMEOUT_SECONDS),
            operation,
        )
        .await
        {
            Ok(result) => result,
            Err(_) => Err(external_edit_sync_error()),
        }
    }

    pub async fn save_remote_text(
        &self,
        session_id: &str,
        path: &str,
        content: &str,
        expected_revision: &str,
        encoding_label: Option<&str>,
    ) -> Result<RemoteTextSaveResult, AppError> {
        validate_remote_delete_path(path)?;
        if content.len() > REMOTE_TEXT_PREVIEW_MAX_BYTES as usize {
            return Err(sftp_preview_too_large_error());
        }
        if !is_supported_preview_text(content) {
            return Err(sftp_preview_encoding_error());
        }
        let selected_encoding = encoding_label.unwrap_or("utf-8");
        let encoded_bytes = crate::text_encoding::encode_text_lossless(content, selected_encoding)?;
        if encoded_bytes.len() > REMOTE_TEXT_PREVIEW_MAX_BYTES as usize {
            return Err(sftp_preview_too_large_error());
        }
        let session = self.session_handle(session_id).await?;
        let sftp = session
            .open_sftp()
            .await
            .map_err(|error| ssh_error(&error))?;
        let result = async {
            let metadata = sftp
                .symlink_metadata(path)
                .await
                .map_err(|_| sftp_save_error())?;
            if metadata.is_symlink() || !metadata.is_regular() {
                return Err(sftp_preview_error(
                    "SFTP_PREVIEW_UNSUPPORTED",
                    "errors.sftpPreviewUnsupported",
                ));
            }

            let current = read_bounded_remote_text(&sftp, path, selected_encoding).await?;
            if current.revision != expected_revision {
                return Err(sftp_preview_conflict_error());
            }

            let (parent_path, source_name) = split_remote_parent(path)?;
            let parent = sftp
                .canonicalize(parent_path)
                .await
                .map_err(|_| sftp_save_error())?;
            let source_path = join_remote_path(&parent, source_name);
            let temporary_path =
                join_remote_path(&parent, &format!(".filex-part-{}", uuid::Uuid::new_v4()));
            let backup_path = join_remote_path(
                &parent,
                &format!(".filex-recovery-{}", uuid::Uuid::new_v4()),
            );

            let mut temporary = sftp
                .open_with_flags(
                    temporary_path.clone(),
                    OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE,
                )
                .await
                .map_err(|_| sftp_save_error())?;
            if temporary.write_all(&encoded_bytes).await.is_err() {
                let _ = temporary.close().await;
                let _ = sftp.remove_file(temporary_path).await;
                return Err(sftp_save_error());
            }
            let flush_failed = temporary.shutdown().await.is_err();
            let close_failed = temporary.close().await.is_err();
            if flush_failed || close_failed {
                let _ = sftp.remove_file(temporary_path).await;
                return Err(sftp_save_error());
            }
            if let Some(permissions) = metadata.permissions {
                let mut replacement_metadata = FileAttributes::empty();
                replacement_metadata.permissions = Some(permissions);
                if sftp
                    .set_metadata(temporary_path.clone(), replacement_metadata)
                    .await
                    .is_err()
                {
                    let _ = sftp.remove_file(temporary_path).await;
                    return Err(sftp_save_error());
                }
            }
            let latest =
                match read_bounded_remote_text(&sftp, &source_path, selected_encoding).await {
                    Ok(latest) => latest,
                    Err(error) => {
                        let _ = sftp.remove_file(temporary_path.clone()).await;
                        return Err(error);
                    }
                };
            if latest.revision != expected_revision {
                let _ = sftp.remove_file(temporary_path).await;
                return Err(sftp_preview_conflict_error());
            }

            if sftp
                .rename(source_path.clone(), backup_path.clone())
                .await
                .is_err()
            {
                let _ = sftp.remove_file(temporary_path).await;
                if sftp.symlink_metadata(backup_path.clone()).await.is_ok() {
                    return Err(sftp_save_rollback_error(&backup_path));
                }
                return Err(sftp_save_error());
            }

            match read_bounded_remote_text(&sftp, &backup_path, selected_encoding).await {
                Ok(backed_up) if backed_up.revision == expected_revision => {}
                backed_up_result => {
                    if sftp
                        .rename(backup_path.clone(), source_path.clone())
                        .await
                        .is_err()
                    {
                        let _ = sftp.remove_file(temporary_path).await;
                        return Err(sftp_save_rollback_error(&backup_path));
                    }
                    let _ = sftp.remove_file(temporary_path).await;
                    return match backed_up_result {
                        Ok(_) => Err(sftp_preview_conflict_error()),
                        Err(error) => Err(error),
                    };
                }
            }

            if sftp.symlink_metadata(source_path.clone()).await.is_ok() {
                let _ = sftp.remove_file(temporary_path).await;
                return Err(sftp_save_target_appeared_error(&backup_path));
            }

            if sftp
                .rename(temporary_path.clone(), source_path.clone())
                .await
                .is_err()
            {
                if sftp
                    .rename(backup_path.clone(), source_path.clone())
                    .await
                    .is_err()
                {
                    let _ = sftp.remove_file(temporary_path).await;
                    return Err(sftp_save_rollback_error(&backup_path));
                }
                let _ = sftp.remove_file(temporary_path).await;
                return Err(sftp_save_error());
            }

            let revision = text_revision(content.as_bytes());
            let recovery_copy_path = if sftp.remove_file(backup_path.clone()).await.is_err() {
                Some(backup_path)
            } else {
                None
            };
            Ok(RemoteTextSaveResult {
                path: path.to_owned(),
                bytes: u32::try_from(content.len()).unwrap_or(REMOTE_TEXT_PREVIEW_MAX_BYTES),
                revision,
                recovery_copy_path,
            })
        }
        .await;
        let _ = sftp.close().await;
        result
    }

    pub async fn delete_remote_entry(&self, session_id: &str, path: &str) -> Result<(), AppError> {
        validate_remote_delete_path(path)?;
        let session = self.session_handle(session_id).await?;
        let sftp = session
            .open_sftp()
            .await
            .map_err(|error| ssh_error(&error))?;
        let result = async {
            let metadata = sftp
                .symlink_metadata(path)
                .await
                .map_err(|_| remote_delete_error())?;
            if metadata.is_symlink() || metadata.is_regular() {
                sftp.remove_file(path)
                    .await
                    .map_err(|_| remote_delete_error())
            } else if metadata.is_dir() {
                sftp.remove_dir(path)
                    .await
                    .map_err(|_| remote_delete_error())
            } else {
                Err(remote_delete_error())
            }
        }
        .await;
        let _ = sftp.close().await;
        result
    }

    pub async fn create_remote_directory(
        &self,
        session_id: &str,
        parent_path: &str,
        name: &str,
    ) -> Result<(), AppError> {
        validate_remote_directory_name(parent_path, name)?;
        let session = self.session_handle(session_id).await?;
        let sftp = session
            .open_sftp()
            .await
            .map_err(|error| ssh_error(&error))?;
        let result = async {
            let parent = sftp
                .canonicalize(parent_path)
                .await
                .map_err(|_| remote_create_directory_error())?;
            let path = if parent == "/" {
                format!("/{name}")
            } else {
                format!("{}/{name}", parent.trim_end_matches('/'))
            };
            sftp.create_dir(path)
                .await
                .map_err(|_| remote_create_directory_error())
        }
        .await;
        let _ = sftp.close().await;
        result
    }

    pub async fn rename_remote_entry(
        &self,
        session_id: &str,
        source_path: &str,
        target_name: &str,
    ) -> Result<(), AppError> {
        validate_remote_delete_path(source_path)?;
        validate_remote_directory_name(".", target_name)?;
        let session = self.session_handle(session_id).await?;
        let sftp = session
            .open_sftp()
            .await
            .map_err(|error| ssh_error(&error))?;
        let result = async {
            let trimmed = source_path.trim_end_matches('/');
            let (parent_path, source_name) = match trimmed.rsplit_once('/') {
                Some(("", name)) => ("/", name),
                Some((parent, name)) => (parent, name),
                None => (".", trimmed),
            };
            if source_name == target_name {
                return Ok(());
            }
            let parent = sftp
                .canonicalize(parent_path)
                .await
                .map_err(|_| remote_rename_error())?;
            let source = if parent == "/" {
                format!("/{source_name}")
            } else {
                format!("{}/{source_name}", parent.trim_end_matches('/'))
            };
            let target = if parent == "/" {
                format!("/{target_name}")
            } else {
                format!("{}/{target_name}", parent.trim_end_matches('/'))
            };
            sftp.symlink_metadata(source.clone())
                .await
                .map_err(|_| remote_rename_error())?;
            sftp.rename(source, target)
                .await
                .map_err(|_| remote_rename_error())
        }
        .await;
        let _ = sftp.close().await;
        result
    }

    pub async fn move_remote_entry(
        &self,
        session_id: &str,
        source_path: &str,
        target_directory: &str,
    ) -> Result<(), AppError> {
        validate_remote_delete_path(source_path)?;
        if target_directory.is_empty()
            || target_directory.len() > 4_096
            || target_directory.contains('\0')
            || target_directory
                .split('/')
                .any(|component| component == "..")
        {
            return Err(invalid_remote_path_error());
        }
        let session = self.session_handle(session_id).await?;
        let sftp = session
            .open_sftp()
            .await
            .map_err(|error| ssh_error(&error))?;
        let result = async {
            let trimmed = source_path.trim_end_matches('/');
            let (source_parent_path, source_name) = match trimmed.rsplit_once('/') {
                Some(("", name)) => ("/", name),
                Some((parent, name)) => (parent, name),
                None => (".", trimmed),
            };
            let source_parent = sftp
                .canonicalize(source_parent_path)
                .await
                .map_err(|_| remote_move_error())?;
            let destination_parent = sftp
                .canonicalize(target_directory)
                .await
                .map_err(|_| remote_move_error())?;
            let destination_metadata = sftp
                .metadata(destination_parent.clone())
                .await
                .map_err(|_| remote_move_error())?;
            if !destination_metadata.is_dir() {
                return Err(remote_move_error());
            }
            let source = if source_parent == "/" {
                format!("/{source_name}")
            } else {
                format!("{}/{source_name}", source_parent.trim_end_matches('/'))
            };
            let target = if destination_parent == "/" {
                format!("/{source_name}")
            } else {
                format!("{}/{source_name}", destination_parent.trim_end_matches('/'))
            };
            if target.len() > 4_096 || source == target {
                return Err(remote_move_error());
            }
            let source_metadata = sftp
                .symlink_metadata(source.clone())
                .await
                .map_err(|_| remote_move_error())?;
            if !source_metadata.is_regular()
                && !source_metadata.is_dir()
                && !source_metadata.is_symlink()
            {
                return Err(remote_move_error());
            }
            if source_metadata.is_dir()
                && !source_metadata.is_symlink()
                && (destination_parent == source
                    || destination_parent
                        .starts_with(&format!("{}/", source.trim_end_matches('/'))))
            {
                return Err(invalid_remote_path_error());
            }
            if remote_entry_exists(&sftp, target.clone()).await? {
                return Err(remote_move_target_exists_error());
            }
            sftp.rename(source, target)
                .await
                .map_err(|_| remote_move_error())
        }
        .await;
        let _ = sftp.close().await;
        result
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn copy_remote_entry(
        &self,
        session_id: &str,
        source_path: &str,
        target_directory: &str,
        target_name: &str,
        auto_rename: bool,
        copy_suffix: Option<&str>,
        copy_control: &CopyOperationControl,
    ) -> Result<String, AppError> {
        copy_control.check_cancelled()?;
        validate_remote_delete_path(source_path)?;
        validate_remote_directory_name(target_directory, target_name)?;
        if source_path.len() > 4_096 || target_directory.len() > 4_096 {
            return Err(invalid_remote_path_error());
        }
        let suffix = copy_suffix
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("copy");

        let session = self.session_handle(session_id).await?;
        let sftp = tokio::time::timeout(Duration::from_secs(8), session.open_sftp())
            .await
            .map_err(|_| remote_copy_timeout_error())?
            .map_err(|error| ssh_error(&error))?;
        let mut temporary_for_cleanup: Option<(String, bool)> = None;
        let operation = async {
            let (source_parent_path, source_name) = split_remote_parent(source_path)?;
            let source_parent = sftp
                .canonicalize(source_parent_path)
                .await
                .map_err(|_| remote_copy_error())?;
            let source = join_remote_path(&source_parent, source_name);
            let source_metadata = sftp
                .symlink_metadata(source.clone())
                .await
                .map_err(|_| remote_copy_error())?;
            if source_metadata.is_symlink() {
                return Err(remote_copy_unsupported_error());
            }
            if source_metadata.is_dir() {
                let source = sftp
                    .canonicalize(source.clone())
                    .await
                    .map_err(|_| remote_copy_error())?;
                let directory_reader = session
                    .open_sftp_directory_reader()
                    .await
                    .map_err(|_| remote_copy_error())?;
                let scan_result =
                    scan_remote_transfer_tree(&directory_reader, &source, None, Some(copy_control))
                        .await;
                let reader_close_result = directory_reader.close();
                let entries = scan_result?;
                reader_close_result.map_err(|_| remote_copy_error())?;
                let known_size = entries
                    .iter()
                    .filter(|entry| !entry.is_directory)
                    .filter_map(|entry| entry.size)
                    .try_fold(0_u64, |total, size| {
                        total
                            .checked_add(size)
                            .ok_or_else(remote_copy_too_large_error)
                    })?;
                if known_size > REMOTE_COPY_MAX_BYTES {
                    return Err(remote_copy_too_large_error());
                }

                let destination_parent = sftp
                    .canonicalize(target_directory)
                    .await
                    .map_err(|_| remote_copy_error())?;
                let destination_metadata = sftp
                    .metadata(destination_parent.clone())
                    .await
                    .map_err(|_| remote_copy_error())?;
                if !destination_metadata.is_dir() {
                    return Err(remote_copy_error());
                }
                if remote_path_is_same_or_child(&destination_parent, &source) {
                    return Err(remote_copy_unsupported_error());
                }
                let mut current_attempt = 0_usize;
                let mut final_name = resolve_remote_copy_target_name(
                    &sftp,
                    &destination_parent,
                    target_name,
                    true,
                    auto_rename,
                    suffix,
                    &mut current_attempt,
                )
                .await?;
                let mut target = join_remote_path(&destination_parent, &final_name);
                let temporary_path = join_remote_path(
                    &destination_parent,
                    &format!(".filex-copy-{}", uuid::Uuid::new_v4()),
                );
                if temporary_path.len() > 4_096 {
                    return Err(invalid_remote_path_error());
                }
                sftp.create_dir(temporary_path.clone())
                    .await
                    .map_err(|_| remote_copy_error())?;
                temporary_for_cleanup = Some((temporary_path.clone(), true));

                for entry in entries.iter().filter(|entry| entry.is_directory) {
                    copy_control.check_cancelled()?;
                    let target_path =
                        remote_transfer_child_path(&temporary_path, &entry.relative_path);
                    if target_path.len() > 4_096 {
                        return Err(invalid_remote_path_error());
                    }
                    sftp.create_dir(target_path)
                        .await
                        .map_err(|_| remote_copy_error())?;
                }
                let mut copied_total = 0_u64;
                for entry in entries.iter().filter(|entry| !entry.is_directory) {
                    copy_control.check_cancelled()?;
                    let source_metadata = remote_transfer_metadata(&sftp, &entry.remote_path)
                        .await?
                        .ok_or_else(remote_copy_error)?;
                    if source_metadata.is_symlink() || !source_metadata.is_regular() {
                        return Err(remote_copy_unsupported_error());
                    }
                    let target_path =
                        remote_transfer_child_path(&temporary_path, &entry.relative_path);
                    if target_path.len() > 4_096 {
                        return Err(invalid_remote_path_error());
                    }
                    let source_file = sftp
                        .open(entry.remote_path.clone())
                        .await
                        .map_err(|_| remote_copy_error())?;
                    let mut target_file = sftp
                        .open_with_flags(
                            target_path.clone(),
                            OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE,
                        )
                        .await
                        .map_err(|_| remote_copy_error())?;
                    let remaining = REMOTE_COPY_MAX_BYTES.saturating_sub(copied_total);
                    let mut bounded_source = source_file.take(remaining.saturating_add(1));
                    let copy_result = copy_stream_cancellable(
                        &mut bounded_source,
                        &mut target_file,
                        copy_control.cancellation_token(),
                    )
                    .await;
                    let source_file = bounded_source.into_inner();
                    let source_close_failed = source_file.close().await.is_err();
                    let target_flush_failed = target_file.shutdown().await.is_err();
                    let target_close_failed = target_file.close().await.is_err();
                    let copied = match copy_result {
                        Ok(bytes)
                            if bytes <= remaining
                                && !source_close_failed
                                && !target_flush_failed
                                && !target_close_failed =>
                        {
                            bytes
                        }
                        Ok(bytes) if bytes > remaining => return Err(remote_copy_too_large_error()),
                        Err(_) if copy_control.cancellation_token().is_cancelled() => {
                            return Err(transfer_cancelled_error());
                        }
                        _ => return Err(remote_copy_error()),
                    };
                    if let Some(permissions) = source_metadata.permissions {
                        let mut attributes = FileAttributes::empty();
                        attributes.permissions = Some(permissions);
                        sftp.set_metadata(target_path, attributes)
                            .await
                            .map_err(|_| remote_copy_error())?;
                    }
                    copied_total = copied_total
                        .checked_add(copied)
                        .ok_or_else(remote_copy_too_large_error)?;
                }
                for entry in entries.iter().rev().filter(|entry| entry.is_directory) {
                    if let Some(permissions) = entry.permissions {
                        let target_path =
                            remote_transfer_child_path(&temporary_path, &entry.relative_path);
                        let mut attributes = FileAttributes::empty();
                        attributes.permissions = Some(permissions);
                        sftp.set_metadata(target_path, attributes)
                            .await
                            .map_err(|_| remote_copy_error())?;
                    }
                }
                if let Some(permissions) = source_metadata.permissions {
                    let mut attributes = FileAttributes::empty();
                    attributes.permissions = Some(permissions);
                    sftp.set_metadata(temporary_path.clone(), attributes)
                        .await
                        .map_err(|_| remote_copy_error())?;
                }
                copy_control.begin_commit()?;
                if remote_entry_exists(&sftp, target.clone()).await? {
                    if !auto_rename {
                        return Err(remote_move_target_exists_error());
                    }
                    current_attempt += 1;
                    final_name = resolve_remote_copy_target_name(
                        &sftp,
                        &destination_parent,
                        target_name,
                        true,
                        true,
                        suffix,
                        &mut current_attempt,
                    )
                    .await?;
                    target = join_remote_path(&destination_parent, &final_name);
                }
                sftp.rename(temporary_path.clone(), target.clone())
                    .await
                    .map_err(|_| remote_copy_error())?;
                temporary_for_cleanup = None;
                return Ok(final_name);
            }
            if !source_metadata.is_regular() {
                return Err(remote_copy_unsupported_error());
            }
            if source_metadata
                .size
                .is_some_and(|size| size > REMOTE_COPY_MAX_BYTES)
            {
                return Err(remote_copy_too_large_error());
            }

            let destination_parent = sftp
                .canonicalize(target_directory)
                .await
                .map_err(|_| remote_copy_error())?;
            let destination_metadata = sftp
                .metadata(destination_parent.clone())
                .await
                .map_err(|_| remote_copy_error())?;
            if !destination_metadata.is_dir() {
                return Err(remote_copy_error());
            }
            let mut current_attempt = 0_usize;
            let mut final_name = resolve_remote_copy_target_name(
                &sftp,
                &destination_parent,
                target_name,
                false,
                auto_rename,
                suffix,
                &mut current_attempt,
            )
            .await?;
            let mut target = join_remote_path(&destination_parent, &final_name);

            let temporary_path = join_remote_path(
                &destination_parent,
                &format!(".filex-copy-{}.part", uuid::Uuid::new_v4()),
            );
            if temporary_path.len() > 4_096 {
                return Err(invalid_remote_path_error());
            }
            let source_file = sftp.open(source).await.map_err(|_| remote_copy_error())?;
            let mut temporary = sftp
                .open_with_flags(
                    temporary_path.clone(),
                    OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE,
                )
                .await
                .map_err(|_| remote_copy_error())?;
            temporary_for_cleanup = Some((temporary_path.clone(), false));

            let mut bounded_source = source_file.take(REMOTE_COPY_MAX_BYTES + 1);
            let copy_result = copy_stream_cancellable(
                &mut bounded_source,
                &mut temporary,
                copy_control.cancellation_token(),
            )
            .await;
            let source_file = bounded_source.into_inner();
            let source_close_failed = source_file.close().await.is_err();
            match copy_result {
                Ok(bytes) if bytes <= REMOTE_COPY_MAX_BYTES && !source_close_failed => {}
                Ok(bytes) if bytes > REMOTE_COPY_MAX_BYTES => {
                    let _ = temporary.close().await;
                    return Err(remote_copy_too_large_error());
                }
                Err(_) if copy_control.cancellation_token().is_cancelled() => {
                    let _ = temporary.close().await;
                    return Err(transfer_cancelled_error());
                }
                _ => {
                    let _ = temporary.close().await;
                    return Err(remote_copy_error());
                }
            }

            let flush_failed = temporary.shutdown().await.is_err();
            let close_failed = temporary.close().await.is_err();
            if flush_failed || close_failed {
                return Err(remote_copy_error());
            }
            if let Some(permissions) = source_metadata.permissions {
                let mut attributes = FileAttributes::empty();
                attributes.permissions = Some(permissions);
                if sftp
                    .set_metadata(temporary_path.clone(), attributes)
                    .await
                    .is_err()
                {
                    return Err(remote_copy_error());
                }
            }
            copy_control.begin_commit()?;
            if remote_entry_exists(&sftp, target.clone()).await? {
                if !auto_rename {
                    return Err(remote_move_target_exists_error());
                }
                current_attempt += 1;
                final_name = resolve_remote_copy_target_name(
                    &sftp,
                    &destination_parent,
                    target_name,
                    false,
                    true,
                    suffix,
                    &mut current_attempt,
                )
                .await?;
                target = join_remote_path(&destination_parent, &final_name);
            }
            if sftp
                .rename(temporary_path.clone(), target.clone())
                .await
                .is_err()
            {
                return match remote_entry_exists(&sftp, target).await {
                    Ok(true) => Err(remote_move_target_exists_error()),
                    Ok(false) => Err(remote_copy_error()),
                    Err(error) => Err(error),
                };
            }
            temporary_for_cleanup = None;
            Ok(final_name)
        };
        let result =
            match tokio::time::timeout(Duration::from_secs(REMOTE_COPY_TIMEOUT_SECONDS), operation)
                .await
            {
                Ok(result) => result,
                Err(_) => Err(remote_copy_timeout_error()),
            };
        if let Some((temporary_path, is_directory)) = temporary_for_cleanup {
            if is_directory {
                let _ = tokio::time::timeout(
                    Duration::from_secs(5),
                    remove_remote_tree(&session, &sftp, &temporary_path),
                )
                .await;
            } else {
                let _ =
                    tokio::time::timeout(Duration::from_secs(5), sftp.remove_file(temporary_path))
                        .await;
            }
        }
        let _ = tokio::time::timeout(Duration::from_secs(2), sftp.close()).await;
        result
    }

    pub fn prepare_transfer_with_destination(
        &self,
        task_id: &str,
        session_id: &str,
        destination_session_id: Option<&str>,
    ) -> Result<(), AppError> {
        if task_id.trim().is_empty()
            || session_id.trim().is_empty()
            || destination_session_id.is_some_and(|dest| dest.trim().is_empty())
        {
            return Err(transfer_control_transition_error());
        }
        let mut controls = self
            .transfer_controls
            .lock()
            .map_err(|_| session_lock_error())?;
        if controls.contains_key(task_id) {
            return Err(transfer_control_transition_error());
        }
        controls.insert(
            task_id.to_owned(),
            Arc::new(TransferControl::new(
                session_id.to_owned(),
                destination_session_id.map(str::to_owned),
            )),
        );
        Ok(())
    }

    pub fn finish_transfer(&self, task_id: &str) -> Result<(), AppError> {
        self.transfer_controls
            .lock()
            .map_err(|_| session_lock_error())?
            .remove(task_id);
        Ok(())
    }

    pub async fn prepare_transfer_resume_with_destination(
        &self,
        task_id: &str,
        session_id: &str,
        destination_session_id: Option<&str>,
    ) -> Result<bool, AppError> {
        let control = self
            .transfer_controls
            .lock()
            .map_err(|_| session_lock_error())?
            .get(task_id)
            .cloned();
        let Some(control) = control else {
            return Ok(false);
        };
        if control.matches_sessions(session_id, destination_session_id) {
            let state = control.state.lock().map_err(|_| session_lock_error())?;
            match *state {
                TransferExecutionState::Paused => return Ok(true),
                TransferExecutionState::Running | TransferExecutionState::Committing => {
                    return Err(transfer_control_transition_error());
                }
                TransferExecutionState::Interrupted
                | TransferExecutionState::Cancelled
                | TransferExecutionState::Finished => {}
            }
        } else if !control.is_terminal()? {
            control.interrupt()?;
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let still_registered = self
                .transfer_controls
                .lock()
                .map_err(|_| session_lock_error())?
                .contains_key(task_id);
            if !still_registered {
                return Ok(false);
            }
            if Instant::now() >= deadline {
                return Err(transfer_control_transition_error());
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    pub fn resume_transfer_control_with_destination(
        &self,
        task_id: &str,
        session_id: &str,
        destination_session_id: Option<&str>,
    ) -> Result<bool, AppError> {
        let control = self
            .transfer_controls
            .lock()
            .map_err(|_| session_lock_error())?
            .get(task_id)
            .cloned();
        let Some(control) = control else {
            return Ok(false);
        };
        if !control.matches_sessions(session_id, destination_session_id) {
            return Ok(false);
        }
        control.resume()?;
        Ok(true)
    }

    pub fn pause_transfer(&self, task_id: &str) -> Result<Option<u64>, AppError> {
        let control = self
            .transfer_controls
            .lock()
            .map_err(|_| session_lock_error())?
            .get(task_id)
            .cloned();
        let Some(control) = control else {
            return Ok(None);
        };
        control.pause()?;
        Ok(Some(control.bytes_transferred()))
    }

    pub fn transfer_bytes_transferred(&self, task_id: &str) -> u64 {
        self.transfer_controls
            .lock()
            .ok()
            .and_then(|controls| {
                controls
                    .get(task_id)
                    .map(|control| control.bytes_transferred())
            })
            .unwrap_or(0)
    }

    pub async fn remove_remote_staging_file(
        &self,
        session_id: &str,
        staging_path: &str,
    ) -> Result<(), AppError> {
        if staging_path.is_empty() || staging_path.contains('\0') {
            return Err(invalid_remote_path_error());
        }
        let session = {
            let connections = self.connections.lock().await;
            connections
                .get(session_id)
                .map(|connection| connection.session.clone())
                .ok_or_else(session_not_found_error)?
        };
        let sftp = session
            .open_sftp()
            .await
            .map_err(|error| ssh_error(&error))?;
        let remove_result = sftp
            .remove_file(staging_path.to_owned())
            .await
            .map_err(|_| transfer_io_error("SFTP_DELETE_FAILED", "errors.sftpFailed"));
        let _ = sftp.close().await;
        remove_result
    }

    pub async fn execute_transfer<F>(
        &self,
        session_id: &str,
        task: &TransferTask,
        on_event: F,
    ) -> Result<u64, AppError>
    where
        F: Fn(TransferRuntimeEvent) + Send + Sync,
    {
        let control = self
            .transfer_controls
            .lock()
            .map_err(|_| session_lock_error())?
            .get(&task.id)
            .cloned()
            .filter(|control| control.session_id == session_id)
            .ok_or_else(transfer_control_transition_error)?;
        let result = async {
            let session = {
                let connections = self.connections.lock().await;
                connections
                    .get(session_id)
                    .map(|connection| connection.session.clone())
                    .ok_or_else(session_not_found_error)?
            };
            let sftp = session
                .open_sftp()
                .await
                .map_err(|error| ssh_error(&error))?;
            let transfer_result = match task.direction {
                TransferDirection::Upload => {
                    upload(&session, &sftp, task, &control, &on_event).await
                }
                TransferDirection::Download => {
                    download(&sftp, &session, task, &control, &on_event).await
                }
                TransferDirection::RemoteToRemote => Err(transfer_control_transition_error()),
            };
            let _ = sftp.close().await;
            transfer_result
        }
        .await;
        control.finish()?;
        result
    }

    pub async fn execute_remote_archive_download<F>(
        &self,
        session_id: &str,
        remote_directory: &str,
        entry_names: &[String],
        task: &TransferTask,
        on_event: F,
    ) -> Result<u64, AppError>
    where
        F: Fn(TransferRuntimeEvent) + Send + Sync,
    {
        if task.direction != TransferDirection::Download {
            return Err(transfer_control_transition_error());
        }
        let command = build_remote_tar_command(remote_directory, entry_names)?;
        let control = self
            .transfer_controls
            .lock()
            .map_err(|_| session_lock_error())?
            .get(&task.id)
            .cloned()
            .filter(|control| control.matches_sessions(session_id, None))
            .ok_or_else(transfer_control_transition_error)?;

        let result = async {
            let target_path = std::path::PathBuf::from(&task.local_path);
            let exists = tokio::fs::try_exists(&target_path).await.unwrap_or(false);
            let destination_path = if exists {
                match task.conflict_policy {
                    ConflictPolicy::Ask => {
                        return Err(transfer_io_error(
                            "TRANSFER_CONFLICT",
                            "errors.transferConflict",
                        ));
                    }
                    ConflictPolicy::Skip => return Ok(0),
                    ConflictPolicy::Rename => unique_local_path(&target_path).await?,
                    ConflictPolicy::Overwrite => target_path,
                }
            } else {
                target_path
            };
            let parent = destination_path.parent().ok_or_else(|| {
                transfer_io_error("LOCAL_FILE_WRITE_FAILED", "errors.localFileWriteFailed")
            })?;
            tokio::fs::create_dir_all(parent).await.map_err(|_| {
                transfer_io_error("LOCAL_FILE_WRITE_FAILED", "errors.localFileWriteFailed")
            })?;
            let staging_path = parent.join(format!(
                ".filex-archive-{}.part",
                uuid::Uuid::new_v4().simple()
            ));

            let session = {
                let connections = self.connections.lock().await;
                connections
                    .get(session_id)
                    .map(|connection| connection.session.clone())
                    .ok_or_else(session_not_found_error)?
            };

            let (exec_control, mut exec_output) = session
                .open_exec_stream(&command)
                .await
                .map_err(|error| ssh_error(&error))?;

            let mut local_file = tokio::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .open(&staging_path)
                .await
                .map_err(|_| {
                    transfer_io_error("LOCAL_FILE_WRITE_FAILED", "errors.localFileWriteFailed")
                })?;

            const PROGRESS_INTERVAL: Duration = Duration::from_millis(250);
            let mut total_written = 0_u64;
            let mut reported_bytes = 0_u64;
            let mut last_reported_at = Instant::now();
            let mut exit_code: Option<u32> = None;

            let stream_result: Result<(), AppError> = async {
                loop {
                    control.wait_until_running().await?;
                    let event = tokio::select! {
                        event = exec_output.next() => event,
                        () = control.cancellation.cancelled() => {
                            let _ = exec_control.signal_kill().await;
                            let _ = exec_control.close().await;
                            return Err(control.cancellation_error());
                        }
                    };
                    match event {
                        filex_ssh::ExecStreamEvent::Stdout(chunk) => {
                            if !chunk.is_empty() {
                                local_file.write_all(&chunk).await.map_err(|_| {
                                    transfer_io_error(
                                        "LOCAL_FILE_WRITE_FAILED",
                                        "errors.localFileWriteFailed",
                                    )
                                })?;
                                total_written = total_written.saturating_add(chunk.len() as u64);
                                control.set_bytes_transferred(total_written);
                                if last_reported_at.elapsed() >= PROGRESS_INTERVAL {
                                    on_event(TransferRuntimeEvent::Progress {
                                        bytes_transferred: total_written,
                                        total_bytes: None,
                                    });
                                    reported_bytes = total_written;
                                    last_reported_at = Instant::now();
                                }
                            }
                        }
                        filex_ssh::ExecStreamEvent::Stderr(_) => {}
                        filex_ssh::ExecStreamEvent::ExitStatus(code) => {
                            exit_code = Some(code);
                        }
                        filex_ssh::ExecStreamEvent::ExitSignal { .. } => {
                            exit_code = Some(1);
                        }
                        filex_ssh::ExecStreamEvent::Eof => {}
                        filex_ssh::ExecStreamEvent::Closed => break,
                    }
                }
                local_file.flush().await.map_err(|_| {
                    transfer_io_error("LOCAL_FILE_WRITE_FAILED", "errors.localFileWriteFailed")
                })?;
                local_file.sync_all().await.map_err(|_| {
                    transfer_io_error("LOCAL_FILE_WRITE_FAILED", "errors.localFileWriteFailed")
                })?;
                if exit_code.unwrap_or(1) != 0 {
                    return Err(transfer_io_error(
                        "REMOTE_ARCHIVE_FAILED",
                        "errors.remoteArchiveFailed",
                    ));
                }
                Ok(())
            }
            .await;

            drop(local_file);
            if let Err(error) = stream_result {
                let _ = tokio::fs::remove_file(&staging_path).await;
                return Err(error);
            }

            if total_written != reported_bytes {
                control.set_bytes_transferred(total_written);
                on_event(TransferRuntimeEvent::Progress {
                    bytes_transferred: total_written,
                    total_bytes: Some(total_written),
                });
            }

            if destination_path.exists() && task.conflict_policy == ConflictPolicy::Overwrite {
                let _ = tokio::fs::remove_file(&destination_path).await;
            }
            if tokio::fs::rename(&staging_path, &destination_path)
                .await
                .is_err()
            {
                let _ = tokio::fs::remove_file(&staging_path).await;
                return Err(transfer_io_error(
                    "LOCAL_FILE_WRITE_FAILED",
                    "errors.localFileWriteFailed",
                ));
            }
            Ok(total_written)
        }
        .await;
        control.finish()?;
        result
    }

    pub async fn execute_remote_relay_transfer<F>(
        &self,
        session_id: &str,
        destination_session_id: &str,
        task: &TransferTask,
        on_event: F,
    ) -> Result<u64, AppError>
    where
        F: Fn(TransferRuntimeEvent) + Send + Sync,
    {
        if task.direction != TransferDirection::RemoteToRemote {
            return Err(transfer_control_transition_error());
        }
        let control = self
            .transfer_controls
            .lock()
            .map_err(|_| session_lock_error())?
            .get(&task.id)
            .cloned()
            .filter(|control| control.matches_sessions(session_id, Some(destination_session_id)))
            .ok_or_else(transfer_control_transition_error)?;
        let result = async {
            let (source_session, destination_session) = {
                let connections = self.connections.lock().await;
                let source = connections
                    .get(session_id)
                    .map(|connection| connection.session.clone())
                    .ok_or_else(session_not_found_error)?;
                let destination = connections
                    .get(destination_session_id)
                    .map(|connection| connection.session.clone())
                    .ok_or_else(session_not_found_error)?;
                (source, destination)
            };
            let source_sftp = source_session
                .open_sftp()
                .await
                .map_err(|error| ssh_error(&error))?;
            let destination_sftp = match destination_session.open_sftp().await {
                Ok(sftp) => sftp,
                Err(error) => {
                    let _ = source_sftp.close().await;
                    return Err(ssh_error(&error));
                }
            };
            let transfer_result = crate::remote_relay::relay_remote_to_remote(
                &source_session,
                &source_sftp,
                &destination_session,
                &destination_sftp,
                task,
                &control,
                &on_event,
            )
            .await;
            let _ = source_sftp.close().await;
            let _ = destination_sftp.close().await;
            transfer_result
        }
        .await;
        control.finish()?;
        result
    }

    pub async fn collect_monitor(
        &self,
        session_id: &str,
    ) -> Result<SystemMonitorSnapshot, AppError> {
        let session = {
            let connections = self.connections.lock().await;
            connections
                .get(session_id)
                .map(|connection| connection.session.clone())
                .ok_or_else(session_not_found_error)?
        };
        let windows_command = windows_monitor_command();
        let windows_output = session
            .execute_bounded(&windows_command, 64 * 1024, Duration::from_secs(8))
            .await
            .map_err(|error| ssh_error(&error))?;
        let windows_text = String::from_utf8_lossy(&windows_output.stdout);
        if windows_text
            .lines()
            .any(|line| line.trim() == "PLATFORM=WINDOWS")
        {
            if windows_output.exit_status.is_some_and(|status| status != 0) {
                return Err(monitor_probe_error());
            }
            return Ok(parse_monitor_probe(&windows_text, now_ms()?));
        }
        let output = session
            .execute_bounded(MONITOR_PROBE, 64 * 1024, Duration::from_secs(8))
            .await
            .map_err(|error| ssh_error(&error))?;
        if output.exit_status.is_some_and(|status| status != 0) {
            return Err(monitor_probe_error());
        }
        let text = String::from_utf8_lossy(&output.stdout);
        Ok(parse_monitor_probe(&text, now_ms()?))
    }

    pub async fn collect_process_snapshot(
        &self,
        session_id: &str,
        sort_by: ProcessSortBy,
    ) -> Result<ProcessSnapshot, AppError> {
        self.invalidate_process_snapshot(session_id)?;
        let session = {
            let connections = self.connections.lock().await;
            connections
                .get(session_id)
                .map(|connection| connection.session.clone())
                .ok_or_else(session_not_found_error)?
        };
        let windows_output = session
            .execute_bounded(
                &windows_process_command(sort_by),
                256 * 1024,
                Duration::from_secs(10),
            )
            .await
            .map_err(|error| ssh_error(&error))?;
        let windows_text = String::from_utf8_lossy(&windows_output.stdout);
        if windows_text
            .lines()
            .any(|line| line.trim() == "PLATFORM=WINDOWS")
        {
            if windows_output.exit_status.is_some_and(|status| status != 0) {
                return Err(process_probe_error());
            }
            let parsed = parse_windows_process_output(&windows_text)?;
            return self.save_process_snapshot(session_id, ProcessPlatform::Windows, parsed);
        }

        let output = session
            .execute_bounded(
                posix_process_probe(sort_by),
                256 * 1024,
                Duration::from_secs(12),
            )
            .await
            .map_err(|error| ssh_error(&error))?;
        if output.exit_status.is_some_and(|status| status != 0) {
            return Err(process_probe_error());
        }
        let text = String::from_utf8_lossy(&output.stdout);
        if text
            .lines()
            .any(|line| line.trim() == "PLATFORM=UNSUPPORTED")
        {
            self.invalidate_process_snapshot(session_id)?;
            return Ok(ProcessSnapshot {
                state: MonitorState::Unsupported,
                platform: None,
                collected_at_ms: now_ms()?,
                snapshot_id: None,
                processes: Vec::new(),
                truncated: false,
            });
        }
        let parsed = parse_posix_process_output(&text, now_ms()?)?;
        self.save_process_snapshot(session_id, ProcessPlatform::Posix, parsed)
    }

    pub async fn collect_network_snapshot(
        &self,
        session_id: &str,
    ) -> Result<NetworkSnapshot, AppError> {
        let session = self.session_handle(session_id).await?;
        let windows_output = session
            .execute_bounded(
                &windows_network_command(),
                256 * 1024,
                Duration::from_secs(12),
            )
            .await
            .map_err(|error| ssh_error(&error))?;
        let windows_text = String::from_utf8_lossy(&windows_output.stdout);
        if windows_text
            .lines()
            .any(|line| line.trim() == "PLATFORM=WINDOWS")
        {
            if windows_output.exit_status.is_some_and(|status| status != 0) {
                return Err(network_probe_error());
            }
            return parse_windows_network_output(&windows_text, now_ms()?);
        }

        let output = session
            .execute_bounded(
                NETWORK_INSPECTION_PROBE,
                256 * 1024,
                Duration::from_secs(12),
            )
            .await
            .map_err(|error| ssh_error(&error))?;
        if output.exit_status.is_some_and(|status| status != 0) {
            return Err(network_probe_error());
        }
        let text = String::from_utf8_lossy(&output.stdout);
        parse_linux_network_output(&text, now_ms()?)
    }

    pub async fn collect_docker_snapshot(
        &self,
        session_id: &str,
    ) -> Result<DockerSnapshot, AppError> {
        let session = self.session_handle(session_id).await?;
        let output = session
            .execute_bounded(
                DOCKER_SNAPSHOT_PROBE,
                DOCKER_PROBE_OUTPUT_BYTES,
                Duration::from_secs(12),
            )
            .await
            .map_err(|error| ssh_error(&error))?;
        let text = String::from_utf8_lossy(&output.stdout);
        if !text.lines().any(|line| line.starts_with("DOCKER="))
            && output.exit_status.is_some_and(|status| status != 0)
        {
            return Ok(DockerSnapshot {
                availability: DockerAvailability::Unsupported,
                collected_at_ms: now_ms()?,
                server_version: None,
                containers: Vec::new(),
                images: Vec::new(),
                truncated: false,
                detail_note: None,
            });
        }
        parse_docker_snapshot(&text, now_ms()?)
    }

    pub async fn collect_docker_logs(
        &self,
        session_id: &str,
        container_id: &str,
        tail_lines: Option<u32>,
    ) -> Result<DockerLogsSnapshot, AppError> {
        let command = docker_logs_command(container_id, tail_lines)?;
        let session = self.session_handle(session_id).await?;
        let output = session
            .execute_bounded(&command, DOCKER_LOGS_OUTPUT_BYTES, Duration::from_secs(10))
            .await
            .map_err(|error| ssh_error(&error))?;
        if output.exit_status.is_some_and(|status| status != 0) {
            return Err(docker_probe_error());
        }
        let text = String::from_utf8_lossy(&output.stdout);
        Ok(parse_docker_logs(container_id.trim().to_owned(), &text))
    }

    pub async fn run_docker_container_action(
        &self,
        session_id: &str,
        container_id: &str,
        action: DockerContainerAction,
    ) -> Result<(), AppError> {
        let command = docker_action_command(container_id, action)?;
        let session = self.session_handle(session_id).await?;
        let output = session
            .execute_bounded(&command, 16 * 1024, Duration::from_secs(20))
            .await
            .map_err(|error| ssh_error(&error))?;
        if output.exit_status.is_some_and(|status| status != 0) {
            return Err(docker_action_error());
        }
        Ok(())
    }

    pub async fn collect_ops_snapshot(
        &self,
        session_id: &str,
        category: OpsCategory,
    ) -> Result<OpsSnapshot, AppError> {
        let session = self.session_handle(session_id).await?;
        let output = session
            .execute_bounded(
                ops_probe_command(category),
                OPS_PROBE_OUTPUT_BYTES,
                Duration::from_secs(10),
            )
            .await
            .map_err(|error| ssh_error(&error))?;
        let text = String::from_utf8_lossy(&output.stdout);
        if !text.lines().any(|line| line.trim() == "OPS_PLATFORM=POSIX")
            && output.exit_status.is_some_and(|status| status != 0)
        {
            return Ok(OpsSnapshot {
                state: MonitorState::Unsupported,
                collected_at_ms: now_ms()?,
                category,
                hostname: None,
                kernel: None,
                os_release: None,
                sections: Vec::new(),
            });
        }
        parse_ops_snapshot(category, &text, now_ms()?)
    }

    pub async fn execute_assistant_command(
        &self,
        session_id: &str,
        expected_generation: u64,
        command: &str,
        max_output_bytes: usize,
        timeout: Duration,
    ) -> Result<(Option<u32>, String, String, bool, u64), AppError> {
        {
            let machines = self.machines.lock().map_err(|_| session_lock_error())?;
            let machine = machines
                .get(session_id)
                .ok_or_else(session_not_found_error)?;
            let summary = machine.summary();
            if summary.state != SessionState::Connected || summary.generation != expected_generation
            {
                return Err(AppError {
                    code: "SESSION_STALE".to_owned(),
                    message_key: "errors.sessionNotConnected".to_owned(),
                    retryable: false,
                    remote_state: RemoteState::Unchanged,
                    field: None,
                });
            }
        }
        let session = self.session_handle(session_id).await?;
        let started = std::time::Instant::now();
        let output = session
            .execute_bounded(command, max_output_bytes, timeout)
            .await
            .map_err(|error| ssh_error(&error))?;
        let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let truncated = output.stdout.len().saturating_add(output.stderr.len()) >= max_output_bytes;
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        Ok((output.exit_status, stdout, stderr, truncated, duration_ms))
    }

    pub async fn compare_file_checksums(
        &self,
        operation_id: &str,
        session_id: &str,
        local_path: &str,
        remote_path: &str,
    ) -> Result<FileChecksumComparison, AppError> {
        if !valid_checksum_operation_id(operation_id)
            || local_path.is_empty()
            || local_path.contains('\0')
            || remote_path.is_empty()
            || remote_path.contains('\0')
        {
            return Err(checksum_target_invalid_error());
        }
        let cancellation = CancellationToken::new();
        {
            let mut operations = self
                .checksum_cancellations
                .lock()
                .map_err(|_| session_lock_error())?;
            if operations.len() >= FILE_CHECKSUM_MAX_CONCURRENT
                || operations.contains_key(operation_id)
            {
                return Err(checksum_busy_error());
            }
            operations.insert(operation_id.to_owned(), cancellation.clone());
        }

        let operation = self.compare_file_checksums_inner(
            session_id,
            local_path,
            remote_path,
            cancellation.clone(),
        );
        tokio::pin!(operation);
        let deadline = tokio::time::sleep(Duration::from_secs(FILE_CHECKSUM_TIMEOUT_SECONDS));
        tokio::pin!(deadline);
        let result = tokio::select! {
            biased;
            () = cancellation.cancelled() => Err(checksum_cancelled_error()),
            result = &mut operation => result,
            () = &mut deadline => {
                cancellation.cancel();
                Err(checksum_timeout_error())
            }
        };
        if let Ok(mut operations) = self.checksum_cancellations.lock() {
            operations.remove(operation_id);
        }
        result
    }

    pub fn cancel_file_checksum(&self, operation_id: &str) -> Result<(), AppError> {
        if !valid_checksum_operation_id(operation_id) {
            return Err(checksum_target_invalid_error());
        }
        let operations = self
            .checksum_cancellations
            .lock()
            .map_err(|_| session_lock_error())?;
        operations
            .get(operation_id)
            .ok_or_else(checksum_not_running_error)?
            .cancel();
        Ok(())
    }

    async fn compare_file_checksums_inner(
        &self,
        session_id: &str,
        local_path: &str,
        remote_path: &str,
        cancellation: CancellationToken,
    ) -> Result<FileChecksumComparison, AppError> {
        let local_path = PathBuf::from(local_path);
        let local_path_metadata = tokio::fs::symlink_metadata(&local_path)
            .await
            .map_err(|_| checksum_read_error())?;
        if local_path_metadata.file_type().is_symlink() || !local_path_metadata.is_file() {
            return Err(checksum_target_unsupported_error());
        }
        if local_path_metadata.len() > FILE_CHECKSUM_MAX_BYTES {
            return Err(checksum_too_large_error());
        }
        let mut local_file = tokio::fs::File::open(&local_path)
            .await
            .map_err(|_| checksum_read_error())?;
        let local_before = local_file
            .metadata()
            .await
            .map_err(|_| checksum_read_error())?;
        if !local_before.is_file() {
            return Err(checksum_target_unsupported_error());
        }
        if local_metadata_changed(&local_path_metadata, &local_before) {
            return Err(checksum_target_changed_error());
        }
        if local_before.len() > FILE_CHECKSUM_MAX_BYTES {
            return Err(checksum_too_large_error());
        }
        let (local_sha256, local_bytes) = hash_reader(&mut local_file, &cancellation).await?;
        let local_after = local_file
            .metadata()
            .await
            .map_err(|_| checksum_read_error())?;
        let local_path_after = tokio::fs::symlink_metadata(&local_path)
            .await
            .map_err(|_| checksum_target_changed_error())?;
        if local_metadata_changed(&local_before, &local_after)
            || local_metadata_changed(&local_path_metadata, &local_path_after)
            || local_path_after.file_type().is_symlink()
            || !local_path_after.is_file()
            || local_bytes != local_before.len()
        {
            return Err(checksum_target_changed_error());
        }
        drop(local_file);

        let session = {
            let connections = self.connections.lock().await;
            connections
                .get(session_id)
                .map(|connection| connection.session.clone())
                .ok_or_else(session_not_found_error)?
        };
        let sftp = session
            .open_sftp()
            .await
            .map_err(|error| ssh_error(&error))?;
        let comparison = async {
            let remote_before = sftp
                .symlink_metadata(remote_path)
                .await
                .map_err(|_| checksum_read_error())?;
            if remote_before.is_symlink() || !remote_before.is_regular() {
                return Err(checksum_target_unsupported_error());
            }
            if remote_before
                .size
                .is_some_and(|size| size > FILE_CHECKSUM_MAX_BYTES)
            {
                return Err(checksum_too_large_error());
            }
            let mut remote_file = sftp
                .open(remote_path.to_owned())
                .await
                .map_err(|_| checksum_read_error())?;
            let remote_hash = hash_reader(&mut remote_file, &cancellation).await;
            let remote_close = remote_file.close().await;
            let (remote_sha256, remote_bytes) = remote_hash?;
            remote_close.map_err(|_| checksum_read_error())?;
            let remote_after = sftp
                .symlink_metadata(remote_path)
                .await
                .map_err(|_| checksum_target_changed_error())?;
            if remote_metadata_changed(&remote_before, &remote_after)
                || remote_after.is_symlink()
                || !remote_after.is_regular()
                || remote_before.size.is_some_and(|size| size != remote_bytes)
            {
                return Err(checksum_target_changed_error());
            }
            Ok(FileChecksumComparison {
                local_bytes,
                remote_bytes,
                equal: local_bytes == remote_bytes && local_sha256 == remote_sha256,
                local_sha256,
                remote_sha256,
            })
        }
        .await;
        let _ = sftp.close().await;
        comparison
    }

    pub async fn preview_directory_sync(
        &self,
        operation_id: &str,
        session_id: &str,
        local_root: &str,
        remote_root: &str,
    ) -> Result<DirectorySyncPreview, AppError> {
        if !valid_checksum_operation_id(operation_id)
            || local_root.is_empty()
            || local_root.len() > 4_096
            || local_root.contains('\0')
            || remote_root.is_empty()
            || remote_root.len() > 4_096
            || remote_root.contains('\0')
            || remote_root.split('/').any(|component| component == "..")
        {
            return Err(sync_preview_invalid_target_error());
        }

        let cancellation = CancellationToken::new();
        {
            let mut operations = self
                .sync_preview_cancellations
                .lock()
                .map_err(|_| session_lock_error())?;
            if !operations.is_empty() || operations.contains_key(operation_id) {
                return Err(sync_preview_busy_error());
            }
            operations.insert(operation_id.to_owned(), cancellation.clone());
        }

        let operation = self.preview_directory_sync_inner(
            session_id,
            local_root,
            remote_root,
            cancellation.clone(),
        );
        tokio::pin!(operation);
        let deadline = tokio::time::sleep(Duration::from_secs(DIRECTORY_SYNC_TIMEOUT_SECONDS));
        tokio::pin!(deadline);
        let result = tokio::select! {
            biased;
            () = cancellation.cancelled() => {
                let _ = (&mut operation).await;
                Err(sync_preview_cancelled_error())
            }
            result = &mut operation => result,
            () = &mut deadline => {
                cancellation.cancel();
                let _ = (&mut operation).await;
                Err(sync_preview_timeout_error())
            }
        };
        if let Ok(mut operations) = self.sync_preview_cancellations.lock() {
            operations.remove(operation_id);
        }
        result
    }

    pub fn cancel_directory_sync_preview(&self, operation_id: &str) -> Result<(), AppError> {
        if !valid_checksum_operation_id(operation_id) {
            return Err(sync_preview_invalid_target_error());
        }
        let operations = self
            .sync_preview_cancellations
            .lock()
            .map_err(|_| session_lock_error())?;
        operations
            .get(operation_id)
            .ok_or_else(sync_preview_not_running_error)?
            .cancel();
        Ok(())
    }

    async fn preview_directory_sync_inner(
        &self,
        session_id: &str,
        local_root: &str,
        remote_root: &str,
        cancellation: CancellationToken,
    ) -> Result<DirectorySyncPreview, AppError> {
        let requested_local_root = PathBuf::from(local_root);
        let local_root_metadata = tokio::select! {
            biased;
            () = cancellation.cancelled() => return Err(sync_preview_cancelled_error()),
            result = tokio::fs::symlink_metadata(&requested_local_root) => {
                result.map_err(|_| sync_preview_failed_error())?
            }
        };
        if local_root_metadata.file_type().is_symlink() || !local_root_metadata.is_dir() {
            return Err(sync_preview_unsupported_root_error());
        }
        let local_root = tokio::select! {
            biased;
            () = cancellation.cancelled() => return Err(sync_preview_cancelled_error()),
            result = tokio::fs::canonicalize(&requested_local_root) => {
                result.map_err(|_| sync_preview_failed_error())?
            }
        };
        if local_root.to_str().is_none() {
            return Err(sync_preview_path_unsupported_error());
        }
        let local_entries = scan_local_directory_tree(&local_root, &cancellation).await?;

        let session = {
            let connections = self.connections.lock().await;
            connections
                .get(session_id)
                .map(|connection| connection.session.clone())
                .ok_or_else(session_not_found_error)?
        };
        let sftp = tokio::select! {
            biased;
            () = cancellation.cancelled() => return Err(sync_preview_cancelled_error()),
            result = session.open_sftp() => result.map_err(|error| ssh_error(&error))?,
        };
        let directory_reader = tokio::select! {
            biased;
            () = cancellation.cancelled() => {
                let _ = sftp.close().await;
                return Err(sync_preview_cancelled_error());
            }
            result = session.open_sftp_directory_reader() => match result {
                Ok(reader) => reader,
                Err(error) => {
                    let _ = sftp.close().await;
                    return Err(ssh_error(&error));
                }
            },
        };
        let remote_result = async {
            let root_metadata = tokio::select! {
                biased;
                () = cancellation.cancelled() => return Err(sync_preview_cancelled_error()),
                result = sftp.symlink_metadata(remote_root) => {
                    result.map_err(|_| sync_preview_failed_error())?
                }
            };
            if root_metadata.is_symlink() || !root_metadata.is_dir() {
                return Err(sync_preview_unsupported_root_error());
            }
            let canonical_remote_root = tokio::select! {
                biased;
                () = cancellation.cancelled() => return Err(sync_preview_cancelled_error()),
                result = sftp.canonicalize(remote_root) => {
                    result.map_err(|_| sync_preview_failed_error())?
                }
            };
            if canonical_remote_root.len() > 4_096 {
                return Err(sync_preview_invalid_target_error());
            }

            let mut remote_entries = BTreeMap::new();
            let mut directories = vec![(canonical_remote_root, String::new(), 0_usize)];
            while let Some((directory_path, relative_parent, depth)) = directories.pop() {
                let remaining = DIRECTORY_SYNC_MAX_ENTRIES.saturating_sub(remote_entries.len());
                let entries = directory_reader
                    .read_dir_limited(&directory_path, remaining, cancellation.cancelled())
                    .await
                    .map_err(|error| match error {
                        SshError::DirectoryEntryLimit => sync_preview_limit_error(),
                        SshError::Cancelled => sync_preview_cancelled_error(),
                        _ => sync_preview_failed_error(),
                    })?;
                for entry in entries {
                    if cancellation.is_cancelled() {
                        return Err(sync_preview_cancelled_error());
                    }
                    let name = entry.name;
                    if name == "." || name == ".." {
                        continue;
                    }
                    if !valid_directory_sync_segment(&name) {
                        return Err(sync_preview_path_unsupported_error());
                    }
                    let relative_path = join_relative_sync_path(&relative_parent, &name);
                    if relative_path.len() > 4_096 {
                        return Err(sync_preview_limit_error());
                    }
                    if remote_entries.len() >= DIRECTORY_SYNC_MAX_ENTRIES {
                        return Err(sync_preview_limit_error());
                    }
                    let attributes = entry.attributes;
                    let kind = if attributes.is_symlink() {
                        DirectorySyncEntryKind::Symlink
                    } else if attributes.is_dir() {
                        DirectorySyncEntryKind::Directory
                    } else if attributes.is_regular() {
                        DirectorySyncEntryKind::File
                    } else {
                        DirectorySyncEntryKind::Special
                    };
                    let is_directory = kind == DirectorySyncEntryKind::Directory;
                    let size = if kind == DirectorySyncEntryKind::File {
                        attributes.size
                    } else {
                        None
                    };
                    let node = DirectorySyncNode {
                        kind,
                        size,
                        modified_at_ms: if size.is_some() {
                            attributes.mtime.map(|seconds| u64::from(seconds) * 1_000)
                        } else {
                            None
                        },
                    };
                    remote_entries.insert(relative_path.clone(), node);
                    if is_directory {
                        if depth >= DIRECTORY_SYNC_MAX_DEPTH {
                            return Err(sync_preview_limit_error());
                        }
                        let child_path = join_remote_directory_path(&directory_path, &name);
                        directories.push((child_path, relative_path, depth + 1));
                    }
                }
            }
            if cancellation.is_cancelled() {
                return Err(sync_preview_cancelled_error());
            }
            Ok(remote_entries)
        }
        .await;
        let _ = directory_reader.close();
        let _ = sftp.close().await;
        let remote_entries = remote_result?;
        if cancellation.is_cancelled() {
            return Err(sync_preview_cancelled_error());
        }

        let preview = compare_directory_sync_trees(local_entries, remote_entries);
        if cancellation.is_cancelled() {
            return Err(sync_preview_cancelled_error());
        }
        Ok(preview)
    }

    pub async fn terminate_remote_process(
        &self,
        session_id: &str,
        snapshot_id: &str,
        pid: u32,
        signal: ProcessSignal,
    ) -> Result<(), AppError> {
        if pid <= 1 {
            return Err(process_target_invalid_error());
        }
        let (platform, identity) = {
            let now = now_ms()?;
            let snapshots = self
                .process_snapshots
                .lock()
                .map_err(|_| session_lock_error())?;
            let snapshot = snapshots
                .get(session_id)
                .filter(|snapshot| snapshot.id == snapshot_id)
                .ok_or_else(process_snapshot_stale_error)?;
            if now.saturating_sub(snapshot.collected_at_ms) > 60_000 {
                return Err(process_snapshot_stale_error());
            }
            let identity = snapshot
                .identities
                .get(&pid)
                .cloned()
                .ok_or_else(process_snapshot_stale_error)?;
            (snapshot.platform.clone(), identity)
        };
        let command = match (&platform, &identity) {
            (
                ProcessPlatform::Posix,
                ProcessIdentity::Posix {
                    start_marker_hex,
                    name_marker_hex,
                },
            ) if is_hex_marker(start_marker_hex, 512)
                && is_hex_marker(name_marker_hex, 256)
                && !start_marker_hex.is_empty()
                && !name_marker_hex.is_empty() =>
            {
                posix_terminate_command(pid, start_marker_hex, name_marker_hex, signal)
            }
            (ProcessPlatform::Windows, ProcessIdentity::Windows { start_time_ticks })
                if *start_time_ticks > 0
                    && matches!(signal, ProcessSignal::Sigterm | ProcessSignal::Sigkill) =>
            {
                windows_terminate_command(pid, *start_time_ticks)
            }
            (ProcessPlatform::Windows, _) => return Err(process_target_invalid_error()),
            _ => return Err(process_snapshot_stale_error()),
        };
        self.invalidate_process_snapshot(session_id)?;
        let session = {
            let connections = self.connections.lock().await;
            connections
                .get(session_id)
                .map(|connection| connection.session.clone())
                .ok_or_else(session_not_found_error)?
        };
        let output = session
            .execute_bounded(&command, 8 * 1024, Duration::from_secs(8))
            .await
            .map_err(|error| ssh_error(&error))?;
        let text = String::from_utf8_lossy(&output.stdout);
        if text.lines().any(|line| {
            matches!(
                line.trim(),
                "PROCESS_IDENTITY_CHANGED" | "PROCESS_TARGET_MISSING"
            )
        }) {
            return Err(process_snapshot_stale_error());
        }
        if output.exit_status.is_some_and(|status| status != 0) {
            return Err(process_termination_error());
        }
        if text
            .lines()
            .any(|line| line.trim() == "PROCESS_SIGNAL_SENT")
        {
            return Ok(());
        }
        Err(process_termination_error())
    }

    fn save_process_snapshot(
        &self,
        session_id: &str,
        platform: ProcessPlatform,
        parsed: ParsedProcesses,
    ) -> Result<ProcessSnapshot, AppError> {
        let collected_at_ms = now_ms()?;
        let snapshot_id = uuid::Uuid::new_v4().to_string();
        let can_terminate = parsed.identities.keys().copied().collect::<HashSet<_>>();
        let processes = parsed
            .processes
            .into_iter()
            .map(|mut process| {
                process.can_terminate = can_terminate.contains(&process.pid);
                process
            })
            .collect();
        self.process_snapshots
            .lock()
            .map_err(|_| session_lock_error())?
            .insert(
                session_id.to_owned(),
                CachedProcessSnapshot {
                    id: snapshot_id.clone(),
                    platform: platform.clone(),
                    collected_at_ms,
                    identities: parsed.identities,
                },
            );
        Ok(ProcessSnapshot {
            state: MonitorState::Live,
            platform: Some(platform),
            collected_at_ms,
            snapshot_id: Some(snapshot_id),
            processes,
            truncated: parsed.truncated,
        })
    }

    async fn register_tunnel(
        &self,
        id: String,
        summary: Arc<Mutex<TunnelSummary>>,
        cancellation: CancellationToken,
    ) -> Result<(), AppError> {
        self.tunnels.lock().await.insert(
            id,
            TunnelRuntime {
                summary,
                cancellation,
            },
        );
        Ok(())
    }

    pub async fn start_local_tunnel(
        &self,
        input: CreateLocalTunnelInput,
    ) -> Result<TunnelSummary, AppError> {
        validate_tunnel_input(&input)?;
        let session_summary = self.summary(&input.session_id)?;
        if session_summary.profile_id != input.profile_id {
            return Err(session_not_found_error());
        }
        let session = self.session_handle(&input.session_id).await?;
        if matches!(&input.kind, TunnelKind::Remote) {
            return self.start_remote_tunnel(input, session).await;
        }
        let listener = TcpListener::bind((input.bind_host.as_str(), input.bind_port))
            .await
            .map_err(|_| tunnel_bind_error())?;
        let local_address = listener.local_addr().map_err(|_| tunnel_bind_error())?;
        let id = uuid::Uuid::new_v4().to_string();
        let summary = Arc::new(Mutex::new(TunnelSummary {
            id: id.clone(),
            session_id: input.session_id,
            profile_id: input.profile_id,
            name: input.name.trim().to_owned(),
            kind: input.kind.clone(),
            bind_host: local_address.ip().to_string(),
            bind_port: local_address.port(),
            target_host: input.target_host,
            target_port: input.target_port,
            state: TunnelState::Listening,
            last_error: None,
        }));
        let cancellation = CancellationToken::new();
        self.register_tunnel(id, summary.clone(), cancellation.clone())
            .await?;
        let worker_summary = summary.clone();
        tauri::async_runtime::spawn(async move {
            let mut accept_error = None;
            let mut active_connections = tokio::task::JoinSet::new();
            loop {
                let accepted = tokio::select! {
                    () = cancellation.cancelled() => break,
                    result = active_connections.join_next(), if !active_connections.is_empty() => {
                        let _ = result;
                        continue;
                    }
                    accepted = listener.accept() => accepted,
                };
                let (mut local, peer) = match accepted {
                    Ok(accepted) => accepted,
                    Err(_) => {
                        accept_error = Some(tunnel_accept_error());
                        break;
                    }
                };
                if active_connections.len() >= TUNNEL_MAX_CONNECTIONS {
                    continue;
                }
                let forwarded_session = session.clone();
                let (kind, target_host, target_port) = worker_summary
                    .lock()
                    .ok()
                    .map(|summary| {
                        (
                            summary.kind.clone(),
                            summary.target_host.clone(),
                            summary.target_port,
                        )
                    })
                    .unwrap_or((TunnelKind::Local, None, None));
                active_connections.spawn(async move {
                    match kind {
                        TunnelKind::Local => {
                            if let (Some(target_host), Some(target_port)) =
                                (target_host, target_port)
                            {
                                if let Ok(mut remote) = forwarded_session
                                    .open_direct_tcpip(
                                        &target_host,
                                        u32::from(target_port),
                                        &peer.ip().to_string(),
                                        u32::from(peer.port()),
                                    )
                                    .await
                                {
                                    let _ = copy_bidirectional(&mut local, &mut remote).await;
                                }
                            }
                        }
                        TunnelKind::Dynamic => {
                            let _ = serve_socks5(local, forwarded_session, peer).await;
                        }
                        TunnelKind::HttpConnect => {
                            let _ = serve_http_connect(local, forwarded_session, peer).await;
                        }
                        TunnelKind::Remote => {}
                    }
                });
            }
            drop(listener);
            active_connections.abort_all();
            while active_connections.join_next().await.is_some() {}
            if let Ok(mut summary) = worker_summary.lock() {
                if summary.state == TunnelState::Stopping {
                    summary.state = TunnelState::Stopped;
                    summary.last_error = None;
                } else if let Some(error) = accept_error {
                    summary.state = TunnelState::Failed;
                    summary.last_error = Some(error);
                }
            }
        });
        summary
            .lock()
            .map(|summary| summary.clone())
            .map_err(|_| session_lock_error())
    }

    async fn start_remote_tunnel(
        &self,
        input: CreateLocalTunnelInput,
        session: Arc<ConnectedSshSession>,
    ) -> Result<TunnelSummary, AppError> {
        let target_host = input
            .target_host
            .clone()
            .ok_or_else(tunnel_validation_error)?;
        let target_port = input.target_port.ok_or_else(tunnel_validation_error)?;
        let address = input.bind_host.clone();
        let (bound_port, mut forwarded_channels) = session
            .request_remote_forward(&address, input.bind_port)
            .await
            .map_err(|error| ssh_error(&error))?;
        let id = uuid::Uuid::new_v4().to_string();
        let summary = Arc::new(Mutex::new(TunnelSummary {
            id: id.clone(),
            session_id: input.session_id,
            profile_id: input.profile_id,
            name: input.name.trim().to_owned(),
            kind: TunnelKind::Remote,
            bind_host: input.bind_host.clone(),
            bind_port: bound_port,
            target_host: Some(target_host.clone()),
            target_port: Some(target_port),
            state: TunnelState::Listening,
            last_error: None,
        }));
        let cancellation = CancellationToken::new();
        if let Err(error) = self
            .register_tunnel(id, summary.clone(), cancellation.clone())
            .await
        {
            let cleanup_session = session.clone();
            let cleanup_address = address.clone();
            tauri::async_runtime::spawn(async move {
                let _ = cleanup_session
                    .cancel_remote_forward(&cleanup_address, bound_port)
                    .await;
            });
            return Err(error);
        }
        let worker_summary = summary.clone();
        tauri::async_runtime::spawn(async move {
            let mut accept_error = None;
            let mut active_connections = tokio::task::JoinSet::new();
            loop {
                let incoming = tokio::select! {
                    () = cancellation.cancelled() => break,
                    result = active_connections.join_next(), if !active_connections.is_empty() => {
                        let _ = result;
                        continue;
                    }
                    incoming = forwarded_channels.recv() => incoming,
                };
                let Some(mut forwarded) = incoming else {
                    if let Ok(mut state) = worker_summary.lock()
                        && matches!(&state.state, TunnelState::Starting | TunnelState::Listening)
                    {
                        state.state = TunnelState::Stopping;
                    }
                    accept_error = Some(tunnel_accept_error());
                    break;
                };
                if active_connections.len() >= TUNNEL_MAX_CONNECTIONS {
                    continue;
                }
                let target_host = target_host.clone();
                active_connections.spawn(async move {
                    let connected = tokio::time::timeout(
                        Duration::from_secs(10),
                        tokio::net::TcpStream::connect((target_host.as_str(), target_port)),
                    )
                    .await;
                    if let Ok(Ok(mut local_target)) = connected {
                        let _ = copy_bidirectional(&mut local_target, &mut forwarded).await;
                    }
                });
            }
            drop(forwarded_channels);
            active_connections.abort_all();
            while active_connections.join_next().await.is_some() {}
            let cancellation_result = session.cancel_remote_forward(&address, bound_port).await;
            if let Ok(mut state) = worker_summary.lock()
                && state.state == TunnelState::Stopping
            {
                match cancellation_result {
                    Ok(()) => {
                        if let Some(error) = accept_error {
                            state.state = TunnelState::Failed;
                            state.last_error = Some(error);
                        } else {
                            state.state = TunnelState::Stopped;
                            state.last_error = None;
                        }
                    }
                    Err(error) => {
                        state.state = TunnelState::Failed;
                        state.last_error = Some(ssh_error(&error));
                    }
                }
            }
        });
        summary
            .lock()
            .map(|summary| summary.clone())
            .map_err(|_| session_lock_error())
    }

    pub async fn list_tunnels(&self) -> Result<Vec<TunnelSummary>, AppError> {
        let tunnels = self.tunnels.lock().await;
        tunnels
            .values()
            .map(|tunnel| {
                tunnel
                    .summary
                    .lock()
                    .map(|summary| summary.clone())
                    .map_err(|_| session_lock_error())
            })
            .collect()
    }

    pub async fn stop_tunnel(&self, tunnel_id: &str) -> Result<TunnelSummary, AppError> {
        let (summary, cancellation) = {
            let tunnels = self.tunnels.lock().await;
            let tunnel = tunnels.get(tunnel_id).ok_or_else(tunnel_not_found_error)?;
            (tunnel.summary.clone(), tunnel.cancellation.clone())
        };
        {
            let mut state = summary.lock().map_err(|_| session_lock_error())?;
            if matches!(&state.state, TunnelState::Starting | TunnelState::Listening) {
                state.state = TunnelState::Stopping;
            }
        }
        cancellation.cancel();

        let stopped = tokio::time::timeout(Duration::from_secs(6), async {
            loop {
                let current = summary.lock().map_err(|_| session_lock_error())?.clone();
                if matches!(&current.state, TunnelState::Stopped | TunnelState::Failed) {
                    return Ok(current);
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await;
        match stopped {
            Ok(result) => result,
            Err(_) => summary
                .lock()
                .map(|current| current.clone())
                .map_err(|_| session_lock_error()),
        }
    }

    pub fn cancel_transfer(&self, task_id: &str) -> Result<(), AppError> {
        let control = self
            .transfer_controls
            .lock()
            .map_err(|_| session_lock_error())?
            .get(task_id)
            .cloned();
        if let Some(control) = control {
            control.cancel()?;
        }
        Ok(())
    }

    fn cancel_session_transfers(&self, session_id: &str) -> Result<(), AppError> {
        let controls = self
            .transfer_controls
            .lock()
            .map_err(|_| session_lock_error())?
            .values()
            .filter(|control| control.involves_session(session_id))
            .cloned()
            .collect::<Vec<_>>();
        for control in controls {
            let _ = control.interrupt();
        }
        Ok(())
    }

    async fn stop_session_tunnels(&self, session_id: &str) -> Result<(), AppError> {
        let tunnels = self.tunnels.lock().await;
        for tunnel in tunnels.values() {
            let mut summary = tunnel.summary.lock().map_err(|_| session_lock_error())?;
            if summary.session_id == session_id {
                if matches!(
                    &summary.state,
                    TunnelState::Starting | TunnelState::Listening
                ) {
                    summary.state = TunnelState::Stopping;
                }
                tunnel.cancellation.cancel();
            }
        }
        Ok(())
    }

    async fn stop_all_tunnels(&self) -> Result<(), AppError> {
        let tunnels = self.tunnels.lock().await;
        for tunnel in tunnels.values() {
            let mut summary = tunnel.summary.lock().map_err(|_| session_lock_error())?;
            if matches!(
                &summary.state,
                TunnelState::Starting | TunnelState::Listening
            ) {
                summary.state = TunnelState::Stopping;
            }
            tunnel.cancellation.cancel();
        }
        Ok(())
    }

    async fn mark_disconnected_remote_tunnels(&self, session_id: &str) -> Result<(), AppError> {
        let tunnels = self.tunnels.lock().await;
        for tunnel in tunnels.values() {
            let mut summary = tunnel.summary.lock().map_err(|_| session_lock_error())?;
            if summary.session_id != session_id || !matches!(&summary.kind, TunnelKind::Remote) {
                continue;
            }

            let cancellation_failed = summary.last_error.as_ref().is_some_and(|error| {
                matches!(
                    error.code.as_str(),
                    "SSH_REMOTE_FORWARD_CANCEL_DENIED" | "SSH_REMOTE_FORWARD_CANCEL_FAILED"
                )
            });
            if matches!(&summary.state, TunnelState::Stopping) || cancellation_failed {
                summary.state = TunnelState::Stopped;
                summary.last_error = None;
            }
        }
        Ok(())
    }

    pub fn list(&self) -> Result<Vec<SessionSummary>, AppError> {
        let summaries = self
            .machines
            .lock()
            .map_err(|_| session_lock_error())?
            .values()
            .map(SessionMachine::summary)
            .collect::<Vec<_>>();
        Ok(summaries
            .into_iter()
            .map(|summary| self.decorate_summary(summary))
            .collect())
    }

    pub fn has_active_sessions(&self) -> Result<bool, AppError> {
        Ok(self
            .machines
            .lock()
            .map_err(|_| session_lock_error())?
            .values()
            .map(SessionMachine::summary)
            .any(|summary| {
                !matches!(
                    summary.state,
                    SessionState::Idle
                        | SessionState::Disconnected
                        | SessionState::Failed
                        | SessionState::Closed
                )
            }))
    }

    pub async fn is_restore_busy(&self) -> Result<bool, AppError> {
        if self.has_active_sessions()? || !self.connections.lock().await.is_empty() {
            return Ok(true);
        }
        Ok(!self
            .transfer_controls
            .lock()
            .map_err(|_| session_lock_error())?
            .is_empty())
    }

    pub async fn reset_after_backup_restore(&self) -> Result<(), AppError> {
        if !self.connections.lock().await.is_empty() {
            return Err(restore_runtime_busy_error());
        }
        for tunnel in self.tunnels.lock().await.values() {
            tunnel.cancellation.cancel();
        }
        self.tunnels.lock().await.clear();
        self.machines
            .lock()
            .map_err(|_| session_lock_error())?
            .clear();
        self.presented_keys
            .lock()
            .map_err(|_| session_lock_error())?
            .clear();
        for control in self
            .transfer_controls
            .lock()
            .map_err(|_| session_lock_error())?
            .values()
        {
            let _ = control.cancel();
        }
        self.transfer_controls
            .lock()
            .map_err(|_| session_lock_error())?
            .clear();
        let pending_probed = self
            .probed_handles
            .lock()
            .await
            .drain()
            .map(|(_, probed)| probed)
            .collect::<Vec<_>>();
        for probed in pending_probed {
            probed.disconnect().await;
        }
        self.quick_profiles
            .lock()
            .map_err(|_| session_lock_error())?
            .clear();
        self.quick_secrets
            .lock()
            .map_err(|_| session_lock_error())?
            .clear();
        self.cancel_all_directory_usage();
        self.elevated_access.clear_all();
        Ok(())
    }

    pub fn summary(&self, session_id: &str) -> Result<SessionSummary, AppError> {
        let summary = self
            .machines
            .lock()
            .map_err(|_| session_lock_error())?
            .get(session_id)
            .map(SessionMachine::summary)
            .ok_or_else(session_not_found_error)?;
        Ok(self.decorate_summary(summary))
    }

    fn transition(&self, session_id: &str, next: SessionState) -> Result<SessionSummary, AppError> {
        self.machines
            .lock()
            .map_err(|_| session_lock_error())?
            .get_mut(session_id)
            .ok_or_else(session_not_found_error)?
            .transition(next)
    }

    fn fail(&self, session_id: &str, error: AppError) -> Result<SessionSummary, AppError> {
        self.elevated_access.invalidate_session(session_id);
        let _ = self.remove_quick_secret(session_id)?;
        let summary = self
            .machines
            .lock()
            .map_err(|_| session_lock_error())?
            .get_mut(session_id)
            .ok_or_else(session_not_found_error)?
            .fail(error);
        self.invalidate_process_snapshot(session_id)?;
        Ok(summary)
    }

    fn invalidate_process_snapshot(&self, session_id: &str) -> Result<(), AppError> {
        self.process_snapshots
            .lock()
            .map_err(|_| session_lock_error())?
            .remove(session_id);
        Ok(())
    }
}

async fn authenticate_stream<S>(
    engine: &RusshEngine,
    stream: S,
    username: &str,
    authentication: RouteAuthentication<'_>,
    prepared_key: Option<PreparedPrivateKey>,
    presented: PresentedHostKey,
) -> Result<ConnectedSshSession, SshError>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    match authentication {
        RouteAuthentication::Password(password) => {
            engine
                .connect_password_stream(stream, username, password, presented)
                .await
        }
        RouteAuthentication::PrivateKey(_) => {
            engine
                .connect_private_key_stream(
                    stream,
                    username,
                    prepared_key.ok_or(SshError::PrivateKeyInvalid)?,
                    presented,
                )
                .await
        }
        RouteAuthentication::Agent => {
            engine
                .connect_agent_stream(stream, username, presented)
                .await
        }
    }
}

pub(crate) fn ssh_error(error: &SshError) -> AppError {
    if let Some(reason) = error.diagnostic_reason() {
        eprintln!("FILEX SSH transport error: {reason}");
    }
    let (code, message_key, retryable) = match error {
        SshError::Timeout => ("SSH_CONNECT_TIMEOUT", "errors.sshConnectTimeout", true),
        SshError::HostKeyMissing => ("SSH_HOST_KEY_MISSING", "errors.sshHostKeyMissing", false),
        SshError::HostKeyRejected => ("SSH_HOST_KEY_CHANGED", "errors.sshHostKeyChanged", false),
        SshError::AuthenticationRejected => (
            "SSH_AUTHENTICATION_REJECTED",
            "errors.sshAuthenticationRejected",
            true,
        ),
        SshError::AgentUnavailable => ("SSH_AGENT_UNAVAILABLE", "errors.sshAgentUnavailable", true),
        SshError::AgentTimeout => ("SSH_AGENT_TIMEOUT", "errors.sshAgentTimeout", true),
        SshError::AgentSessionBindingUnavailable => (
            "SSH_AGENT_SESSION_BINDING_UNAVAILABLE",
            "errors.sshAgentSessionBindingUnavailable",
            false,
        ),
        SshError::AgentIdentityListFailed => (
            "SSH_AGENT_IDENTITY_LIST_FAILED",
            "errors.sshAgentIdentityListFailed",
            true,
        ),
        SshError::AgentNoIdentities => (
            "SSH_AGENT_NO_IDENTITIES",
            "errors.sshAgentNoIdentities",
            false,
        ),
        SshError::AgentIdentityLimitExceeded => (
            "SSH_AGENT_IDENTITY_LIMIT_EXCEEDED",
            "errors.sshAgentIdentityLimitExceeded",
            false,
        ),
        SshError::AgentSigningFailed => (
            "SSH_AGENT_SIGNING_FAILED",
            "errors.sshAgentSigningFailed",
            true,
        ),
        SshError::PrivateKeyFileUnavailable => (
            "SSH_PRIVATE_KEY_FILE_UNAVAILABLE",
            "errors.privateKeyFileUnavailable",
            true,
        ),
        SshError::PrivateKeyTooLarge => (
            "SSH_PRIVATE_KEY_TOO_LARGE",
            "errors.privateKeyTooLarge",
            false,
        ),
        SshError::PrivateKeyPassphraseRequired => (
            "SSH_PRIVATE_KEY_PASSPHRASE_REQUIRED",
            "errors.privateKeyPassphraseRequired",
            false,
        ),
        SshError::PrivateKeyInvalid => {
            ("SSH_PRIVATE_KEY_INVALID", "errors.privateKeyInvalid", true)
        }
        SshError::Sftp => ("SFTP_FAILED", "errors.sftpFailed", true),
        SshError::DirectoryEntryLimit => (
            "SFTP_DIRECTORY_ENTRY_LIMIT",
            "errors.syncPreviewLimitExceeded",
            false,
        ),
        SshError::Cancelled => (
            "SFTP_OPERATION_CANCELLED",
            "errors.syncPreviewCancelled",
            true,
        ),
        SshError::RemoteForwardDenied => (
            "SSH_REMOTE_FORWARD_DENIED",
            "errors.remoteForwardDenied",
            false,
        ),
        SshError::RemoteForwardCancelDenied => (
            "SSH_REMOTE_FORWARD_CANCEL_DENIED",
            "errors.remoteForwardCancelDenied",
            false,
        ),
        SshError::RemoteForwardCancelFailed => (
            "SSH_REMOTE_FORWARD_CANCEL_FAILED",
            "errors.remoteForwardCancelFailed",
            false,
        ),
        SshError::RemoteForwardUnavailable => (
            "SSH_REMOTE_FORWARD_UNAVAILABLE",
            "errors.remoteForwardUnavailable",
            true,
        ),
        SshError::OutputLimit => ("REMOTE_OUTPUT_LIMIT", "errors.remoteOutputLimit", false),
        SshError::ProxyConnectFailed => ("PROXY_CONNECT_FAILED", "errors.proxyConnectFailed", true),
        SshError::ProxyAuthenticationFailed => (
            "PROXY_AUTHENTICATION_FAILED",
            "errors.proxyAuthenticationFailed",
            false,
        ),
        SshError::ProxyTargetRejected => {
            ("PROXY_TARGET_REJECTED", "errors.proxyTargetRejected", true)
        }
        SshError::ProxyHandshakeFailed => (
            "PROXY_HANDSHAKE_FAILED",
            "errors.proxyHandshakeFailed",
            true,
        ),
        SshError::ProxyTimeout => ("PROXY_CONNECT_TIMEOUT", "errors.proxyConnectTimeout", true),
        SshError::X11ForwardUnavailable => (
            "X11_FORWARD_UNAVAILABLE",
            "errors.x11ForwardUnavailable",
            true,
        ),
        SshError::X11CookieRejected => ("X11_COOKIE_REJECTED", "errors.x11CookieRejected", false),
        SshError::Transport(_) => ("SSH_TRANSPORT_FAILED", "errors.sshTransportFailed", true),
    };
    AppError {
        code: code.to_owned(),
        message_key: message_key.to_owned(),
        retryable,
        remote_state: RemoteState::Unchanged,
        field: None,
    }
}

fn host_key_untrusted_error(evaluation: HostTrustEvaluation) -> AppError {
    let (code, message_key) = match evaluation {
        HostTrustEvaluation::Changed => ("SSH_HOST_KEY_CHANGED", "errors.sshHostKeyChanged"),
        HostTrustEvaluation::Unknown => ("SSH_HOST_KEY_UNKNOWN", "errors.sshHostKeyUnknown"),
        HostTrustEvaluation::Trusted => unreachable!("trusted keys are accepted above"),
    };
    AppError {
        code: code.to_owned(),
        message_key: message_key.to_owned(),
        retryable: false,
        remote_state: RemoteState::Unchanged,
        field: None,
    }
}

fn private_key_path_required_error() -> AppError {
    AppError {
        code: "SSH_PRIVATE_KEY_PATH_REQUIRED".to_owned(),
        message_key: "profile.privateKeyPathRequired".to_owned(),
        retryable: false,
        remote_state: RemoteState::NotApplicable,
        field: Some("identityFile".to_owned()),
    }
}

fn authentication_method_mismatch_error() -> AppError {
    AppError {
        code: "SSH_AUTH_METHOD_MISMATCH".to_owned(),
        message_key: "errors.sshAuthMethodMismatch".to_owned(),
        retryable: false,
        remote_state: RemoteState::NotApplicable,
        field: None,
    }
}

fn validate_route_profiles(
    destination: &ConnectionProfile,
    route_profiles: &[ConnectionProfile],
) -> Result<(), AppError> {
    SessionRuntime::validate_profile_support(destination)?;
    if route_profiles.is_empty() || route_profiles.len() > 5 {
        return Err(proxy_jump_route_error());
    }
    if route_profiles.last().map(|profile| profile.id.as_str()) != Some(destination.id.as_str())
        || destination.proxy_jump_profile_ids.len() + 1 != route_profiles.len()
    {
        return Err(proxy_jump_route_error());
    }

    let mut seen = HashSet::with_capacity(route_profiles.len());
    for (index, route_profile) in route_profiles.iter().enumerate() {
        if !seen.insert(route_profile.id.as_str()) {
            return Err(proxy_jump_route_error());
        }
        if index < route_profiles.len() - 1 {
            if destination.proxy_jump_profile_ids.get(index) != Some(&route_profile.id) {
                return Err(proxy_jump_route_error());
            }
            if !route_profile.proxy_jump_profile_ids.is_empty()
                || route_profile
                    .proxy_jump
                    .as_deref()
                    .is_some_and(|value| !value.trim().is_empty())
            {
                return Err(proxy_jump_nested_profile_error());
            }
            SessionRuntime::validate_profile_support(route_profile)?;
        }
    }
    Ok(())
}

fn route_matches_profiles(
    route: &SessionRouteProgress,
    route_profiles: &[ConnectionProfile],
) -> bool {
    route.profile_snapshots.len() == route_profiles.len()
        && route
            .profile_snapshots
            .iter()
            .zip(route_profiles)
            .all(|(snapshot, profile)| snapshot.matches(profile))
}

fn proxy_jump_mapping_required_error() -> AppError {
    AppError {
        code: "SSH_PROXY_JUMP_MAPPING_REQUIRED".to_owned(),
        message_key: "profile.proxyJumpMappingRequired".to_owned(),
        retryable: false,
        remote_state: RemoteState::NotApplicable,
        field: Some("proxyJumpProfileIds".to_owned()),
    }
}

fn proxy_jump_route_error() -> AppError {
    AppError {
        code: "SSH_PROXY_JUMP_ROUTE_INVALID".to_owned(),
        message_key: "profile.proxyJumpRouteInvalid".to_owned(),
        retryable: false,
        remote_state: RemoteState::NotApplicable,
        field: Some("proxyJumpProfileIds".to_owned()),
    }
}

fn proxy_jump_route_changed_error() -> AppError {
    AppError {
        code: "SSH_PROXY_JUMP_ROUTE_CHANGED".to_owned(),
        message_key: "profile.proxyJumpRouteChanged".to_owned(),
        retryable: false,
        remote_state: RemoteState::NotApplicable,
        field: Some("proxyJumpProfileIds".to_owned()),
    }
}

fn proxy_jump_too_many_hops_error() -> AppError {
    AppError {
        code: "SSH_PROXY_JUMP_TOO_MANY_HOPS".to_owned(),
        message_key: "profile.proxyJumpTooManyHops".to_owned(),
        retryable: false,
        remote_state: RemoteState::NotApplicable,
        field: Some("proxyJumpProfileIds".to_owned()),
    }
}

fn proxy_jump_nested_profile_error() -> AppError {
    AppError {
        code: "SSH_PROXY_JUMP_NESTED_PROFILE".to_owned(),
        message_key: "profile.proxyJumpNestedProfile".to_owned(),
        retryable: false,
        remote_state: RemoteState::NotApplicable,
        field: Some("proxyJumpProfileIds".to_owned()),
    }
}

fn session_not_found_error() -> AppError {
    AppError {
        code: "SESSION_NOT_FOUND".to_owned(),
        message_key: "errors.sessionNotFound".to_owned(),
        retryable: false,
        remote_state: RemoteState::NotApplicable,
        field: None,
    }
}

fn session_lock_error() -> AppError {
    AppError {
        code: "SESSION_RUNTIME_LOCKED".to_owned(),
        message_key: "errors.sessionRuntimeUnavailable".to_owned(),
        retryable: true,
        remote_state: RemoteState::NotApplicable,
        field: None,
    }
}

fn session_shutdown_timeout_error() -> AppError {
    AppError {
        code: "SESSION_SHUTDOWN_TIMEOUT".to_owned(),
        message_key: "errors.sessionShutdownTimeout".to_owned(),
        retryable: true,
        remote_state: RemoteState::Unknown,
        field: None,
    }
}

fn restore_runtime_busy_error() -> AppError {
    AppError {
        code: "BACKUP_RESTORE_BUSY".to_owned(),
        message_key: "errors.backupRestoreBusy".to_owned(),
        retryable: true,
        remote_state: RemoteState::Unchanged,
        field: None,
    }
}

fn invalid_terminal_size_error() -> AppError {
    AppError {
        code: "TERMINAL_SIZE_INVALID".to_owned(),
        message_key: "errors.terminalSizeInvalid".to_owned(),
        retryable: false,
        remote_state: RemoteState::NotApplicable,
        field: None,
    }
}

pub(crate) fn invalid_remote_path_error() -> AppError {
    AppError {
        code: "REMOTE_PATH_INVALID".to_owned(),
        message_key: "errors.remotePathInvalid".to_owned(),
        retryable: false,
        remote_state: RemoteState::NotApplicable,
        field: Some("path".to_owned()),
    }
}

pub(crate) const REMOTE_TEXT_PREVIEW_MAX_BYTES: u32 = 1024 * 1024;
const EXTERNAL_OPEN_MAX_BYTES: u64 = 32 * 1024 * 1024;

fn remote_mode_error(code: &str) -> AppError {
    AppError {
        code: code.to_owned(),
        message_key: match code {
            "REMOTE_MODE_INVALID" => "errors.remoteModeInvalid",
            "REMOTE_MODE_UNSUPPORTED" => "errors.remoteModeUnsupported",
            "REMOTE_MODE_UPDATE_TIMEOUT" => "errors.remoteModeUpdateTimeout",
            _ => "errors.remoteModeUpdateFailed",
        }
        .to_owned(),
        retryable: matches!(
            code,
            "REMOTE_MODE_UPDATE_FAILED" | "REMOTE_MODE_UPDATE_TIMEOUT"
        ),
        remote_state: RemoteState::Unknown,
        field: None,
    }
}

fn remote_create_file_error() -> AppError {
    AppError {
        code: "SFTP_CREATE_FILE_FAILED".to_owned(),
        message_key: "errors.sftpCreateFileFailed".to_owned(),
        retryable: false,
        remote_state: RemoteState::Unknown,
        field: Some("name".to_owned()),
    }
}

fn remote_tree_error() -> AppError {
    AppError {
        code: "REMOTE_TREE_OPERATION_FAILED".to_owned(),
        message_key: "errors.remoteTreeOperationFailed".to_owned(),
        retryable: true,
        remote_state: RemoteState::Unknown,
        field: None,
    }
}

fn remote_tree_limit_error() -> AppError {
    AppError {
        code: "REMOTE_TREE_LIMIT".to_owned(),
        message_key: "errors.remoteTreeLimit".to_owned(),
        retryable: false,
        remote_state: RemoteState::Unchanged,
        field: Some("path".to_owned()),
    }
}

fn external_edit_sync_error() -> AppError {
    AppError {
        code: "EXTERNAL_EDIT_SYNC_FAILED".to_owned(),
        message_key: "errors.externalEditSyncFailed".to_owned(),
        retryable: true,
        remote_state: RemoteState::Unknown,
        field: None,
    }
}

fn external_edit_unsupported_error() -> AppError {
    AppError {
        code: "EXTERNAL_EDIT_UNSUPPORTED".to_owned(),
        message_key: "errors.externalEditUnsupported".to_owned(),
        retryable: false,
        remote_state: RemoteState::Unchanged,
        field: None,
    }
}

fn external_edit_too_large_error() -> AppError {
    AppError {
        code: "EXTERNAL_EDIT_TOO_LARGE".to_owned(),
        message_key: "errors.externalEditTooLarge".to_owned(),
        retryable: false,
        remote_state: RemoteState::Unchanged,
        field: None,
    }
}

fn external_edit_local_changing_error() -> AppError {
    AppError {
        code: "EXTERNAL_EDIT_LOCAL_CHANGING".to_owned(),
        message_key: "errors.externalEditLocalChanging".to_owned(),
        retryable: true,
        remote_state: RemoteState::Unchanged,
        field: None,
    }
}

fn external_edit_remote_changed_error() -> AppError {
    AppError {
        code: "EXTERNAL_EDIT_REMOTE_CHANGED".to_owned(),
        message_key: "errors.externalEditRemoteChanged".to_owned(),
        retryable: false,
        remote_state: RemoteState::Changed,
        field: None,
    }
}

fn external_edit_recovery_error(backup_path: String) -> AppError {
    AppError {
        code: "EXTERNAL_EDIT_RECOVERY_REQUIRED".to_owned(),
        message_key: "errors.externalEditRecovery".to_owned(),
        retryable: false,
        remote_state: RemoteState::Unknown,
        field: Some(backup_path),
    }
}

fn sftp_preview_error(code: &str, message_key: &str) -> AppError {
    AppError {
        code: code.to_owned(),
        message_key: message_key.to_owned(),
        retryable: code == "SFTP_PREVIEW_FAILED",
        remote_state: RemoteState::Unchanged,
        field: None,
    }
}

fn sftp_preview_encoding_error() -> AppError {
    sftp_preview_error("SFTP_PREVIEW_NOT_TEXT", "errors.sftpPreviewNotText")
}

fn sftp_preview_too_large_error() -> AppError {
    sftp_preview_error("SFTP_PREVIEW_TOO_LARGE", "errors.sftpPreviewTooLarge")
}

fn is_supported_preview_text(content: &str) -> bool {
    !content.chars().any(|character| {
        character == '\0' || (character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
    })
}

struct BoundedRemoteText {
    revision: String,
}

async fn read_bounded_remote_text(
    sftp: &russh_sftp::client::SftpSession,
    path: &str,
    encoding_label: &str,
) -> Result<BoundedRemoteText, AppError> {
    let metadata = sftp
        .symlink_metadata(path)
        .await
        .map_err(|_| sftp_save_error())?;
    if metadata.is_symlink() || !metadata.is_regular() {
        return Err(sftp_preview_error(
            "SFTP_PREVIEW_UNSUPPORTED",
            "errors.sftpPreviewUnsupported",
        ));
    }
    let file = sftp
        .open(path.to_owned())
        .await
        .map_err(|_| sftp_save_error())?;
    let mut bytes = Vec::with_capacity((REMOTE_TEXT_PREVIEW_MAX_BYTES + 1) as usize);
    let mut bounded = file.take(u64::from(REMOTE_TEXT_PREVIEW_MAX_BYTES) + 1);
    let read_failed = bounded.read_to_end(&mut bytes).await.is_err();
    let file = bounded.into_inner();
    let close_failed = file.close().await.is_err();
    if read_failed || close_failed {
        return Err(sftp_save_error());
    }
    if bytes.len() > REMOTE_TEXT_PREVIEW_MAX_BYTES as usize {
        return Err(sftp_preview_too_large_error());
    }
    let text = crate::text_encoding::decode_text_bytes(&bytes, encoding_label, false)?;
    Ok(BoundedRemoteText {
        revision: text_revision(text.as_bytes()),
    })
}

pub(crate) fn text_revision(bytes: &[u8]) -> String {
    let mut revision = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        revision.push_str(&format!("{byte:02x}"));
    }
    revision
}

pub(crate) fn split_remote_parent(path: &str) -> Result<(&str, &str), AppError> {
    let trimmed = path.trim_end_matches('/');
    match trimmed.rsplit_once('/') {
        Some(("", name)) if !name.is_empty() => Ok(("/", name)),
        Some((parent, name)) if !name.is_empty() => Ok((parent, name)),
        None if !trimmed.is_empty() => Ok((".", trimmed)),
        _ => Err(invalid_remote_path_error()),
    }
}

fn join_remote_path(parent: &str, name: &str) -> String {
    if parent == "/" {
        format!("/{name}")
    } else {
        format!("{}/{name}", parent.trim_end_matches('/'))
    }
}

fn validate_remote_permission_input(
    input: &filex_contracts::UpdateRemotePermissionsInput,
) -> Result<(), AppError> {
    if input.path.is_empty()
        || input.path.contains('\0')
        || input.path.split('/').any(|component| component == "..")
        || input.mode > 0o7777
    {
        Err(remote_mode_error("REMOTE_MODE_INVALID"))
    } else {
        Ok(())
    }
}

fn permission_scope_matches(
    scope: &RemotePermissionScope,
    is_directory: bool,
    is_regular: bool,
) -> bool {
    match scope {
        RemotePermissionScope::All => is_directory || is_regular,
        RemotePermissionScope::Files => is_regular,
        RemotePermissionScope::Directories => is_directory,
    }
}

async fn set_remote_permission(
    sftp: &russh_sftp::client::SftpSession,
    path: &str,
    _metadata: &FileAttributes,
    mode: u32,
) -> Result<(), AppError> {
    let mut attributes = FileAttributes::empty();
    attributes.permissions = Some(mode);
    sftp.set_metadata(path.to_owned(), attributes)
        .await
        .map_err(|_| remote_mode_error("REMOTE_MODE_UPDATE_FAILED"))
}

async fn scan_remote_tree(
    sftp: &russh_sftp::client::SftpSession,
    root: &str,
) -> Result<Vec<RemoteTreeEntry>, AppError> {
    let mut directories = vec![(root.to_owned(), 0_usize)];
    let mut entries = Vec::new();
    while let Some((directory, depth)) = directories.pop() {
        let children = sftp
            .read_dir(directory.clone())
            .await
            .map_err(|_| remote_tree_error())?;
        for child in children {
            let metadata = child.metadata();
            let name = child.file_name();
            if name == "." || name == ".." {
                continue;
            }
            if entries.len() >= REMOTE_TREE_MAX_ENTRIES {
                return Err(remote_tree_limit_error());
            }
            let path = join_remote_path(&directory, &name);
            if path.len() > 4_096 {
                return Err(remote_tree_limit_error());
            }
            let is_symlink = metadata.is_symlink();
            let is_directory = !is_symlink && metadata.is_dir();
            let is_regular = !is_symlink && metadata.is_regular();
            entries.push(RemoteTreeEntry {
                path: path.clone(),
                is_directory,
                is_regular,
                is_symlink,
            });
            if is_directory {
                if depth + 1 > REMOTE_TREE_MAX_DEPTH {
                    return Err(remote_tree_limit_error());
                }
                directories.push((path, depth + 1));
            }
        }
    }
    Ok(entries)
}

async fn read_external_edit_local(
    path: &std::path::Path,
    _last_revision: Option<&str>,
) -> Result<(Vec<u8>, String), AppError> {
    let before = tokio::fs::symlink_metadata(path)
        .await
        .map_err(|_| external_edit_sync_error())?;
    if before.file_type().is_symlink() || !before.is_file() {
        return Err(external_edit_unsupported_error());
    }
    if before.len() > EXTERNAL_EDIT_MAX_BYTES {
        return Err(external_edit_too_large_error());
    }
    let file = tokio::fs::File::open(path)
        .await
        .map_err(|_| external_edit_sync_error())?;
    let mut bytes = Vec::with_capacity(before.len() as usize);
    let mut bounded = file.take(EXTERNAL_EDIT_MAX_BYTES + 1);
    bounded
        .read_to_end(&mut bytes)
        .await
        .map_err(|_| external_edit_sync_error())?;
    let opened_after = bounded
        .get_ref()
        .metadata()
        .await
        .map_err(|_| external_edit_sync_error())?;
    let path_after = tokio::fs::symlink_metadata(path)
        .await
        .map_err(|_| external_edit_local_changing_error())?;
    if bytes.len() as u64 > EXTERNAL_EDIT_MAX_BYTES {
        return Err(external_edit_too_large_error());
    }
    if path_after.file_type().is_symlink()
        || !path_after.is_file()
        || before.len() != opened_after.len()
        || before.len() != path_after.len()
        || before.modified().ok() != opened_after.modified().ok()
        || before.modified().ok() != path_after.modified().ok()
        || bytes.len() as u64 != path_after.len()
    {
        return Err(external_edit_local_changing_error());
    }
    let revision = text_revision(&bytes);
    Ok((bytes, revision))
}

async fn read_external_edit_remote(
    sftp: &russh_sftp::client::SftpSession,
    path: &str,
) -> Result<(String, FileAttributes), AppError> {
    let before = sftp
        .symlink_metadata(path.to_owned())
        .await
        .map_err(|_| external_edit_sync_error())?;
    if before.is_symlink() || !before.is_regular() {
        return Err(external_edit_unsupported_error());
    }
    if before
        .size
        .is_some_and(|size| size > EXTERNAL_EDIT_MAX_BYTES)
    {
        return Err(external_edit_too_large_error());
    }
    let file = sftp
        .open(path.to_owned())
        .await
        .map_err(|_| external_edit_sync_error())?;
    let mut bytes = Vec::with_capacity(before.size.unwrap_or_default() as usize);
    let mut bounded = file.take(EXTERNAL_EDIT_MAX_BYTES + 1);
    let read_failed = bounded.read_to_end(&mut bytes).await.is_err();
    let file = bounded.into_inner();
    let close_failed = file.close().await.is_err();
    if read_failed || close_failed {
        return Err(external_edit_sync_error());
    }
    if bytes.len() as u64 > EXTERNAL_EDIT_MAX_BYTES {
        return Err(external_edit_too_large_error());
    }
    let after = sftp
        .symlink_metadata(path.to_owned())
        .await
        .map_err(|_| external_edit_remote_changed_error())?;
    if after.is_symlink()
        || !after.is_regular()
        || before.size != after.size
        || before.mtime != after.mtime
        || before.size.is_some_and(|size| size != bytes.len() as u64)
    {
        return Err(external_edit_remote_changed_error());
    }
    Ok((text_revision(&bytes), before))
}

async fn replace_external_edit_remote(
    sftp: &russh_sftp::client::SftpSession,
    remote_path: &str,
    metadata: &FileAttributes,
    bytes: &[u8],
    expected_revision: &str,
) -> Result<ExternalEditUpload, AppError> {
    let (parent, _) = split_remote_parent(remote_path)?;
    let id = uuid::Uuid::new_v4();
    let temporary_path = join_remote_path(parent, &format!(".filex-edit-{id}.part"));
    let backup_path = join_remote_path(parent, &format!(".filex-edit-{id}.backup"));
    let mut attributes = FileAttributes::empty();
    attributes.permissions = metadata.permissions;
    let mut temporary = sftp
        .open_with_flags_and_attributes(
            temporary_path.clone(),
            OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE,
            attributes,
        )
        .await
        .map_err(|_| external_edit_sync_error())?;
    let write_result = temporary.write_all(bytes).await;
    let close_result = temporary.close().await;
    if write_result.is_err() || close_result.is_err() {
        let _ = sftp.remove_file(temporary_path).await;
        return Err(external_edit_sync_error());
    }

    let (current_revision, _) = match read_external_edit_remote(sftp, remote_path).await {
        Ok(result) => result,
        Err(error) => {
            let _ = sftp.remove_file(temporary_path).await;
            return Err(error);
        }
    };
    if current_revision != expected_revision {
        let _ = sftp.remove_file(temporary_path).await;
        return Err(external_edit_remote_changed_error());
    }
    if sftp
        .rename(remote_path.to_owned(), backup_path.clone())
        .await
        .is_err()
    {
        let _ = sftp.remove_file(temporary_path).await;
        return Err(external_edit_remote_changed_error());
    }
    if sftp
        .rename(temporary_path.clone(), remote_path.to_owned())
        .await
        .is_err()
    {
        if sftp
            .rename(backup_path.clone(), remote_path.to_owned())
            .await
            .is_err()
        {
            return Err(external_edit_recovery_error(backup_path));
        }
        let _ = sftp.remove_file(temporary_path).await;
        return Err(external_edit_sync_error());
    }
    let _ = sftp.remove_file(backup_path).await;
    Ok(ExternalEditUpload {
        revision: text_revision(bytes),
        bytes: bytes.len() as u64,
        uploaded: true,
    })
}

fn sftp_save_error() -> AppError {
    AppError {
        code: "SFTP_SAVE_FAILED".to_owned(),
        message_key: "errors.sftpSaveFailed".to_owned(),
        retryable: true,
        remote_state: RemoteState::Unknown,
        field: None,
    }
}

fn sftp_preview_conflict_error() -> AppError {
    AppError {
        code: "SFTP_PREVIEW_CONFLICT".to_owned(),
        message_key: "errors.sftpPreviewConflict".to_owned(),
        retryable: false,
        remote_state: RemoteState::Changed,
        field: None,
    }
}

fn sftp_save_rollback_error(backup_path: &str) -> AppError {
    AppError {
        code: "SFTP_SAVE_ROLLBACK_FAILED".to_owned(),
        message_key: "errors.sftpSaveRollbackFailed".to_owned(),
        retryable: false,
        remote_state: RemoteState::Unknown,
        field: Some(backup_path.to_owned()),
    }
}

fn sftp_save_target_appeared_error(backup_path: &str) -> AppError {
    AppError {
        code: "SFTP_SAVE_TARGET_APPEARED".to_owned(),
        message_key: "errors.sftpSaveTargetAppeared".to_owned(),
        retryable: false,
        remote_state: RemoteState::Changed,
        field: Some(backup_path.to_owned()),
    }
}

fn external_open_error() -> AppError {
    AppError {
        code: "SFTP_EXTERNAL_OPEN_FAILED".to_owned(),
        message_key: "errors.sftpExternalOpenFailed".to_owned(),
        retryable: true,
        remote_state: RemoteState::Unchanged,
        field: None,
    }
}

fn external_open_too_large_error() -> AppError {
    AppError {
        code: "SFTP_EXTERNAL_OPEN_TOO_LARGE".to_owned(),
        message_key: "errors.sftpExternalOpenTooLarge".to_owned(),
        retryable: false,
        remote_state: RemoteState::Unchanged,
        field: None,
    }
}

fn validate_remote_delete_path(path: &str) -> Result<(), AppError> {
    let trimmed = path.trim_end_matches('/');
    let leaf = trimmed.rsplit('/').next().unwrap_or_default();
    if path.is_empty()
        || path.contains('\0')
        || path.split('/').any(|component| component == "..")
        || leaf.is_empty()
        || leaf == "."
        || leaf == ".."
    {
        return Err(invalid_remote_path_error());
    }
    Ok(())
}

fn remote_delete_error() -> AppError {
    AppError {
        code: "SFTP_DELETE_FAILED".to_owned(),
        message_key: "errors.sftpDeleteFailed".to_owned(),
        retryable: false,
        remote_state: RemoteState::Unknown,
        field: None,
    }
}

fn remote_quick_delete_error() -> AppError {
    AppError {
        code: "SFTP_QUICK_DELETE_FAILED".to_owned(),
        message_key: "errors.sftpQuickDeleteFailed".to_owned(),
        retryable: false,
        remote_state: RemoteState::Unknown,
        field: None,
    }
}

fn validate_remote_directory_name(parent_path: &str, name: &str) -> Result<(), AppError> {
    if parent_path.is_empty()
        || parent_path.contains('\0')
        || parent_path.split('/').any(|component| component == "..")
        || name.trim().is_empty()
        || name.len() > 255
        || name.contains('/')
        || name.contains('\0')
        || name == "."
        || name == ".."
    {
        return Err(invalid_remote_path_error());
    }
    Ok(())
}

fn remote_create_directory_error() -> AppError {
    AppError {
        code: "SFTP_CREATE_DIRECTORY_FAILED".to_owned(),
        message_key: "errors.sftpCreateDirectoryFailed".to_owned(),
        retryable: false,
        remote_state: RemoteState::Unknown,
        field: Some("name".to_owned()),
    }
}

fn remote_rename_error() -> AppError {
    AppError {
        code: "SFTP_RENAME_FAILED".to_owned(),
        message_key: "errors.sftpRenameFailed".to_owned(),
        retryable: false,
        remote_state: RemoteState::Unknown,
        field: Some("name".to_owned()),
    }
}

fn remote_move_error() -> AppError {
    AppError {
        code: "SFTP_MOVE_FAILED".to_owned(),
        message_key: "errors.sftpMoveFailed".to_owned(),
        retryable: false,
        remote_state: RemoteState::Unknown,
        field: Some("path".to_owned()),
    }
}

async fn remote_entry_exists(
    sftp: &russh_sftp::client::SftpSession,
    path: String,
) -> Result<bool, AppError> {
    match sftp.symlink_metadata(path).await {
        Ok(_) => Ok(true),
        Err(russh_sftp::client::error::Error::Status(status))
            if status.status_code == russh_sftp::protocol::StatusCode::NoSuchFile =>
        {
            Ok(false)
        }
        Err(_) => Err(remote_entry_check_error()),
    }
}

fn remote_entry_check_error() -> AppError {
    AppError {
        code: "SFTP_STAT_FAILED".to_owned(),
        message_key: "errors.sftpFailed".to_owned(),
        retryable: true,
        remote_state: RemoteState::Unknown,
        field: Some("path".to_owned()),
    }
}

fn remote_move_target_exists_error() -> AppError {
    AppError {
        code: "SFTP_TARGET_EXISTS".to_owned(),
        message_key: "errors.sftpTargetExists".to_owned(),
        retryable: false,
        remote_state: RemoteState::NotApplicable,
        field: Some("path".to_owned()),
    }
}

fn remote_copy_error() -> AppError {
    AppError {
        code: "SFTP_COPY_FAILED".to_owned(),
        message_key: "errors.sftpCopyFailed".to_owned(),
        retryable: true,
        remote_state: RemoteState::Unknown,
        field: Some("path".to_owned()),
    }
}

fn remote_copy_unsupported_error() -> AppError {
    AppError {
        code: "SFTP_COPY_UNSUPPORTED".to_owned(),
        message_key: "errors.sftpCopyUnsupported".to_owned(),
        retryable: false,
        remote_state: RemoteState::Unchanged,
        field: Some("path".to_owned()),
    }
}

fn remote_copy_too_large_error() -> AppError {
    AppError {
        code: "SFTP_COPY_TOO_LARGE".to_owned(),
        message_key: "errors.sftpCopyTooLarge".to_owned(),
        retryable: false,
        remote_state: RemoteState::Unknown,
        field: Some("path".to_owned()),
    }
}

fn remote_copy_timeout_error() -> AppError {
    AppError {
        code: "SFTP_COPY_TIMEOUT".to_owned(),
        message_key: "errors.sftpCopyTimeout".to_owned(),
        retryable: true,
        remote_state: RemoteState::Unknown,
        field: Some("path".to_owned()),
    }
}

const MONITOR_PROBE: &str = r#"LC_ALL=C; export LC_ALL
HOST=$(hostname 2>/dev/null || true)
KERNEL=$(uname -s 2>/dev/null || true)
OS=$(uname -srm 2>/dev/null || true)
printf 'HOST=%s\nOS=%s\n' "$HOST" "$OS"
case "$KERNEL" in
  Linux*)
    awk '{print "UPTIME="$1}' /proc/uptime 2>/dev/null || true
    awk '{print "LOAD1="$1; print "LOAD5="$2; print "LOAD15="$3}' /proc/loadavg 2>/dev/null || true
    awk '/^MemTotal:/ {print "MEM_TOTAL="$2} /^MemAvailable:/ {print "MEM_AVAILABLE="$2} /^SwapTotal:/ {swap_total=$2; print "SWAP_TOTAL="$2; seen_total=1} /^SwapFree:/ {swap_free=$2; seen_free=1} END {if (seen_total && seen_free) printf "SWAP_USED=%.0f\n", swap_total-swap_free}' /proc/meminfo 2>/dev/null || true
    cpu_sample() {
      awk '/^cpu / {total=0; for (i=2; i<=NF && i<=9; i++) total+=$i; idle=$5+$6; printf "%.0f %.0f\n", total, idle}' /proc/stat 2>/dev/null
    }
    network_sample() {
      awk -F: 'NR > 2 {name=$1; gsub(/[[:space:]]/, "", name); data=$2; gsub(/^[[:space:]]+/, "", data); if (name != "lo") {split(data, counters, /[[:space:]]+/); rx+=counters[1]; tx+=counters[9]}} END {if (NR > 2) printf "%.0f %.0f\n", rx, tx}' /proc/net/dev 2>/dev/null
    }
    CPU_BEFORE=$(cpu_sample || true)
    NET_BEFORE=$(network_sample || true)
    sleep 1
    CPU_AFTER=$(cpu_sample || true)
    NET_AFTER=$(network_sample || true)
    awk -v cpu_before="$CPU_BEFORE" -v cpu_after="$CPU_AFTER" -v net_before="$NET_BEFORE" -v net_after="$NET_AFTER" '
      BEGIN {
        if (split(cpu_before, c1, /[[:space:]]+/) == 2 && split(cpu_after, c2, /[[:space:]]+/) == 2) {
          total=c2[1]-c1[1]; idle=c2[2]-c1[2];
          if (total > 0 && idle >= 0 && idle <= total) printf "CPU_PERCENT=%.2f\n", (total-idle)*100/total
        }
        if (split(net_before, n1, /[[:space:]]+/) == 2 && split(net_after, n2, /[[:space:]]+/) == 2) {
          rx=n2[1]-n1[1]; tx=n2[2]-n1[2];
          if (rx >= 0 && tx >= 0) printf "NET_RX_BPS=%.0f\nNET_TX_BPS=%.0f\n", rx, tx
        }
      }'
    ;;
  Darwin*)
    BOOT_TIME=$(sysctl -n kern.boottime 2>/dev/null | sed -E 's/.*sec = ([0-9]+).*/\1/')
    NOW=$(date +%s 2>/dev/null || true)
    if [ -n "$BOOT_TIME" ] && [ -n "$NOW" ]; then
      awk -v now="$NOW" -v boot="$BOOT_TIME" 'BEGIN {if (now >= boot) printf "UPTIME=%.0f\n", now-boot}'
    fi
    sysctl -n vm.loadavg 2>/dev/null | tr -d '{}' | awk '{if ($1 ~ /^[0-9]+([.][0-9]+)?$/ && $2 ~ /^[0-9]+([.][0-9]+)?$/ && $3 ~ /^[0-9]+([.][0-9]+)?$/) {print "LOAD1="$1; print "LOAD5="$2; print "LOAD15="$3}}'
    TOTAL_BYTES=$(sysctl -n hw.memsize 2>/dev/null || true)
    PAGE_SIZE=$(sysctl -n hw.pagesize 2>/dev/null || true)
    if [ -n "$TOTAL_BYTES" ]; then
      awk -v bytes="$TOTAL_BYTES" 'BEGIN {if (bytes > 0) printf "MEM_TOTAL=%.0f\n", bytes/1024}'
    fi
    if [ -n "$PAGE_SIZE" ]; then
      vm_stat 2>/dev/null | awk -v page_size="$PAGE_SIZE" '
        /Pages free:/ {gsub(/[^0-9]/, "", $3); pages += $3}
        /Pages inactive:/ {gsub(/[^0-9]/, "", $3); pages += $3}
        /Pages speculative:/ {gsub(/[^0-9]/, "", $3); pages += $3}
        END {if (page_size > 0 && pages > 0) printf "MEM_AVAILABLE=%.0f\n", pages*page_size/1024}
      '
    fi
    sysctl -n vm.swapusage 2>/dev/null | awk '
      function to_kib(value, number, unit) {
        unit=substr(value, length(value), 1)
        number=substr(value, 1, length(value)-1)+0
        if (unit == "G") return number*1048576
        if (unit == "M") return number*1024
        if (unit == "K") return number
        return 0
      }
      {for (i=1; i<=NF; i++) {if ($i == "total") total=to_kib($(i+2)); if ($i == "used") used=to_kib($(i+2))}}
      END {if (total > 0) {printf "SWAP_TOTAL=%.0f\n", total; printf "SWAP_USED=%.0f\n", used}}
    '
    NET_BEFORE=$(netstat -ibn 2>/dev/null | awk 'NR > 1 && $1 != "lo0" && $3 ~ /^<Link#/ {rx+=$7; tx+=$10} END {if (NR > 1) printf "%.0f %.0f\n", rx, tx}')
    CPU_PERCENT=$(top -l 2 -s 1 -n 0 2>/dev/null | awk '/CPU usage:/ {line=$0; sub(/^.*CPU usage:[[:space:]]*/, "", line); split(line, parts, ","); user=parts[1]; sys_pct=parts[2]; gsub(/[^0-9.]/, "", user); gsub(/[^0-9.]/, "", sys_pct); if (user != "" && sys_pct != "") value=user+sys_pct} END {if (value != "") printf "%.2f\n", value}')
    NET_AFTER=$(netstat -ibn 2>/dev/null | awk 'NR > 1 && $1 != "lo0" && $3 ~ /^<Link#/ {rx+=$7; tx+=$10} END {if (NR > 1) printf "%.0f %.0f\n", rx, tx}')
    [ -n "$CPU_PERCENT" ] && printf 'CPU_PERCENT=%s\n' "$CPU_PERCENT"
    awk -v before="$NET_BEFORE" -v after="$NET_AFTER" 'BEGIN {if (split(before, a, /[[:space:]]+/)==2 && split(after, b, /[[:space:]]+/)==2) {rx=b[1]-a[1]; tx=b[2]-a[2]; if (rx>=0 && tx>=0) printf "NET_RX_BPS=%.0f\nNET_TX_BPS=%.0f\n", rx, tx}}'
    ;;
esac
df -Pk / 2>/dev/null | awk 'NR==2 {print "ROOT_TOTAL="$2; print "ROOT_AVAILABLE="$4}' || true
df -Pk 2>/dev/null | awk 'NR>1 && n<12 { total=$2; avail=$4; line=$0; sub(/^[^ ]+[[:space:]]+[^ ]+[[:space:]]+[^ ]+[[:space:]]+[^ ]+[[:space:]]+[^ ]+[[:space:]]+/, "", line); if (total ~ /^[0-9]+$/ && avail ~ /^[0-9]+$/ && line != "" && index(line, "|") == 0) { printf "MOUNT=%s|%s|%s\n", line, total, avail; n++ } }' || true"#;

const WINDOWS_MONITOR_SCRIPT: &str = r#"if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) { exit 42 }
Write-Output 'PLATFORM=WINDOWS'
$ErrorActionPreference = 'Stop'
$culture = [System.Globalization.CultureInfo]::InvariantCulture
$os = Get-CimInstance Win32_OperatingSystem
$disk = Get-CimInstance Win32_LogicalDisk | Where-Object DeviceID -eq $env:SystemDrive | Select-Object -First 1
$uptime = [math]::Max(0, [math]::Floor(((Get-Date) - $os.LastBootUpTime).TotalSeconds))
Write-Output "HOST=$env:COMPUTERNAME"
Write-Output "OS=$($os.Caption) $($os.Version)"
Write-Output "UPTIME=$uptime"
Write-Output "MEM_TOTAL=$($os.TotalVisibleMemorySize)"
Write-Output "MEM_AVAILABLE=$($os.FreePhysicalMemory)"
if ($null -ne $disk.Size) { Write-Output "ROOT_TOTAL=$([math]::Floor($disk.Size / 1024))" }
if ($null -ne $disk.FreeSpace) { Write-Output "ROOT_AVAILABLE=$([math]::Floor($disk.FreeSpace / 1024))" }
try {
  $localDisks = @(Get-CimInstance Win32_LogicalDisk -ErrorAction Stop | Where-Object { $_.DriveType -eq 3 -and $null -ne $_.Size -and $_.Size -gt 0 } | Select-Object -First 12)
  foreach ($localDisk in $localDisks) {
    $mountPath = "$($localDisk.DeviceID)\"
    if ($mountPath.IndexOf('|') -lt 0) {
      Write-Output "MOUNT=$mountPath|$([math]::Floor($localDisk.Size / 1024))|$([math]::Floor($localDisk.FreeSpace / 1024))"
    }
  }
} catch {}
try {
  $processors = @(Get-CimInstance Win32_Processor -ErrorAction Stop)
  $cpuLoad = $processors | Measure-Object -Property LoadPercentage -Average
  if ($null -ne $cpuLoad.Average) { Write-Output "CPU_PERCENT=$(([double]$cpuLoad.Average).ToString('0.##', $culture))" }
} catch {}
try {
  $pageFiles = @(Get-CimInstance Win32_PageFileUsage -ErrorAction Stop)
  if ($pageFiles.Count -gt 0) {
    $swapTotal = [double](($pageFiles | Measure-Object -Property AllocatedBaseSize -Sum).Sum) * 1024
    $swapUsed = [double](($pageFiles | Measure-Object -Property CurrentUsage -Sum).Sum) * 1024
    Write-Output "SWAP_TOTAL=$([math]::Round($swapTotal).ToString('0', $culture))"
    Write-Output "SWAP_USED=$([math]::Round($swapUsed).ToString('0', $culture))"
  }
} catch {}
function Get-NetworkTotals {
  try {
    $rows = @(Get-NetAdapterStatistics -ErrorAction Stop | Where-Object { $_.Name -notmatch 'loopback|teredo|isatap' })
    if ($rows.Count -eq 0) { return $null }
    $received = [double](($rows | Measure-Object -Property ReceivedBytes -Sum).Sum)
    $sent = [double](($rows | Measure-Object -Property SentBytes -Sum).Sum)
    return [pscustomobject]@{ Received = $received; Sent = $sent }
  } catch { return $null }
}
$networkWatch = [Diagnostics.Stopwatch]::StartNew()
$networkBefore = Get-NetworkTotals
Start-Sleep -Milliseconds 1000
$networkAfter = Get-NetworkTotals
$networkWatch.Stop()
if ($null -ne $networkBefore -and $null -ne $networkAfter -and $networkWatch.Elapsed.TotalSeconds -gt 0) {
  $receivedDelta = $networkAfter.Received - $networkBefore.Received
  $sentDelta = $networkAfter.Sent - $networkBefore.Sent
  if ($receivedDelta -ge 0) { Write-Output "NET_RX_BPS=$([math]::Round($receivedDelta / $networkWatch.Elapsed.TotalSeconds).ToString('0', $culture))" }
  if ($sentDelta -ge 0) { Write-Output "NET_TX_BPS=$([math]::Round($sentDelta / $networkWatch.Elapsed.TotalSeconds).ToString('0', $culture))" }
}
"#;

const NETWORK_INSPECTION_PROBE: &str = r#"LC_ALL=C; export LC_ALL
if [ ! -d /sys/class/net ] || ! command -v ip >/dev/null 2>&1 || ! command -v awk >/dev/null 2>&1 || ! command -v od >/dev/null 2>&1 || ! command -v tr >/dev/null 2>&1; then
  printf 'PLATFORM=UNSUPPORTED\n'
  exit 0
fi
hex() { printf '%s' "$1" | od -An -tx1 | tr -d ' \011\012\015'; }
printf 'PLATFORM=LINUX\n'
interface_count=0
for directory in /sys/class/net/*; do
  [ -e "$directory" ] || continue
  interface_count=$((interface_count + 1))
  [ "$interface_count" -le 128 ] || break
  name=${directory##*/}
  state=$(cat "$directory/operstate" 2>/dev/null | tr -d '\012\015')
  mtu=$(cat "$directory/mtu" 2>/dev/null | tr -d '\012\015')
  received=$(cat "$directory/statistics/rx_bytes" 2>/dev/null | tr -d '\012\015')
  transmitted=$(cat "$directory/statistics/tx_bytes" 2>/dev/null | tr -d '\012\015')
  mac=$(cat "$directory/address" 2>/dev/null | tr -d '\012\015')
  speed=$(cat "$directory/speed" 2>/dev/null | tr -d '\012\015')
  rx_packets=$(cat "$directory/statistics/rx_packets" 2>/dev/null | tr -d '\012\015')
  tx_packets=$(cat "$directory/statistics/tx_packets" 2>/dev/null | tr -d '\012\015')
  rx_errors=$(cat "$directory/statistics/rx_errors" 2>/dev/null | tr -d '\012\015')
  tx_errors=$(cat "$directory/statistics/tx_errors" 2>/dev/null | tr -d '\012\015')
  addresses=$(ip -o addr show dev "$name" 2>/dev/null | awk '{print $4}' | paste -sd, -)
  loopback=0
  [ "$name" = lo ] && loopback=1
  printf 'I\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$(hex "$name")" "$(hex "$state")" "$(hex "$addresses")" "$mtu" "$received" "$transmitted" "$loopback" "$(hex "$mac")" "$speed" "$rx_packets" "$tx_packets" "$rx_errors" "$tx_errors"
done
if command -v ss >/dev/null 2>&1; then
  ss -H -tunap 2>/dev/null | head -n 501 | awk '
    NF >= 6 {
      details = ""
      for (i = 7; i <= NF; i++) details = details (i > 7 ? " " : "") $i
      gsub(/[\t\r\n]/, " ", details)
      printf "E2\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n", $1, $2, $5, $6, substr(details, 1, 512), $3, $4
    }'
fi
ip -o route show table all 2>/dev/null | head -n 501 | awk '
  NF >= 1 {
    idx = 1
    route_type = "unicast"
    if ($1 ~ /^(local|broadcast|unreachable|blackhole|prohibit|throw|nat|anycast|multicast)$/) {
      route_type = $1
      idx = 2
    }
    if (idx > NF) next
    destination = $idx
    gateway = ""
    iface = ""
    metric = ""
    proto = ""
    tbl = "main"
    scope = ""
    src = ""
    for (i = idx + 1; i < NF; i++) {
      if ($i == "via") { gateway = $(i + 1); i++ }
      else if ($i == "dev") { iface = $(i + 1); i++ }
      else if ($i == "metric") { metric = $(i + 1); i++ }
      else if ($i == "proto") { proto = $(i + 1); i++ }
      else if ($i == "table") { tbl = $(i + 1); i++ }
      else if ($i == "scope") { scope = $(i + 1); i++ }
      else if ($i == "src") { src = $(i + 1); i++ }
    }
    printf "T2\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n", destination, gateway, iface, metric, proto, tbl, scope, src, route_type
  }'"#;

const WINDOWS_NETWORK_SCRIPT: &str = r#"if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) { exit 42 }
Write-Output 'PLATFORM=WINDOWS'
$ErrorActionPreference = 'Continue'
function Encode-Text([string]$value) {
  if ([string]::IsNullOrEmpty($value)) { return '' }
  return [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($value))
}
$adapters = @(Get-NetAdapter -IncludeHidden -ErrorAction SilentlyContinue | Sort-Object -Property ifIndex | Select-Object -First 128)
foreach ($adapter in $adapters) {
  $addresses = @((Get-NetIPAddress -InterfaceIndex $adapter.ifIndex -ErrorAction SilentlyContinue | ForEach-Object { "$($_.IPAddress)/$($_.PrefixLength)" })) -join ','
  $received = ''
  $transmitted = ''
  try {
    $statistics = Get-NetAdapterStatistics -InterfaceIndex $adapter.ifIndex -ErrorAction Stop
    $received = [uint64]$statistics.ReceivedBytes
    $transmitted = [uint64]$statistics.SentBytes
  } catch {}
  $loopback = if ($adapter.InterfaceDescription -match 'Loopback') { 1 } else { 0 }
  Write-Output ("I`t{0}`t{1}`t{2}`t{3}`t{4}`t{5}`t{6}" -f (Encode-Text $adapter.Name), (Encode-Text ([string]$adapter.Status)), (Encode-Text $addresses), $adapter.MtuSize, $received, $transmitted, $loopback)
}
$processNames = @{}
Get-Process -ErrorAction SilentlyContinue | ForEach-Object { $processNames[[uint32]$_.Id] = [string]$_.ProcessName }
function Process-Name([uint32]$processId) {
  if ($processId -eq 0) { return '' }
  if ($processNames.ContainsKey($processId)) { return $processNames[$processId] }
  return ''
}
$tcp = @(Get-NetTCPConnection -ErrorAction SilentlyContinue | Select-Object -First 501)
foreach ($endpoint in $tcp) {
  Write-Output ("E`t{0}`t{1}`t{2}`t{3}`t{4}`t{5}`t{6}`t{7}" -f (Encode-Text 'tcp'), (Encode-Text ([string]$endpoint.State)), (Encode-Text $endpoint.LocalAddress), $endpoint.LocalPort, (Encode-Text $endpoint.RemoteAddress), $endpoint.RemotePort, $endpoint.OwningProcess, (Encode-Text (Process-Name $endpoint.OwningProcess)))
}
$remaining = [Math]::Max(0, 501 - $tcp.Count)
if ($remaining -gt 0) {
  $udp = @(Get-NetUDPEndpoint -ErrorAction SilentlyContinue | Select-Object -First $remaining)
  foreach ($endpoint in $udp) {
    Write-Output ("E`t{0}`t{1}`t{2}`t{3}`t{4}`t{5}`t{6}`t{7}" -f (Encode-Text 'udp'), (Encode-Text 'UNCONN'), (Encode-Text $endpoint.LocalAddress), $endpoint.LocalPort, '', '', $endpoint.OwningProcess, (Encode-Text (Process-Name $endpoint.OwningProcess)))
  }
}
$routes = @(Get-NetRoute -ErrorAction SilentlyContinue | Sort-Object -Property RouteMetric | Select-Object -First 501)
foreach ($route in $routes) {
  $alias = ''
  try { $alias = [string](Get-NetAdapter -InterfaceIndex $route.InterfaceIndex -IncludeHidden -ErrorAction Stop).Name } catch {}
  Write-Output ("T`t{0}`t{1}`t{2}`t{3}`t{4}" -f (Encode-Text $route.DestinationPrefix), (Encode-Text $route.NextHop), (Encode-Text $alias), $route.RouteMetric, (Encode-Text ([string]$route.Protocol)))
}"#;

fn windows_network_command() -> String {
    powershell_script_command(WINDOWS_NETWORK_SCRIPT)
}

const PROCESS_LIST_PROBE_BY_CPU: &str = r#"LC_ALL=C; export LC_ALL
if ! command -v ps >/dev/null 2>&1 || ! command -v awk >/dev/null 2>&1 || ! command -v sort >/dev/null 2>&1 || ! command -v head >/dev/null 2>&1; then
  printf 'PLATFORM=UNSUPPORTED\n'
  exit 0
fi
printf 'PLATFORM=POSIX\n'
base=$(ps -e -o pid= -o ppid= -o user= -o pcpu= -o time= -o rss= -o vsz= -o stat= 2>/dev/null | sort -k4,4nr -k6,6nr | head -n 101)
[ -n "$base" ] || exit 0
pids=$(printf '%s\n' "$base" | awk '$1 ~ /^[0-9]+$/ { printf "%s%s", sep, $1; sep="," }')
[ -n "$pids" ] || exit 0
{
  printf '%s\n' "$base" | awk '$1 ~ /^[0-9]+$/ { printf "B\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n", $1, $2, $3, $4, $5, $6, $7, $8 }'
  ps -p "$pids" -o pid= -o etimes= 2>/dev/null | awk '$1 ~ /^[0-9]+$/ { printf "E\t%s\t%s\n", $1, $2 }'
  ps -p "$pids" -o pid= -o nlwp= 2>/dev/null | awk '$1 ~ /^[0-9]+$/ { printf "N\t%s\t%s\n", $1, $2 }'
  ps -p "$pids" -o pid= -o lstart= 2>/dev/null | awk '{ pid=$1; if (pid ~ /^[0-9]+$/) { sub(/^[ \t]*[0-9]+[ \t]+/, ""); gsub(/[\t\r\n]/, " "); printf "S\t%s\t%s\n", pid, $0 } }'
  ps -p "$pids" -o pid= -o comm= 2>/dev/null | awk '{ pid=$1; if (pid ~ /^[0-9]+$/) { sub(/^[ \t]*[0-9]+[ \t]+/, ""); gsub(/[\t\r\n]/, " "); printf "C\t%s\t%s\n", pid, substr($0, 1, 128) } }'
  ps -p "$pids" -o pid= -o args= 2>/dev/null | awk '{ pid=$1; if (pid ~ /^[0-9]+$/) { sub(/^[ \t]*[0-9]+[ \t]+/, ""); gsub(/[\t\r\n]/, " "); printf "A\t%s\t%s\n", pid, substr($0, 1, 384) } }'
  if [ -d /proc ]; then
    paths=$(printf '%s\n' "$base" | awk '$1 ~ /^[0-9]+$/ { printf "/proc/%s/exe /proc/%s/cwd ", $1, $1 }')
    ls -ld $paths 2>/dev/null | awk '
      / -> / {
        idx = index($0, " -> ")
        left = substr($0, 1, idx - 1)
        target = substr($0, idx + 4)
        gsub(/[\t\r\n]/, " ", target)
        if (match(left, /\/proc\/[0-9]+\/(exe|cwd)$/)) {
          p = substr(left, RSTART + 6, RLENGTH - 6)
          split(p, parts, "/")
          if (parts[2] == "exe") printf "X\t%s\t%s\n", parts[1], substr(target, 1, 256)
          else if (parts[2] == "cwd") printf "W\t%s\t%s\n", parts[1], substr(target, 1, 256)
        }
      }'
  fi
} | awk -F '\t' '
  $1 == "B" { order[++n] = $2; ppid[$2]=$3; user[$2]=$4; cpu[$2]=$5; ctime[$2]=$6; rss[$2]=$7; vsz[$2]=$8; stat[$2]=$9; next }
  $1 == "E" { etime[$2]=$3; next }
  $1 == "N" { nlwp[$2]=$3; next }
  $1 == "S" { lstart[$2]=$3; next }
  $1 == "C" { comm[$2]=$3; next }
  $1 == "A" { args[$2]=$3; next }
  $1 == "X" { exe[$2]=$3; next }
  $1 == "W" { cwd[$2]=$3; next }
  END {
    for (i = 1; i <= n; i++) {
      p = order[i]
      if (comm[p] == "") continue
      printf "P2\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n", p, ppid[p], user[p], cpu[p], ctime[p], rss[p], stat[p], lstart[p], etime[p], comm[p], vsz[p], nlwp[p], exe[p], cwd[p], args[p]
    }
  }'"#;

const PROCESS_LIST_PROBE_BY_MEMORY: &str = r#"LC_ALL=C; export LC_ALL
if ! command -v ps >/dev/null 2>&1 || ! command -v awk >/dev/null 2>&1 || ! command -v sort >/dev/null 2>&1 || ! command -v head >/dev/null 2>&1; then
  printf 'PLATFORM=UNSUPPORTED\n'
  exit 0
fi
printf 'PLATFORM=POSIX\n'
base=$(ps -e -o pid= -o ppid= -o user= -o pcpu= -o time= -o rss= -o vsz= -o stat= 2>/dev/null | sort -k6,6nr -k4,4nr | head -n 101)
[ -n "$base" ] || exit 0
pids=$(printf '%s\n' "$base" | awk '$1 ~ /^[0-9]+$/ { printf "%s%s", sep, $1; sep="," }')
[ -n "$pids" ] || exit 0
{
  printf '%s\n' "$base" | awk '$1 ~ /^[0-9]+$/ { printf "B\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n", $1, $2, $3, $4, $5, $6, $7, $8 }'
  ps -p "$pids" -o pid= -o etimes= 2>/dev/null | awk '$1 ~ /^[0-9]+$/ { printf "E\t%s\t%s\n", $1, $2 }'
  ps -p "$pids" -o pid= -o nlwp= 2>/dev/null | awk '$1 ~ /^[0-9]+$/ { printf "N\t%s\t%s\n", $1, $2 }'
  ps -p "$pids" -o pid= -o lstart= 2>/dev/null | awk '{ pid=$1; if (pid ~ /^[0-9]+$/) { sub(/^[ \t]*[0-9]+[ \t]+/, ""); gsub(/[\t\r\n]/, " "); printf "S\t%s\t%s\n", pid, $0 } }'
  ps -p "$pids" -o pid= -o comm= 2>/dev/null | awk '{ pid=$1; if (pid ~ /^[0-9]+$/) { sub(/^[ \t]*[0-9]+[ \t]+/, ""); gsub(/[\t\r\n]/, " "); printf "C\t%s\t%s\n", pid, substr($0, 1, 128) } }'
  ps -p "$pids" -o pid= -o args= 2>/dev/null | awk '{ pid=$1; if (pid ~ /^[0-9]+$/) { sub(/^[ \t]*[0-9]+[ \t]+/, ""); gsub(/[\t\r\n]/, " "); printf "A\t%s\t%s\n", pid, substr($0, 1, 384) } }'
  if [ -d /proc ]; then
    paths=$(printf '%s\n' "$base" | awk '$1 ~ /^[0-9]+$/ { printf "/proc/%s/exe /proc/%s/cwd ", $1, $1 }')
    ls -ld $paths 2>/dev/null | awk '
      / -> / {
        idx = index($0, " -> ")
        left = substr($0, 1, idx - 1)
        target = substr($0, idx + 4)
        gsub(/[\t\r\n]/, " ", target)
        if (match(left, /\/proc\/[0-9]+\/(exe|cwd)$/)) {
          p = substr(left, RSTART + 6, RLENGTH - 6)
          split(p, parts, "/")
          if (parts[2] == "exe") printf "X\t%s\t%s\n", parts[1], substr(target, 1, 256)
          else if (parts[2] == "cwd") printf "W\t%s\t%s\n", parts[1], substr(target, 1, 256)
        }
      }'
  fi
} | awk -F '\t' '
  $1 == "B" { order[++n] = $2; ppid[$2]=$3; user[$2]=$4; cpu[$2]=$5; ctime[$2]=$6; rss[$2]=$7; vsz[$2]=$8; stat[$2]=$9; next }
  $1 == "E" { etime[$2]=$3; next }
  $1 == "N" { nlwp[$2]=$3; next }
  $1 == "S" { lstart[$2]=$3; next }
  $1 == "C" { comm[$2]=$3; next }
  $1 == "A" { args[$2]=$3; next }
  $1 == "X" { exe[$2]=$3; next }
  $1 == "W" { cwd[$2]=$3; next }
  END {
    for (i = 1; i <= n; i++) {
      p = order[i]
      if (comm[p] == "") continue
      printf "P2\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n", p, ppid[p], user[p], cpu[p], ctime[p], rss[p], stat[p], lstart[p], etime[p], comm[p], vsz[p], nlwp[p], exe[p], cwd[p], args[p]
    }
  }'"#;

fn posix_process_probe(sort_by: ProcessSortBy) -> &'static str {
    match sort_by {
        ProcessSortBy::Cpu => PROCESS_LIST_PROBE_BY_CPU,
        ProcessSortBy::Memory => PROCESS_LIST_PROBE_BY_MEMORY,
    }
}

const WINDOWS_PROCESS_SCRIPT_BY_CPU: &str = r#"if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) { exit 42 }
Write-Output 'PLATFORM=WINDOWS'
$ErrorActionPreference = 'Continue'
$culture = [System.Globalization.CultureInfo]::InvariantCulture
$items = Get-Process -ErrorAction SilentlyContinue | Sort-Object -Property CPU,WorkingSet64 -Descending | Select-Object -First 101
foreach ($process in $items) {
  $cpu = ''
  $memory = ''
  $virtualMemory = ''
  $threads = ''
  $path = ''
  $start = 0
  $startMs = ''
  $parent = ''
  try { if ($null -ne $process.CPU) { $cpu = ([double]$process.CPU).ToString('0.###', $culture) } } catch {}
  try { $memory = [int64]$process.WorkingSet64 } catch {}
  try { $virtualMemory = [int64]$process.VirtualMemorySize64 } catch {}
  try { $threads = [int64]$process.Threads.Count } catch {}
  try { if ($process.Path) { $path = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes([string]$process.Path)) } } catch {}
  try { $start = [int64]($process.StartTime.ToUniversalTime().Ticks) } catch {}
  try { $startMs = [DateTimeOffset]::new($process.StartTime.ToUniversalTime()).ToUnixTimeMilliseconds() } catch {}
  try { if ($null -ne $process.Parent) { $parent = [int64]$process.Parent.Id } } catch {}
  $name = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes([string]$process.ProcessName))
  Write-Output ("P`t{0}`t{1}`t{2}`t{3}`t{4}`t{5}`t{6}`t{7}`t{8}`t{9}" -f $process.Id, $parent, $cpu, $memory, $start, $startMs, $name, $virtualMemory, $threads, $path)
}"#;

const WINDOWS_PROCESS_SCRIPT_BY_MEMORY: &str = r#"if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) { exit 42 }
Write-Output 'PLATFORM=WINDOWS'
$ErrorActionPreference = 'Continue'
$culture = [System.Globalization.CultureInfo]::InvariantCulture
$items = Get-Process -ErrorAction SilentlyContinue | Sort-Object -Property WorkingSet64,CPU -Descending | Select-Object -First 101
foreach ($process in $items) {
  $cpu = ''
  $memory = ''
  $virtualMemory = ''
  $threads = ''
  $path = ''
  $start = 0
  $startMs = ''
  $parent = ''
  try { if ($null -ne $process.CPU) { $cpu = ([double]$process.CPU).ToString('0.###', $culture) } } catch {}
  try { $memory = [int64]$process.WorkingSet64 } catch {}
  try { $virtualMemory = [int64]$process.VirtualMemorySize64 } catch {}
  try { $threads = [int64]$process.Threads.Count } catch {}
  try { if ($process.Path) { $path = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes([string]$process.Path)) } } catch {}
  try { $start = [int64]($process.StartTime.ToUniversalTime().Ticks) } catch {}
  try { $startMs = [DateTimeOffset]::new($process.StartTime.ToUniversalTime()).ToUnixTimeMilliseconds() } catch {}
  try { if ($null -ne $process.Parent) { $parent = [int64]$process.Parent.Id } } catch {}
  $name = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes([string]$process.ProcessName))
  Write-Output ("P`t{0}`t{1}`t{2}`t{3}`t{4}`t{5}`t{6}`t{7}`t{8}`t{9}" -f $process.Id, $parent, $cpu, $memory, $start, $startMs, $name, $virtualMemory, $threads, $path)
}"#;

fn windows_process_script(sort_by: ProcessSortBy) -> &'static str {
    match sort_by {
        ProcessSortBy::Cpu => WINDOWS_PROCESS_SCRIPT_BY_CPU,
        ProcessSortBy::Memory => WINDOWS_PROCESS_SCRIPT_BY_MEMORY,
    }
}

fn windows_process_command(sort_by: ProcessSortBy) -> String {
    powershell_script_command(windows_process_script(sort_by))
}

fn windows_terminate_command(pid: u32, start_time_ticks: u64) -> String {
    let script = format!(
        r#"if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) {{ exit 42 }}
$ErrorActionPreference = 'Stop'
try {{
  $process = Get-Process -Id {pid} -ErrorAction Stop
  $start = [int64]($process.StartTime.ToUniversalTime().Ticks)
}} catch {{ Write-Output 'PROCESS_TARGET_MISSING'; exit 44 }}
if ($start -ne {start_time_ticks}) {{ Write-Output 'PROCESS_IDENTITY_CHANGED'; exit 44 }}
try {{ Stop-Process -Id {pid} -ErrorAction Stop }} catch {{ exit 45 }}
Write-Output 'PROCESS_SIGNAL_SENT'"#
    );
    powershell_script_command(&script)
}

fn powershell_script_command(script: &str) -> String {
    let script_utf16le = script
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect::<Vec<_>>();
    format!(
        "powershell.exe -NoLogo -NoProfile -NonInteractive -EncodedCommand {}",
        BASE64_STANDARD.encode(script_utf16le)
    )
}

fn posix_terminate_command(
    pid: u32,
    start_marker_hex: &str,
    name_marker_hex: &str,
    signal: ProcessSignal,
) -> String {
    let signal_flag = posix_signal_flag(signal);
    format!(
        r#"LC_ALL=C; export LC_ALL
current_start_hex=$(ps -p {pid} -o lstart= 2>/dev/null | tr -d '\012\015' | od -An -tx1 | tr -d ' \011\012\015')
current_name=$(ps -p {pid} -o comm= 2>/dev/null | tr -d '\012\015')
case "$current_name" in /*) current_name=${{current_name##*/}};; esac
current_name_hex=$(printf '%s' "$current_name" | cut -c 1-128 | od -An -tx1 | tr -d ' \011\012\015')
if [ -z "$current_start_hex" ] || [ -z "$current_name_hex" ]; then printf 'PROCESS_TARGET_MISSING\n'; exit 44; fi
if [ "$current_start_hex" != "{start_marker_hex}" ] || [ "$current_name_hex" != "{name_marker_hex}" ]; then printf 'PROCESS_IDENTITY_CHANGED\n'; exit 44; fi
kill -{signal_flag} {pid} 2>/dev/null || exit 45
printf 'PROCESS_SIGNAL_SENT\n'"#
    )
}

fn encode_hex_bytes(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn sanitize_plain_process_name(value: &str) -> Option<String> {
    let trimmed = value.trim_end_matches(['\r', '\n']);
    let basename = if trimmed.starts_with('/') || trimmed.contains('\\') {
        trimmed.rsplit(['/', '\\']).next().unwrap_or_default()
    } else {
        trimmed
    };
    let mut name = String::new();
    for character in basename.chars().take(96) {
        if character.is_control() || character == '\n' || character == '\r' {
            name.push(' ');
        } else {
            name.push(character);
        }
    }
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

fn parse_posix_process_output(
    output: &str,
    collected_at_ms: u64,
) -> Result<ParsedProcesses, AppError> {
    if !output.lines().any(|line| line.trim() == "PLATFORM=POSIX") {
        return Err(process_probe_error());
    }
    let records = output
        .lines()
        .filter(|line| line.starts_with("P\t") || line.starts_with("P2\t"))
        .collect::<Vec<_>>();
    let truncated = records.len() > 100;
    let mut processes = Vec::with_capacity(records.len().min(100));
    let mut identities = HashMap::new();
    for record in records.into_iter().take(100) {
        let fields = record.split('\t').collect::<Vec<_>>();
        let is_plain = fields.first().copied() == Some("P2");
        if is_plain {
            if fields.len() != 16 {
                continue;
            }
        } else if fields.len() != 11 && fields.len() != 16 {
            continue;
        }
        let Ok(pid) = fields[1].parse::<u32>() else {
            continue;
        };
        let (start_marker_hex, name_marker_hex, name, user) = if is_plain {
            let raw_name = fields[10].trim_end_matches(['\r', '\n']);
            let marker_name = if raw_name.starts_with('/') {
                raw_name.rsplit('/').next().unwrap_or(raw_name)
            } else {
                raw_name
            };
            let marker_name_bounded: String = marker_name.chars().take(128).collect();
            let raw_start = fields[8].trim_end_matches(['\r', '\n']);
            (
                encode_hex_bytes(raw_start.as_bytes()),
                encode_hex_bytes(marker_name_bounded.as_bytes()),
                sanitize_plain_process_name(raw_name).unwrap_or_else(|| "unknown".to_owned()),
                sanitize_probe_label(fields[3], 128),
            )
        } else {
            (
                fields[8].to_owned(),
                fields[10].to_owned(),
                decode_process_name(fields[10], true).unwrap_or_else(|| "unknown".to_owned()),
                decode_process_name(fields[3], true),
            )
        };
        let identity_valid = pid > 1
            && is_hex_marker(&start_marker_hex, 512)
            && !start_marker_hex.is_empty()
            && is_hex_marker(&name_marker_hex, 256)
            && !name_marker_hex.is_empty();
        if identity_valid {
            identities.insert(
                pid,
                ProcessIdentity::Posix {
                    start_marker_hex,
                    name_marker_hex,
                },
            );
        }
        let memory_bytes = fields[6]
            .parse::<u64>()
            .ok()
            .and_then(|kib| kib.checked_mul(1024));
        let (virtual_memory_bytes, threads, executable_path, working_directory, command_line) =
            if fields.len() == 16 {
                let virtual_memory_bytes = fields[11]
                    .parse::<u64>()
                    .ok()
                    .and_then(|kib| kib.checked_mul(1024));
                let threads = fields[12].parse::<u32>().ok().filter(|count| *count > 0);
                let executable_path = if is_plain {
                    sanitize_probe_label(fields[13], 512)
                } else {
                    decode_probe_text(fields[13], true, 512)
                };
                let working_directory = if is_plain {
                    sanitize_probe_label(fields[14], 512)
                } else {
                    decode_probe_text(fields[14], true, 512)
                };
                let raw_command = if is_plain {
                    sanitize_probe_label(fields[15], 512)
                } else {
                    decode_probe_text(fields[15], true, 512)
                };
                let command_line = raw_command.map(|raw| redact_process_command_line(&raw));
                (
                    virtual_memory_bytes,
                    threads,
                    executable_path,
                    working_directory,
                    command_line,
                )
            } else {
                (None, None, None, None, None)
            };
        processes.push(ProcessEntry {
            pid,
            parent_pid: fields[2].parse::<u32>().ok(),
            name,
            user,
            cpu_percent: parse_process_float(fields[4]),
            cpu_time_seconds: parse_posix_cpu_time(fields[5]),
            memory_bytes,
            virtual_memory_bytes,
            threads,
            state: sanitize_process_state(fields[7]),
            started_at_ms: fields[9]
                .parse::<u64>()
                .ok()
                .and_then(|seconds| seconds.checked_mul(1_000))
                .and_then(|milliseconds| collected_at_ms.checked_sub(milliseconds)),
            executable_path,
            working_directory,
            command_line,
            can_terminate: identity_valid,
        });
    }
    Ok(ParsedProcesses {
        processes,
        identities,
        truncated,
    })
}

fn parse_windows_process_output(output: &str) -> Result<ParsedProcesses, AppError> {
    if !output.lines().any(|line| line.trim() == "PLATFORM=WINDOWS") {
        return Err(process_probe_error());
    }
    let records = output
        .lines()
        .filter(|line| line.starts_with("P\t"))
        .collect::<Vec<_>>();
    let truncated = records.len() > 100;
    let mut processes = Vec::with_capacity(records.len().min(100));
    let mut identities = HashMap::new();
    for record in records.into_iter().take(100) {
        let fields = record.split('\t').collect::<Vec<_>>();
        if fields.len() != 8 && fields.len() != 11 {
            continue;
        }
        let Ok(pid) = fields[1].parse::<u32>() else {
            continue;
        };
        let name = decode_process_name(fields[7], false).unwrap_or_else(|| "unknown".to_owned());
        let start_time_ticks = fields[5].parse::<u64>().unwrap_or_default();
        let identity_valid = pid > 1 && start_time_ticks > 0;
        if identity_valid {
            identities.insert(pid, ProcessIdentity::Windows { start_time_ticks });
        }
        let (virtual_memory_bytes, threads, executable_path) = if fields.len() == 11 {
            (
                fields[8].parse::<u64>().ok(),
                fields[9].parse::<u32>().ok().filter(|count| *count > 0),
                decode_probe_text(fields[10], false, 512),
            )
        } else {
            (None, None, None)
        };
        processes.push(ProcessEntry {
            pid,
            parent_pid: fields[2].parse::<u32>().ok(),
            name,
            user: None,
            cpu_percent: None,
            cpu_time_seconds: parse_process_float(fields[3]),
            memory_bytes: fields[4].parse::<u64>().ok(),
            virtual_memory_bytes,
            threads,
            state: None,
            started_at_ms: fields[6].parse::<u64>().ok(),
            executable_path,
            working_directory: None,
            command_line: None,
            can_terminate: identity_valid,
        });
    }
    Ok(ParsedProcesses {
        processes,
        identities,
        truncated,
    })
}

fn is_sensitive_command_key(key: &str) -> bool {
    let normalized = key
        .trim_start_matches('-')
        .trim_start_matches('D')
        .to_ascii_lowercase();
    let sensitive_fragments = [
        "password",
        "passwd",
        "passphrase",
        "secret",
        "token",
        "api_key",
        "apikey",
        "api-key",
        "access_key",
        "access-key",
        "accesskey",
        "private_key",
        "private-key",
        "credential",
        "client_secret",
        "client-secret",
        "auth_key",
        "auth-key",
        "mysql_pwd",
        "pgpassword",
        "redis_password",
    ];
    sensitive_fragments
        .iter()
        .any(|fragment| normalized.contains(fragment))
}

fn is_sensitive_flag_taking_next_token(token: &str) -> bool {
    let lower = token.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "--password"
            | "-password"
            | "--passwd"
            | "-passwd"
            | "--pass"
            | "-pass"
            | "--passphrase"
            | "--secret"
            | "-secret"
            | "--token"
            | "-token"
            | "--auth-token"
            | "--access-token"
            | "--api-key"
            | "--apikey"
            | "--client-secret"
            | "--private-key"
            | "-pw"
            | "-pwd"
            | "--pwd"
    )
}

fn is_non_secret_boolean_value(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "true" | "false" | "on" | "off" | "yes" | "no"
    )
}

fn redact_url_credentials(token: &str) -> String {
    let Some(scheme_index) = token.find("://") else {
        return token.to_owned();
    };
    let authority_start = scheme_index + 3;
    let rest = &token[authority_start..];
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let Some(at_index) = authority.rfind('@') else {
        return token.to_owned();
    };
    let userinfo = &authority[..at_index];
    let Some(colon_index) = userinfo.find(':') else {
        return token.to_owned();
    };
    let username = &userinfo[..colon_index];
    format!(
        "{}{}:[REDACTED]{}",
        &token[..authority_start],
        username,
        &rest[at_index..]
    )
}

fn redact_process_command_line(value: &str) -> String {
    let mut output = Vec::new();
    let mut redact_next = false;
    for raw_token in value.split_whitespace() {
        if redact_next {
            output.push("[REDACTED]".to_owned());
            redact_next = false;
            continue;
        }
        let lower = raw_token.to_ascii_lowercase();
        if lower == "bearer" || lower == "basic" {
            output.push(raw_token.to_owned());
            redact_next = true;
            continue;
        }
        if is_sensitive_flag_taking_next_token(raw_token) {
            output.push(raw_token.to_owned());
            redact_next = true;
            continue;
        }
        if let Some((key, val)) = raw_token.split_once('=') {
            if is_sensitive_command_key(key) && !val.is_empty() && !is_non_secret_boolean_value(val)
            {
                output.push(format!("{key}=[REDACTED]"));
                continue;
            }
        }
        output.push(redact_url_credentials(raw_token));
    }
    output.join(" ")
}

fn parse_process_float(value: &str) -> Option<f64> {
    value
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && *value >= 0.0 && *value <= 1_000_000.0)
}

fn parse_posix_cpu_time(value: &str) -> Option<f64> {
    let (days, time) = if let Some((days, time)) = value.split_once('-') {
        (days.parse::<f64>().ok()?, time)
    } else {
        (0.0, value)
    };
    let components = time.split(':').collect::<Vec<_>>();
    let seconds = match components.as_slice() {
        [minutes, seconds] => minutes.parse::<f64>().ok()? * 60.0 + seconds.parse::<f64>().ok()?,
        [hours, minutes, seconds] => {
            hours.parse::<f64>().ok()? * 3600.0
                + minutes.parse::<f64>().ok()? * 60.0
                + seconds.parse::<f64>().ok()?
        }
        _ => return None,
    };
    let total = days * 86_400.0 + seconds;
    (total.is_finite() && total >= 0.0).then_some(total)
}

fn sanitize_process_state(value: &str) -> Option<String> {
    if value.is_empty()
        || value.len() > 8
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-+?<>".contains(&byte))
    {
        return None;
    }
    Some(value.to_owned())
}

fn decode_process_name(value: &str, hexadecimal: bool) -> Option<String> {
    let bytes = if hexadecimal {
        decode_hex_marker(value, 256)?
    } else {
        BASE64_STANDARD
            .decode(value)
            .ok()?
            .into_iter()
            .take(128)
            .collect()
    };
    let decoded = String::from_utf8_lossy(&bytes);
    let basename = if decoded.starts_with('/') || decoded.contains('\\') {
        decoded.rsplit(['/', '\\']).next().unwrap_or_default()
    } else {
        decoded.as_ref()
    };
    let mut name = String::new();
    for character in basename.chars().take(96) {
        if character.is_control() || character == '\n' || character == '\r' {
            name.push(' ');
        } else {
            name.push(character);
        }
    }
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

fn is_hex_marker(value: &str, maximum_length: usize) -> bool {
    value.len() <= maximum_length
        && value.len() % 2 == 0
        && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn decode_hex_marker(value: &str, maximum_length: usize) -> Option<Vec<u8>> {
    if !is_hex_marker(value, maximum_length) {
        return None;
    }
    value
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let high = (pair[0] as char).to_digit(16)?;
            let low = (pair[1] as char).to_digit(16)?;
            Some(((high << 4) | low) as u8)
        })
        .collect()
}

fn decode_probe_text(value: &str, hexadecimal: bool, maximum_bytes: usize) -> Option<String> {
    if value.is_empty() {
        return None;
    }
    let bytes = if hexadecimal {
        decode_hex_marker(value, maximum_bytes.saturating_mul(2))?
    } else {
        BASE64_STANDARD.decode(value).ok()?
    };
    let mut decoded = String::new();
    for character in String::from_utf8_lossy(&bytes).chars().take(maximum_bytes) {
        if character.is_control() {
            decoded.push(' ');
        } else {
            decoded.push(character);
        }
    }
    let decoded = decoded.trim();
    (!decoded.is_empty()).then(|| decoded.to_owned())
}

fn parse_linux_network_output(
    output: &str,
    collected_at_ms: u64,
) -> Result<NetworkSnapshot, AppError> {
    if output
        .lines()
        .any(|line| line.trim() == "PLATFORM=UNSUPPORTED")
    {
        return Ok(NetworkSnapshot {
            state: MonitorState::Unsupported,
            platform: None,
            collected_at_ms,
            interfaces: Vec::new(),
            endpoints: Vec::new(),
            routes: Vec::new(),
            endpoints_truncated: false,
            routes_truncated: false,
        });
    }
    if !output.lines().any(|line| line.trim() == "PLATFORM=LINUX") {
        return Err(network_probe_error());
    }

    let interfaces = output
        .lines()
        .filter(|line| line.starts_with("I\t"))
        .take(128)
        .filter_map(|line| parse_network_interface(line, true))
        .collect::<Vec<_>>();
    let endpoint_records = output
        .lines()
        .filter(|line| line.starts_with("E\t") || line.starts_with("E2\t"))
        .collect::<Vec<_>>();
    let route_records = output
        .lines()
        .filter(|line| line.starts_with("T\t") || line.starts_with("T2\t"))
        .collect::<Vec<_>>();
    Ok(NetworkSnapshot {
        state: MonitorState::Live,
        platform: Some(NetworkPlatform::Linux),
        collected_at_ms,
        interfaces,
        endpoints: endpoint_records
            .iter()
            .take(500)
            .filter_map(|line| parse_linux_endpoint(line))
            .collect(),
        routes: route_records
            .iter()
            .take(500)
            .filter_map(|line| parse_route_entry(line, true))
            .collect(),
        endpoints_truncated: endpoint_records.len() > 500,
        routes_truncated: route_records.len() > 500,
    })
}

fn parse_windows_network_output(
    output: &str,
    collected_at_ms: u64,
) -> Result<NetworkSnapshot, AppError> {
    if !output.lines().any(|line| line.trim() == "PLATFORM=WINDOWS") {
        return Err(network_probe_error());
    }
    let interfaces = output
        .lines()
        .filter(|line| line.starts_with("I\t"))
        .take(128)
        .filter_map(|line| parse_network_interface(line, false))
        .collect::<Vec<_>>();
    let endpoint_records = output
        .lines()
        .filter(|line| line.starts_with("E\t") || line.starts_with("E2\t"))
        .collect::<Vec<_>>();
    let route_records = output
        .lines()
        .filter(|line| line.starts_with("T\t") || line.starts_with("T2\t"))
        .collect::<Vec<_>>();
    Ok(NetworkSnapshot {
        state: MonitorState::Live,
        platform: Some(NetworkPlatform::Windows),
        collected_at_ms,
        interfaces,
        endpoints: endpoint_records
            .iter()
            .take(500)
            .filter_map(|line| parse_windows_endpoint(line))
            .collect(),
        routes: route_records
            .iter()
            .take(500)
            .filter_map(|line| parse_route_entry(line, false))
            .collect(),
        endpoints_truncated: endpoint_records.len() > 500,
        routes_truncated: route_records.len() > 500,
    })
}

fn parse_network_interface(line: &str, hexadecimal: bool) -> Option<NetworkInterface> {
    let fields = line.split('\t').collect::<Vec<_>>();
    if fields.len() != 8 && fields.len() != 14 {
        return None;
    }
    let name = decode_probe_text(fields[1], hexadecimal, 128)?;
    let addresses = decode_probe_text(fields[3], hexadecimal, 1_024)
        .map(|value| {
            value
                .split(',')
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .take(32)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let (mac_address, speed_mbps, rx_packets, tx_packets, rx_errors, tx_errors) = if fields.len()
        == 14
    {
        (
            decode_probe_text(fields[8], hexadecimal, 64).filter(|mac| mac != "00:00:00:00:00:00"),
            fields[9]
                .parse::<i64>()
                .ok()
                .and_then(|value| (value > 0).then_some(value as u64)),
            fields[10].parse::<u64>().ok(),
            fields[11].parse::<u64>().ok(),
            fields[12].parse::<u64>().ok(),
            fields[13].parse::<u64>().ok(),
        )
    } else {
        (None, None, None, None, None, None)
    };
    Some(NetworkInterface {
        name,
        state: decode_probe_text(fields[2], hexadecimal, 64),
        addresses,
        mtu: fields[4].parse::<u64>().ok(),
        mac_address,
        speed_mbps,
        received_bytes: fields[5].parse::<u64>().ok(),
        transmitted_bytes: fields[6].parse::<u64>().ok(),
        rx_packets,
        tx_packets,
        rx_errors,
        tx_errors,
        loopback: fields[7] == "1",
    })
}

fn parse_linux_endpoint(line: &str) -> Option<NetworkEndpoint> {
    let fields = line.split('\t').collect::<Vec<_>>();
    let is_plain = fields.first().copied() == Some("E2");
    if is_plain {
        if fields.len() != 8 {
            return None;
        }
    } else if fields.len() != 6 && fields.len() != 8 {
        return None;
    }
    let protocol = if is_plain {
        sanitize_probe_label(fields[1], 16)?
    } else {
        decode_probe_text(fields[1], true, 16)?
    };
    let state = if is_plain {
        sanitize_probe_label(fields[2], 32)
    } else {
        decode_probe_text(fields[2], true, 32)
    };
    let local = if is_plain {
        sanitize_probe_label(fields[3], 256)?
    } else {
        decode_probe_text(fields[3], true, 256)?
    };
    let remote = if is_plain {
        sanitize_probe_label(fields[4], 256)
    } else {
        decode_probe_text(fields[4], true, 256)
    };
    let details = if is_plain {
        sanitize_probe_label(fields[5], 512).unwrap_or_default()
    } else {
        decode_probe_text(fields[5], true, 512).unwrap_or_default()
    };
    let (recv_q, send_q) = if fields.len() == 8 {
        (fields[6].parse::<u64>().ok(), fields[7].parse::<u64>().ok())
    } else {
        (None, None)
    };
    let (local_address, local_port) = split_network_endpoint(&local);
    let (remote_address, remote_port) = remote
        .as_deref()
        .map(split_network_endpoint)
        .unwrap_or((String::new(), None));
    let pid = details.split("pid=").nth(1).and_then(|value| {
        value
            .chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
            .parse()
            .ok()
    });
    let process_name = details
        .split("((\"")
        .nth(1)
        .and_then(|value| value.split('\"').next())
        .and_then(|value| sanitize_probe_label(value, 128));
    Some(NetworkEndpoint {
        protocol,
        local_address,
        local_port,
        remote_address: (!remote_address.is_empty() && remote_address != "*")
            .then_some(remote_address),
        remote_port,
        state,
        recv_q,
        send_q,
        pid,
        process_name,
    })
}

fn parse_windows_endpoint(line: &str) -> Option<NetworkEndpoint> {
    let fields = line.split('\t').collect::<Vec<_>>();
    if fields.len() != 9 {
        return None;
    }
    Some(NetworkEndpoint {
        protocol: decode_probe_text(fields[1], false, 16)?,
        state: decode_probe_text(fields[2], false, 32),
        local_address: decode_probe_text(fields[3], false, 256)?,
        local_port: fields[4].parse::<u16>().ok(),
        remote_address: decode_probe_text(fields[5], false, 256)
            .filter(|value| value != "0.0.0.0" && value != "::" && value != "*"),
        remote_port: fields[6].parse::<u16>().ok().filter(|port| *port > 0),
        recv_q: None,
        send_q: None,
        pid: fields[7].parse::<u32>().ok().filter(|pid| *pid > 0),
        process_name: decode_probe_text(fields[8], false, 128),
    })
}

fn parse_route_entry(line: &str, hexadecimal: bool) -> Option<RouteEntry> {
    let fields = line.split('\t').collect::<Vec<_>>();
    let is_plain = fields.first().copied() == Some("T2");
    if is_plain {
        if fields.len() != 10 {
            return None;
        }
    } else if fields.len() != 6 && fields.len() != 10 {
        return None;
    }
    let decode = |value: &str, limit: usize| {
        if is_plain {
            sanitize_probe_label(value, limit)
        } else {
            decode_probe_text(value, hexadecimal, limit)
        }
    };
    let (table, scope, source_address, route_type) = if fields.len() == 10 {
        (
            decode(fields[6], 64),
            decode(fields[7], 64),
            decode(fields[8], 256),
            decode(fields[9], 64),
        )
    } else {
        (None, None, None, None)
    };
    Some(RouteEntry {
        destination: decode(fields[1], 256)?,
        gateway: decode(fields[2], 256).filter(|value| value != "0.0.0.0" && value != "::"),
        interface_name: decode(fields[3], 128),
        metric: fields[4].parse::<u32>().ok(),
        protocol: decode(fields[5], 64),
        table,
        scope,
        source_address,
        route_type,
    })
}

fn split_network_endpoint(value: &str) -> (String, Option<u16>) {
    let Some((address, port)) = value.rsplit_once(':') else {
        return (value.trim_matches(['[', ']']).to_owned(), None);
    };
    (
        address.trim_matches(['[', ']']).to_owned(),
        port.parse::<u16>().ok(),
    )
}

fn sanitize_probe_label(value: &str, maximum_characters: usize) -> Option<String> {
    let sanitized = value
        .chars()
        .take(maximum_characters)
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect::<String>();
    let sanitized = sanitized.trim();
    (!sanitized.is_empty()).then(|| sanitized.to_owned())
}

async fn hash_reader<R>(
    reader: &mut R,
    cancellation: &CancellationToken,
) -> Result<(String, u64), AppError>
where
    R: AsyncRead + Unpin,
{
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; FILE_CHECKSUM_BUFFER_BYTES];
    let mut total_bytes = 0_u64;
    loop {
        let read = tokio::select! {
            biased;
            () = cancellation.cancelled() => return Err(checksum_cancelled_error()),
            result = reader.read(&mut buffer) => result.map_err(|_| checksum_read_error())?,
        };
        if read == 0 {
            break;
        }
        total_bytes = total_bytes
            .checked_add(read as u64)
            .filter(|total| *total <= FILE_CHECKSUM_MAX_BYTES)
            .ok_or_else(checksum_too_large_error)?;
        hasher.update(&buffer[..read]);
    }
    Ok((sha256_digest_hex(&hasher.finalize()), total_bytes))
}

fn sha256_digest_hex(digest: &[u8]) -> String {
    let mut output = String::with_capacity(digest.len() * 2);
    for byte in digest {
        output.push_str(&format!("{byte:02x}"));
    }
    output
}

fn local_metadata_changed(before: &std::fs::Metadata, after: &std::fs::Metadata) -> bool {
    before.len() != after.len() || before.modified().ok() != after.modified().ok()
}

fn remote_metadata_changed(before: &FileAttributes, after: &FileAttributes) -> bool {
    before.size != after.size || before.mtime != after.mtime
}

async fn scan_local_directory_tree(
    root: &std::path::Path,
    cancellation: &CancellationToken,
) -> Result<BTreeMap<String, DirectorySyncNode>, AppError> {
    let mut entries = BTreeMap::new();
    let mut directories = vec![(root.to_path_buf(), String::new(), 0_usize)];

    while let Some((directory_path, relative_parent, depth)) = directories.pop() {
        let mut directory = tokio::select! {
            biased;
            () = cancellation.cancelled() => return Err(sync_preview_cancelled_error()),
            result = tokio::fs::read_dir(&directory_path) => {
                result.map_err(|_| sync_preview_failed_error())?
            }
        };
        loop {
            let next = tokio::select! {
                biased;
                () = cancellation.cancelled() => return Err(sync_preview_cancelled_error()),
                result = directory.next_entry() => result.map_err(|_| sync_preview_failed_error())?,
            };
            let Some(entry) = next else {
                break;
            };
            let file_name = entry.file_name();
            let name = file_name
                .to_str()
                .map(str::to_owned)
                .ok_or_else(sync_preview_path_unsupported_error)?;
            if !valid_directory_sync_segment(&name) {
                return Err(sync_preview_path_unsupported_error());
            }
            let relative_path = join_relative_sync_path(&relative_parent, &name);
            if relative_path.len() > 4_096 {
                return Err(sync_preview_limit_error());
            }
            if entries.len() >= DIRECTORY_SYNC_MAX_ENTRIES {
                return Err(sync_preview_limit_error());
            }
            let path = entry.path();
            let metadata = tokio::select! {
                biased;
                () = cancellation.cancelled() => return Err(sync_preview_cancelled_error()),
                result = tokio::fs::symlink_metadata(&path) => {
                    result.map_err(|_| sync_preview_target_changed_error())?
                }
            };
            let file_type = metadata.file_type();
            let kind = if file_type.is_symlink() {
                DirectorySyncEntryKind::Symlink
            } else if file_type.is_dir() {
                DirectorySyncEntryKind::Directory
            } else if file_type.is_file() {
                DirectorySyncEntryKind::File
            } else {
                DirectorySyncEntryKind::Special
            };
            let is_directory = kind == DirectorySyncEntryKind::Directory;
            let modified_at_ms = (kind == DirectorySyncEntryKind::File)
                .then(|| metadata.modified().ok())
                .flatten()
                .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
                .map(|duration| duration.as_millis().min(u128::from(u64::MAX)) as u64);
            let node = DirectorySyncNode {
                size: (kind == DirectorySyncEntryKind::File).then_some(metadata.len()),
                kind,
                modified_at_ms,
            };
            entries.insert(relative_path.clone(), node);
            if is_directory {
                if depth >= DIRECTORY_SYNC_MAX_DEPTH {
                    return Err(sync_preview_limit_error());
                }
                directories.push((path, relative_path, depth + 1));
            }
        }
    }
    if cancellation.is_cancelled() {
        return Err(sync_preview_cancelled_error());
    }
    Ok(entries)
}

fn compare_directory_sync_trees(
    local_entries: BTreeMap<String, DirectorySyncNode>,
    remote_entries: BTreeMap<String, DirectorySyncNode>,
) -> DirectorySyncPreview {
    let local_entry_count = local_entries.len();
    let remote_entry_count = remote_entries.len();
    let paths = local_entries
        .keys()
        .chain(remote_entries.keys())
        .cloned()
        .collect::<BTreeSet<_>>();
    let mut preview = DirectorySyncPreview {
        local_entry_count,
        remote_entry_count,
        local_only_count: 0,
        remote_only_count: 0,
        metadata_different_count: 0,
        type_conflict_count: 0,
        unsupported_count: 0,
        unchanged_count: 0,
        entries: Vec::with_capacity(DIRECTORY_SYNC_MAX_RESULTS),
        truncated: false,
    };
    let mut changed_count = 0_usize;

    for relative_path in paths {
        let local = local_entries.get(&relative_path);
        let remote = remote_entries.get(&relative_path);
        let change_kind = match (local, remote) {
            (Some(local), Some(remote))
                if is_unsupported_directory_sync_node(local)
                    || is_unsupported_directory_sync_node(remote) =>
            {
                Some(DirectorySyncChangeKind::Unsupported)
            }
            (Some(local), Some(remote)) if local.kind != remote.kind => {
                Some(DirectorySyncChangeKind::TypeConflict)
            }
            (Some(local), Some(remote))
                if local.kind == DirectorySyncEntryKind::File
                    && !directory_sync_file_metadata_matches(local, remote) =>
            {
                Some(DirectorySyncChangeKind::MetadataDifferent)
            }
            (Some(_), Some(_)) => None,
            (Some(local), None) if is_unsupported_directory_sync_node(local) => {
                Some(DirectorySyncChangeKind::Unsupported)
            }
            (Some(_), None) => Some(DirectorySyncChangeKind::LocalOnly),
            (None, Some(remote)) if is_unsupported_directory_sync_node(remote) => {
                Some(DirectorySyncChangeKind::Unsupported)
            }
            (None, Some(_)) => Some(DirectorySyncChangeKind::RemoteOnly),
            (None, None) => None,
        };

        let Some(change_kind) = change_kind else {
            preview.unchanged_count += 1;
            continue;
        };
        changed_count += 1;
        match change_kind {
            DirectorySyncChangeKind::LocalOnly => preview.local_only_count += 1,
            DirectorySyncChangeKind::RemoteOnly => preview.remote_only_count += 1,
            DirectorySyncChangeKind::MetadataDifferent => preview.metadata_different_count += 1,
            DirectorySyncChangeKind::TypeConflict => preview.type_conflict_count += 1,
            DirectorySyncChangeKind::Unsupported => preview.unsupported_count += 1,
        }
        if preview.entries.len() < DIRECTORY_SYNC_MAX_RESULTS {
            preview.entries.push(DirectorySyncPreviewEntry {
                relative_path,
                change_kind,
                local_kind: local.map(|node| node.kind.clone()),
                remote_kind: remote.map(|node| node.kind.clone()),
                local_size: local.and_then(|node| node.size),
                remote_size: remote.and_then(|node| node.size),
                local_modified_at_ms: local.and_then(|node| node.modified_at_ms),
                remote_modified_at_ms: remote.and_then(|node| node.modified_at_ms),
            });
        }
    }
    preview.truncated = changed_count > preview.entries.len();
    preview
}

fn is_unsupported_directory_sync_node(node: &DirectorySyncNode) -> bool {
    match &node.kind {
        DirectorySyncEntryKind::Symlink | DirectorySyncEntryKind::Special => true,
        DirectorySyncEntryKind::File => node.size.is_none() || node.modified_at_ms.is_none(),
        DirectorySyncEntryKind::Directory => false,
    }
}

fn directory_sync_file_metadata_matches(
    local: &DirectorySyncNode,
    remote: &DirectorySyncNode,
) -> bool {
    local.size.is_some()
        && local.size == remote.size
        && matches!(
            (local.modified_at_ms, remote.modified_at_ms),
            (Some(local_time), Some(remote_time)) if local_time / 1_000 == remote_time / 1_000
        )
}

fn valid_directory_sync_segment(name: &str) -> bool {
    if name.is_empty()
        || name.len() > 255
        || name == "."
        || name == ".."
        || name.ends_with(' ')
        || name.ends_with('.')
        || name.chars().any(|character| {
            character.is_control()
                || matches!(
                    character,
                    '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'
                )
        })
    {
        return false;
    }
    let windows_base = name
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    !matches!(
        windows_base.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

fn join_relative_sync_path(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_owned()
    } else {
        format!("{parent}/{name}")
    }
}

pub(crate) fn join_remote_directory_path(parent: &str, name: &str) -> String {
    let parent = parent.trim_end_matches('/');
    if parent.is_empty() {
        format!("/{name}")
    } else {
        format!("{parent}/{name}")
    }
}

fn remote_path_is_same_or_child(path: &str, root: &str) -> bool {
    let root = root.trim_end_matches('/');
    if root.is_empty() {
        return path.starts_with('/');
    }
    path == root
        || path
            .strip_prefix(root)
            .is_some_and(|remainder| remainder.starts_with('/'))
}

fn valid_checksum_operation_id(operation_id: &str) -> bool {
    !operation_id.is_empty()
        && operation_id.len() <= 128
        && operation_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

fn windows_monitor_command() -> String {
    powershell_script_command(WINDOWS_MONITOR_SCRIPT)
}

fn now_ms() -> Result<u64, AppError> {
    u64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| monitor_probe_error())?
            .as_millis(),
    )
    .map_err(|_| monitor_probe_error())
}

fn validate_tunnel_input(input: &CreateLocalTunnelInput) -> Result<(), AppError> {
    if input.name.trim().is_empty()
        || input.bind_host.parse::<IpAddr>().is_err()
        || (!input
            .bind_host
            .parse::<IpAddr>()
            .is_ok_and(|address| address.is_loopback())
            && !input.allow_non_loopback)
        || match &input.kind {
            TunnelKind::Local => {
                input.target_host.as_deref().is_none_or(|host| {
                    host.trim().is_empty() || host.len() > 253 || host.contains(char::is_whitespace)
                }) || input.target_port.is_none_or(|port| port == 0)
            }
            TunnelKind::Remote => {
                input.bind_port == 0
                    || input.target_host.as_deref().is_none_or(|host| {
                        host.trim().is_empty()
                            || host.len() > 253
                            || host.contains(char::is_whitespace)
                    })
                    || input.target_port.is_none_or(|port| port == 0)
            }
            TunnelKind::Dynamic | TunnelKind::HttpConnect => {
                input.target_host.is_some() || input.target_port.is_some()
            }
        }
    {
        return Err(tunnel_validation_error());
    }
    Ok(())
}

async fn serve_socks5(
    mut local: tokio::net::TcpStream,
    session: Arc<ConnectedSshSession>,
    peer: std::net::SocketAddr,
) -> Result<(), AppError> {
    let mut greeting = [0_u8; 2];
    local
        .read_exact(&mut greeting)
        .await
        .map_err(|_| tunnel_validation_error())?;
    if greeting[0] != 5 || greeting[1] == 0 {
        let _ = local.write_all(&[5, 255]).await;
        return Err(tunnel_validation_error());
    }
    let mut methods = vec![0; usize::from(greeting[1]).min(255)];
    local
        .read_exact(&mut methods)
        .await
        .map_err(|_| tunnel_validation_error())?;
    if !methods.contains(&0) {
        let _ = local.write_all(&[5, 255]).await;
        return Err(tunnel_validation_error());
    }
    local
        .write_all(&[5, 0])
        .await
        .map_err(|_| tunnel_validation_error())?;

    let mut request = [0_u8; 4];
    local
        .read_exact(&mut request)
        .await
        .map_err(|_| tunnel_validation_error())?;
    if request[0] != 5 || request[1] != 1 || request[2] != 0 {
        let _ = local.write_all(&[5, 7, 0, 1, 0, 0, 0, 0, 0, 0]).await;
        return Err(tunnel_validation_error());
    }
    let target_host = match request[3] {
        1 => {
            let mut address = [0_u8; 4];
            local
                .read_exact(&mut address)
                .await
                .map_err(|_| tunnel_validation_error())?;
            std::net::Ipv4Addr::from(address).to_string()
        }
        3 => {
            let mut length = [0_u8; 1];
            local
                .read_exact(&mut length)
                .await
                .map_err(|_| tunnel_validation_error())?;
            let mut domain = vec![0_u8; usize::from(length[0])];
            if domain.is_empty() {
                let _ = local.write_all(&[5, 8, 0, 1, 0, 0, 0, 0, 0, 0]).await;
                return Err(tunnel_validation_error());
            }
            local
                .read_exact(&mut domain)
                .await
                .map_err(|_| tunnel_validation_error())?;
            String::from_utf8(domain).map_err(|_| tunnel_validation_error())?
        }
        4 => {
            let mut address = [0_u8; 16];
            local
                .read_exact(&mut address)
                .await
                .map_err(|_| tunnel_validation_error())?;
            std::net::Ipv6Addr::from(address).to_string()
        }
        _ => {
            let _ = local.write_all(&[5, 8, 0, 1, 0, 0, 0, 0, 0, 0]).await;
            return Err(tunnel_validation_error());
        }
    };
    let mut port_bytes = [0_u8; 2];
    local
        .read_exact(&mut port_bytes)
        .await
        .map_err(|_| tunnel_validation_error())?;
    let target_port = u16::from_be_bytes(port_bytes);
    if target_port == 0 || target_host.len() > 253 || target_host.contains(char::is_whitespace) {
        let _ = local.write_all(&[5, 8, 0, 1, 0, 0, 0, 0, 0, 0]).await;
        return Err(tunnel_validation_error());
    }
    let mut remote = match session
        .open_direct_tcpip(
            &target_host,
            u32::from(target_port),
            &peer.ip().to_string(),
            u32::from(peer.port()),
        )
        .await
    {
        Ok(remote) => remote,
        Err(error) => {
            let _ = local.write_all(&[5, 4, 0, 1, 0, 0, 0, 0, 0, 0]).await;
            return Err(ssh_error(&error));
        }
    };
    local
        .write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0])
        .await
        .map_err(|_| tunnel_validation_error())?;
    copy_bidirectional(&mut local, &mut remote)
        .await
        .map_err(|_| tunnel_accept_error())?;
    Ok(())
}

fn x11_request_for_profile(profile: &ConnectionProfile) -> Option<X11ForwardingRequest> {
    let config = profile.x11_forwarding.as_ref()?;
    if !config.enabled {
        return None;
    }
    Some(X11ForwardingRequest {
        display: config.display.clone(),
        single_connection: config.single_connection,
    })
}

fn parse_http_connect_target(
    request_head: &str,
) -> Result<(String, u16), (&'static str, &'static str)> {
    let first_line = request_head
        .lines()
        .next()
        .ok_or(("400 Bad Request", "TUNNEL_HTTP_CONNECT_REJECTED"))?;
    let mut parts = first_line.split_whitespace();
    let method = parts
        .next()
        .ok_or(("400 Bad Request", "TUNNEL_HTTP_CONNECT_REJECTED"))?;
    let authority = parts
        .next()
        .ok_or(("400 Bad Request", "TUNNEL_HTTP_CONNECT_REJECTED"))?;
    let version = parts
        .next()
        .ok_or(("400 Bad Request", "TUNNEL_HTTP_CONNECT_REJECTED"))?;
    if parts.next().is_some()
        || (!version.eq_ignore_ascii_case("HTTP/1.1") && !version.eq_ignore_ascii_case("HTTP/1.0"))
    {
        return Err(("400 Bad Request", "TUNNEL_HTTP_CONNECT_REJECTED"));
    }
    if !method.eq_ignore_ascii_case("CONNECT") {
        return Err(("405 Method Not Allowed", "TUNNEL_HTTP_CONNECT_REJECTED"));
    }
    let (raw_host, port_str) = if let Some(rest) = authority.strip_prefix('[') {
        let (ipv6, after) = rest
            .split_once("]:")
            .ok_or(("400 Bad Request", "TUNNEL_TARGET_INVALID"))?;
        (ipv6, after)
    } else {
        authority
            .rsplit_once(':')
            .ok_or(("400 Bad Request", "TUNNEL_TARGET_INVALID"))?
    };
    let port = port_str
        .parse::<u16>()
        .ok()
        .filter(|&port| port > 0)
        .ok_or(("400 Bad Request", "TUNNEL_TARGET_INVALID"))?;
    let host = raw_host.trim();
    if host.is_empty()
        || host.len() > 253
        || host.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(("400 Bad Request", "TUNNEL_TARGET_INVALID"));
    }
    Ok((host.to_owned(), port))
}

async fn serve_http_connect(
    mut local: tokio::net::TcpStream,
    session: Arc<ConnectedSshSession>,
    peer: std::net::SocketAddr,
) -> Result<(), AppError> {
    const MAX_HEADER_BYTES: usize = 16 * 1024;
    let mut header_buf = Vec::with_capacity(512);
    let mut chunk = [0_u8; 512];
    let header_end = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let read = local
                .read(&mut chunk)
                .await
                .map_err(|_| tunnel_validation_error())?;
            if read == 0 {
                return Err(tunnel_validation_error());
            }
            header_buf.extend_from_slice(&chunk[..read]);
            if let Some(pos) = header_buf.windows(4).position(|w| w == b"\r\n\r\n") {
                return Ok(pos + 4);
            }
            if header_buf.len() > MAX_HEADER_BYTES {
                let _ = local
                    .write_all(
                        b"HTTP/1.1 431 Request Header Fields Too Large\r\nConnection: close\r\n\r\n",
                    )
                    .await;
                return Err(tunnel_validation_error());
            }
        }
    })
    .await
    .map_err(|_| tunnel_validation_error())??;

    let head_str =
        std::str::from_utf8(&header_buf[..header_end]).map_err(|_| tunnel_validation_error())?;
    let (target_host, target_port) = match parse_http_connect_target(head_str) {
        Ok(target) => target,
        Err((status, _)) => {
            let reply = format!("HTTP/1.1 {status}\r\nConnection: close\r\n\r\n");
            let _ = local.write_all(reply.as_bytes()).await;
            return Err(tunnel_validation_error());
        }
    };
    let mut remote = match session
        .open_direct_tcpip(
            &target_host,
            u32::from(target_port),
            &peer.ip().to_string(),
            u32::from(peer.port()),
        )
        .await
    {
        Ok(remote) => remote,
        Err(error) => {
            let _ = local
                .write_all(b"HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\n\r\n")
                .await;
            return Err(ssh_error(&error));
        }
    };
    local
        .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
        .await
        .map_err(|_| tunnel_validation_error())?;
    if header_buf.len() > header_end {
        remote
            .write_all(&header_buf[header_end..])
            .await
            .map_err(|_| tunnel_accept_error())?;
    }
    copy_bidirectional(&mut local, &mut remote)
        .await
        .map_err(|_| tunnel_accept_error())?;
    Ok(())
}

fn monitor_probe_error() -> AppError {
    AppError {
        code: "MONITOR_PROBE_FAILED".to_owned(),
        message_key: "errors.monitorProbeFailed".to_owned(),
        retryable: true,
        remote_state: RemoteState::Unchanged,
        field: None,
    }
}

fn process_probe_error() -> AppError {
    AppError {
        code: "PROCESS_PROBE_FAILED".to_owned(),
        message_key: "errors.processProbeFailed".to_owned(),
        retryable: true,
        remote_state: RemoteState::Unchanged,
        field: None,
    }
}

fn network_probe_error() -> AppError {
    AppError {
        code: "NETWORK_PROBE_FAILED".to_owned(),
        message_key: "errors.networkProbeFailed".to_owned(),
        retryable: true,
        remote_state: RemoteState::Unchanged,
        field: None,
    }
}

fn process_snapshot_stale_error() -> AppError {
    AppError {
        code: "PROCESS_SNAPSHOT_STALE".to_owned(),
        message_key: "errors.processSnapshotStale".to_owned(),
        retryable: true,
        remote_state: RemoteState::Unchanged,
        field: None,
    }
}

fn process_target_invalid_error() -> AppError {
    AppError {
        code: "PROCESS_TARGET_INVALID".to_owned(),
        message_key: "errors.processTargetInvalid".to_owned(),
        retryable: false,
        remote_state: RemoteState::NotApplicable,
        field: None,
    }
}

fn process_termination_error() -> AppError {
    AppError {
        code: "PROCESS_TERMINATION_FAILED".to_owned(),
        message_key: "errors.processTerminationFailed".to_owned(),
        retryable: true,
        remote_state: RemoteState::Unknown,
        field: None,
    }
}

fn checksum_error(
    code: &str,
    message_key: &str,
    retryable: bool,
    remote_state: RemoteState,
) -> AppError {
    AppError {
        code: code.to_owned(),
        message_key: message_key.to_owned(),
        retryable,
        remote_state,
        field: None,
    }
}

fn checksum_target_invalid_error() -> AppError {
    checksum_error(
        "CHECKSUM_TARGET_INVALID",
        "errors.checksumTargetInvalid",
        false,
        RemoteState::NotApplicable,
    )
}

fn checksum_target_unsupported_error() -> AppError {
    checksum_error(
        "CHECKSUM_TARGET_UNSUPPORTED",
        "errors.checksumTargetUnsupported",
        false,
        RemoteState::Unchanged,
    )
}

fn checksum_too_large_error() -> AppError {
    checksum_error(
        "CHECKSUM_FILE_TOO_LARGE",
        "errors.checksumFileTooLarge",
        false,
        RemoteState::Unchanged,
    )
}

fn checksum_target_changed_error() -> AppError {
    checksum_error(
        "CHECKSUM_TARGET_CHANGED",
        "errors.checksumTargetChanged",
        true,
        RemoteState::Unknown,
    )
}

fn checksum_read_error() -> AppError {
    checksum_error(
        "CHECKSUM_FAILED",
        "errors.checksumFailed",
        true,
        RemoteState::Unchanged,
    )
}

fn checksum_busy_error() -> AppError {
    checksum_error(
        "CHECKSUM_BUSY",
        "errors.checksumBusy",
        true,
        RemoteState::Unchanged,
    )
}

fn checksum_not_running_error() -> AppError {
    checksum_error(
        "CHECKSUM_NOT_RUNNING",
        "errors.checksumNotRunning",
        false,
        RemoteState::Unchanged,
    )
}

fn checksum_cancelled_error() -> AppError {
    checksum_error(
        "CHECKSUM_CANCELLED",
        "errors.checksumCancelled",
        false,
        RemoteState::Unchanged,
    )
}

fn checksum_timeout_error() -> AppError {
    checksum_error(
        "CHECKSUM_TIMEOUT",
        "errors.checksumTimeout",
        true,
        RemoteState::Unchanged,
    )
}

fn sync_preview_error(
    code: &str,
    message_key: &str,
    retryable: bool,
    remote_state: RemoteState,
) -> AppError {
    AppError {
        code: code.to_owned(),
        message_key: message_key.to_owned(),
        retryable,
        remote_state,
        field: None,
    }
}

fn sync_preview_invalid_target_error() -> AppError {
    sync_preview_error(
        "SYNC_PREVIEW_TARGET_INVALID",
        "errors.syncPreviewInvalidTarget",
        false,
        RemoteState::NotApplicable,
    )
}

fn sync_preview_unsupported_root_error() -> AppError {
    sync_preview_error(
        "SYNC_PREVIEW_ROOT_UNSUPPORTED",
        "errors.syncPreviewUnsupportedRoot",
        false,
        RemoteState::Unchanged,
    )
}

fn sync_preview_path_unsupported_error() -> AppError {
    sync_preview_error(
        "SYNC_PREVIEW_PATH_UNSUPPORTED",
        "errors.syncPreviewPathUnsupported",
        false,
        RemoteState::Unchanged,
    )
}

fn sync_preview_limit_error() -> AppError {
    sync_preview_error(
        "SYNC_PREVIEW_LIMIT_EXCEEDED",
        "errors.syncPreviewLimitExceeded",
        false,
        RemoteState::Unchanged,
    )
}

fn sync_preview_target_changed_error() -> AppError {
    sync_preview_error(
        "SYNC_PREVIEW_TARGET_CHANGED",
        "errors.syncPreviewTargetChanged",
        true,
        RemoteState::Unknown,
    )
}

fn sync_preview_failed_error() -> AppError {
    sync_preview_error(
        "SYNC_PREVIEW_FAILED",
        "errors.syncPreviewFailed",
        true,
        RemoteState::Unknown,
    )
}

fn sync_preview_busy_error() -> AppError {
    sync_preview_error(
        "SYNC_PREVIEW_BUSY",
        "errors.syncPreviewBusy",
        true,
        RemoteState::Unchanged,
    )
}

fn sync_preview_not_running_error() -> AppError {
    sync_preview_error(
        "SYNC_PREVIEW_NOT_RUNNING",
        "errors.syncPreviewNotRunning",
        false,
        RemoteState::Unchanged,
    )
}

fn sync_preview_cancelled_error() -> AppError {
    sync_preview_error(
        "SYNC_PREVIEW_CANCELLED",
        "errors.syncPreviewCancelled",
        false,
        RemoteState::Unchanged,
    )
}

fn sync_preview_timeout_error() -> AppError {
    sync_preview_error(
        "SYNC_PREVIEW_TIMEOUT",
        "errors.syncPreviewTimeout",
        true,
        RemoteState::Unchanged,
    )
}

fn tunnel_validation_error() -> AppError {
    AppError {
        code: "TUNNEL_VALIDATION_FAILED".to_owned(),
        message_key: "errors.tunnelValidationFailed".to_owned(),
        retryable: false,
        remote_state: RemoteState::NotApplicable,
        field: None,
    }
}

fn tunnel_bind_error() -> AppError {
    AppError {
        code: "TUNNEL_BIND_FAILED".to_owned(),
        message_key: "errors.tunnelBindFailed".to_owned(),
        retryable: true,
        remote_state: RemoteState::NotApplicable,
        field: Some("bindPort".to_owned()),
    }
}

fn tunnel_accept_error() -> AppError {
    AppError {
        code: "TUNNEL_ACCEPT_FAILED".to_owned(),
        message_key: "errors.tunnelAcceptFailed".to_owned(),
        retryable: true,
        remote_state: RemoteState::Unknown,
        field: None,
    }
}

fn tunnel_not_found_error() -> AppError {
    AppError {
        code: "TUNNEL_NOT_FOUND".to_owned(),
        message_key: "errors.tunnelNotFound".to_owned(),
        retryable: false,
        remote_state: RemoteState::NotApplicable,
        field: None,
    }
}

async fn upload(
    session: &ConnectedSshSession,
    sftp: &russh_sftp::client::SftpSession,
    task: &TransferTask,
    control: &TransferControl,
    on_event: &(dyn Fn(TransferRuntimeEvent) + Send + Sync),
) -> Result<u64, AppError> {
    if task.local_path.is_empty() || task.local_path.len() > 4_096 || task.remote_path.len() > 4_096
    {
        return Err(directory_tree_limit_error());
    }
    let source_path = PathBuf::from(&task.local_path);
    let metadata = tokio::fs::symlink_metadata(&source_path)
        .await
        .map_err(|_| transfer_io_error("LOCAL_FILE_READ_FAILED", "errors.localFileReadFailed"))?;
    let file_type = metadata.file_type();
    if file_type.is_symlink() {
        return Err(directory_tree_unsupported_error());
    }
    if file_type.is_file() {
        return upload_regular_file(sftp, task, &metadata, control, on_event).await;
    }
    if file_type.is_dir() {
        return upload_directory(session, sftp, task, &source_path, control, on_event).await;
    }
    Err(directory_tree_unsupported_error())
}

async fn upload_regular_file(
    sftp: &russh_sftp::client::SftpSession,
    task: &TransferTask,
    source_metadata: &std::fs::Metadata,
    control: &TransferControl,
    on_event: &(dyn Fn(TransferRuntimeEvent) + Send + Sync),
) -> Result<u64, AppError> {
    if task.remote_path.is_empty() || task.remote_path.contains('\0') {
        return Err(invalid_remote_path_error());
    }
    let source_size = Some(source_metadata.len());
    let source_mtime_ms = source_metadata.modified().ok().and_then(system_time_to_ms);
    let staged_len = if let Some(staging) = task.staging_path.as_deref() {
        remote_transfer_metadata(sftp, staging)
            .await?
            .filter(|meta| meta.is_regular() && !meta.is_symlink())
            .and_then(|meta| meta.size)
    } else {
        None
    };

    let plan = evaluate_resume_plan(task, source_size, source_mtime_ms, staged_len);
    let (staging_path, resume_offset, mut target, existing) = match plan {
        ResumePlan::IdentityChanged => {
            on_event(TransferRuntimeEvent::IdentityChanged);
            return Err(transfer_identity_changed_error());
        }
        ResumePlan::ResumeFromOffset { offset } => {
            let Some(staging) = task.staging_path.clone() else {
                return Err(transfer_io_error(
                    "TRANSFER_STAGING_MISSING",
                    "errors.sftpFailed",
                ));
            };
            let mut target = task.remote_path.clone();
            let exists = sftp
                .try_exists(target.clone())
                .await
                .map_err(|_| transfer_io_error("SFTP_STAT_FAILED", "errors.sftpFailed"))?;
            if exists {
                match task.conflict_policy {
                    ConflictPolicy::Ask => return Err(transfer_conflict_error()),
                    ConflictPolicy::Skip => {
                        let _ = sftp.remove_file(staging).await;
                        return Ok(0);
                    }
                    ConflictPolicy::Overwrite => {}
                    ConflictPolicy::Rename => target = unique_remote_path(sftp, &target).await?,
                }
            }
            (staging, offset, target, exists)
        }
        ResumePlan::FreshStart | ResumePlan::RestartFromBeginning => {
            let mut target = task.remote_path.clone();
            let exists = sftp
                .try_exists(target.clone())
                .await
                .map_err(|_| transfer_io_error("SFTP_STAT_FAILED", "errors.sftpFailed"))?;
            if exists {
                match task.conflict_policy {
                    ConflictPolicy::Ask => return Err(transfer_conflict_error()),
                    ConflictPolicy::Skip => return Ok(0),
                    ConflictPolicy::Overwrite => {}
                    ConflictPolicy::Rename => target = unique_remote_path(sftp, &target).await?,
                }
            }
            let staging = task
                .staging_path
                .clone()
                .unwrap_or_else(|| deterministic_remote_staging_path(&task.remote_path, &task.id));
            if staging.len() > 4_096 {
                return Err(directory_tree_limit_error());
            }
            (staging, 0, target, exists)
        }
    };

    on_event(TransferRuntimeEvent::Metadata {
        source_size_bytes: source_size,
        source_mtime_ms,
        staging_path: Some(staging_path.clone()),
        resume_state: TransferResumeState::SafeToResume,
    });
    control.set_bytes_transferred(resume_offset);
    on_event(TransferRuntimeEvent::Progress {
        bytes_transferred: resume_offset,
        total_bytes: source_size,
    });

    let mut local = tokio::fs::File::open(&task.local_path)
        .await
        .map_err(|_| transfer_io_error("LOCAL_FILE_READ_FAILED", "errors.localFileReadFailed"))?;
    let mut remote = if resume_offset > 0 {
        local
            .seek(SeekFrom::Start(resume_offset))
            .await
            .map_err(|_| {
                transfer_io_error("LOCAL_FILE_READ_FAILED", "errors.localFileReadFailed")
            })?;
        let mut handle = sftp
            .open_with_flags(staging_path.clone(), OpenFlags::WRITE)
            .await
            .map_err(|_| transfer_io_error("SFTP_OPEN_FAILED", "errors.sftpFailed"))?;
        handle
            .seek(SeekFrom::Start(resume_offset))
            .await
            .map_err(|_| transfer_io_error("SFTP_SEEK_FAILED", "errors.sftpFailed"))?;
        handle
    } else {
        sftp.open_with_flags(
            staging_path.clone(),
            OpenFlags::CREATE | OpenFlags::TRUNCATE | OpenFlags::WRITE,
        )
        .await
        .map_err(|_| transfer_io_error("SFTP_CREATE_FAILED", "errors.sftpFailed"))?
    };

    let forward_progress = |bytes, total_bytes| {
        on_event(TransferRuntimeEvent::Progress {
            bytes_transferred: bytes,
            total_bytes,
        });
    };
    let copied = match copy_transfer_stream(
        &mut local,
        &mut remote,
        control,
        &forward_progress,
        resume_offset,
    )
    .await
    {
        Ok(bytes) => bytes,
        Err(error) => {
            let _ = tokio::time::timeout(Duration::from_secs(2), remote.close()).await;
            if !should_preserve_staging_on_error(&error) {
                let _ = tokio::time::timeout(
                    Duration::from_secs(3),
                    sftp.remove_file(staging_path.clone()),
                )
                .await;
            }
            return Err(error);
        }
    };

    remote
        .shutdown()
        .await
        .map_err(|_| transfer_io_error("SFTP_FLUSH_FAILED", "errors.sftpFailed"))?;
    remote
        .close()
        .await
        .map_err(|_| transfer_io_error("SFTP_CLOSE_FAILED", "errors.sftpFailed"))?;

    let expected_total = source_metadata.len();
    let total_written = resume_offset.saturating_add(copied);
    let staged_meta = remote_transfer_metadata(sftp, &staging_path).await?;
    if total_written != expected_total
        || staged_meta.as_ref().and_then(|meta| meta.size) != Some(expected_total)
    {
        return Err(transfer_size_mismatch_error());
    }

    let current_local = tokio::fs::symlink_metadata(&task.local_path)
        .await
        .map_err(|_| transfer_identity_changed_error())?;
    let current_local_mtime = current_local.modified().ok().and_then(system_time_to_ms);
    if !current_local.file_type().is_file()
        || !source_identity_matches(
            source_size,
            source_mtime_ms,
            Some(current_local.len()),
            current_local_mtime,
        )
    {
        on_event(TransferRuntimeEvent::IdentityChanged);
        return Err(transfer_identity_changed_error());
    }

    if let Err(error) = control.begin_commit().await {
        if !should_preserve_staging_on_error(&error) {
            let _ = tokio::time::timeout(
                Duration::from_secs(3),
                sftp.remove_file(staging_path.clone()),
            )
            .await;
        }
        return Err(error);
    }

    let commit_result = async {
        let now_exists = sftp
            .try_exists(target.clone())
            .await
            .map_err(|_| transfer_io_error("SFTP_STAT_FAILED", "errors.sftpFailed"))?;
        if now_exists && !existing {
            match task.conflict_policy {
                ConflictPolicy::Ask => return Err(transfer_conflict_error()),
                ConflictPolicy::Skip => {
                    let _ = sftp.remove_file(staging_path.clone()).await;
                    return Ok(());
                }
                ConflictPolicy::Overwrite => {}
                ConflictPolicy::Rename => target = unique_remote_path(sftp, &target).await?,
            }
        }
        atomic_commit_remote_file(
            sftp,
            &staging_path,
            &target,
            now_exists && task.conflict_policy == ConflictPolicy::Overwrite,
        )
        .await
    }
    .await;
    let end_result = control.end_commit();
    if commit_result.is_err() {
        let _ = tokio::time::timeout(Duration::from_secs(3), sftp.remove_file(staging_path)).await;
    }
    end_result?;
    commit_result?;
    Ok(expected_total)
}

pub(crate) async fn atomic_commit_remote_file(
    sftp: &russh_sftp::client::SftpSession,
    staging_path: &str,
    target: &str,
    overwrite_existing: bool,
) -> Result<(), AppError> {
    let backup = if overwrite_existing {
        let path = format!("{target}.filex-backup-{}", uuid::Uuid::new_v4());
        if path.len() > 4_096 {
            return Err(directory_tree_limit_error());
        }
        sftp.rename(target.to_owned(), path.clone())
            .await
            .map_err(|_| transfer_io_error("SFTP_REPLACE_FAILED", "errors.sftpFailed"))?;
        Some(path)
    } else {
        None
    };
    if sftp
        .rename(staging_path.to_owned(), target.to_owned())
        .await
        .is_err()
    {
        if let Some(backup) = backup.as_ref() {
            let _ = sftp.rename(backup.clone(), target.to_owned()).await;
        }
        return Err(transfer_io_error("SFTP_COMMIT_FAILED", "errors.sftpFailed"));
    }
    if let Some(backup) = backup {
        let _ = sftp.remove_file(backup).await;
    }
    Ok(())
}

async fn upload_directory(
    session: &ConnectedSshSession,
    sftp: &russh_sftp::client::SftpSession,
    task: &TransferTask,
    source_root: &std::path::Path,
    control: &TransferControl,
    on_event: &(dyn Fn(TransferRuntimeEvent) + Send + Sync),
) -> Result<u64, AppError> {
    let forward_progress = |bytes, total_bytes| {
        on_event(TransferRuntimeEvent::Progress {
            bytes_transferred: bytes,
            total_bytes,
        });
    };
    let mut target_root = canonical_remote_transfer_target(sftp, &task.remote_path).await?;
    let root_metadata = remote_transfer_metadata(sftp, &target_root).await?;
    let mut merge_existing = false;
    if let Some(metadata) = root_metadata.as_ref() {
        if metadata.is_symlink() {
            return Err(directory_tree_unsupported_error());
        }
        match task.conflict_policy {
            ConflictPolicy::Ask => return Err(transfer_conflict_error()),
            ConflictPolicy::Skip => return Ok(0),
            ConflictPolicy::Overwrite if metadata.is_dir() => merge_existing = true,
            ConflictPolicy::Overwrite => return Err(directory_tree_unsupported_error()),
            ConflictPolicy::Rename => {
                target_root = unique_remote_path(sftp, &target_root).await?;
            }
        }
    }
    let entries = scan_local_transfer_tree(source_root, control).await?;
    let total_size = entries
        .iter()
        .filter(|entry| !entry.is_directory)
        .try_fold(0_u64, |total, entry| {
            total
                .checked_add(entry.size)
                .ok_or_else(directory_tree_limit_error)
        })?;
    on_event(TransferRuntimeEvent::Metadata {
        source_size_bytes: Some(total_size),
        source_mtime_ms: None,
        staging_path: None,
        resume_state: TransferResumeState::RestartFromBeginning,
    });
    on_event(TransferRuntimeEvent::Progress {
        bytes_transferred: control.bytes_transferred(),
        total_bytes: Some(total_size),
    });
    let staging_root = if merge_existing {
        None
    } else {
        let (parent, _) = split_remote_parent(&target_root)?;
        let path = join_remote_directory_path(
            parent,
            &format!(".filex-transfer-{}", uuid::Uuid::new_v4()),
        );
        if path.len() > 4_096 {
            return Err(directory_tree_limit_error());
        }
        if remote_transfer_metadata(sftp, &path).await?.is_some() {
            return Err(transfer_conflict_error());
        }
        Some(path)
    };
    let working_root = staging_root.as_deref().unwrap_or(&target_root);
    validate_remote_transfer_destinations(
        sftp,
        working_root,
        &entries,
        &task.conflict_policy,
        control,
    )
    .await?;
    control.wait_until_running().await?;

    let transfer_result = async {
        ensure_remote_transfer_directory(sftp, working_root).await?;
        let mut total_bytes = 0_u64;
        for entry in entries.iter().filter(|entry| entry.is_directory) {
            control.wait_until_running().await?;
            let target = remote_transfer_child_path(working_root, &entry.relative_path);
            ensure_remote_transfer_directory(sftp, &target).await?;
        }
        for entry in entries.iter().filter(|entry| !entry.is_directory) {
            control.wait_until_running().await?;
            let target = remote_transfer_child_path(working_root, &entry.relative_path);
            let copied = upload_directory_file(
                sftp,
                &entry.source_path,
                &target,
                &task.conflict_policy,
                control,
                &forward_progress,
                total_bytes,
            )
            .await?;
            total_bytes = total_bytes
                .checked_add(copied)
                .ok_or_else(directory_tree_limit_error)?;
        }
        if let Some(staging_root) = staging_root.as_ref() {
            control.begin_commit().await?;
            let commit_result = async {
                if remote_transfer_metadata(sftp, &target_root)
                    .await?
                    .is_some()
                {
                    return Err(transfer_conflict_error());
                }
                sftp.rename(staging_root.clone(), target_root.clone())
                    .await
                    .map_err(|_| transfer_io_error("SFTP_COMMIT_FAILED", "errors.sftpFailed"))
            }
            .await;
            if commit_result.is_err() {
                let _ = control.end_commit();
            }
            commit_result?;
        }
        Ok(total_bytes)
    }
    .await;
    if transfer_result.is_err() {
        if let Some(staging_root) = staging_root.as_ref() {
            let _ = tokio::time::timeout(
                Duration::from_secs(5),
                remove_remote_tree(session, sftp, staging_root),
            )
            .await;
        }
    }
    transfer_result
}

async fn upload_directory_file(
    sftp: &russh_sftp::client::SftpSession,
    source_path: &std::path::Path,
    requested_target: &str,
    conflict_policy: &ConflictPolicy,
    control: &TransferControl,
    on_progress: &(dyn Fn(u64, Option<u64>) + Send + Sync),
    base_bytes: u64,
) -> Result<u64, AppError> {
    let source_metadata = tokio::fs::symlink_metadata(source_path)
        .await
        .map_err(|_| transfer_io_error("LOCAL_FILE_READ_FAILED", "errors.localFileReadFailed"))?;
    if !source_metadata.file_type().is_file() {
        return Err(directory_tree_unsupported_error());
    }
    let mut target = requested_target.to_owned();
    let existing = remote_transfer_metadata(sftp, &target).await?;
    if let Some(metadata) = existing.as_ref() {
        if metadata.is_symlink() || !metadata.is_regular() {
            return Err(directory_tree_unsupported_error());
        }
        match conflict_policy {
            ConflictPolicy::Ask => return Err(transfer_conflict_error()),
            ConflictPolicy::Skip => return Ok(0),
            ConflictPolicy::Overwrite => {}
            ConflictPolicy::Rename => target = unique_remote_path(sftp, &target).await?,
        }
    }
    let temporary = format!("{target}.filex-part-{}", uuid::Uuid::new_v4());
    if temporary.len() > 4_096 {
        return Err(directory_tree_limit_error());
    }
    let mut local = tokio::fs::File::open(source_path)
        .await
        .map_err(|_| transfer_io_error("LOCAL_FILE_READ_FAILED", "errors.localFileReadFailed"))?;
    let mut remote = sftp
        .open_with_flags(
            temporary.clone(),
            OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE,
        )
        .await
        .map_err(|_| transfer_io_error("SFTP_CREATE_FAILED", "errors.sftpFailed"))?;
    let bytes =
        match copy_transfer_stream(&mut local, &mut remote, control, on_progress, base_bytes).await
        {
            Ok(bytes) => bytes,
            Err(error) => {
                let _ = tokio::time::timeout(Duration::from_secs(2), remote.close()).await;
                let _ =
                    tokio::time::timeout(Duration::from_secs(3), sftp.remove_file(temporary)).await;
                return Err(error);
            }
        };
    if let Err(error) = control.begin_commit().await {
        let _ = tokio::time::timeout(Duration::from_secs(2), remote.close()).await;
        let _ = tokio::time::timeout(Duration::from_secs(3), sftp.remove_file(temporary)).await;
        return Err(error);
    }
    let commit_result = async {
        remote
            .shutdown()
            .await
            .map_err(|_| transfer_io_error("SFTP_FLUSH_FAILED", "errors.sftpFailed"))?;
        remote
            .close()
            .await
            .map_err(|_| transfer_io_error("SFTP_CLOSE_FAILED", "errors.sftpFailed"))?;
        atomic_commit_remote_file(
            sftp,
            &temporary,
            &target,
            existing.is_some() && *conflict_policy == ConflictPolicy::Overwrite,
        )
        .await
    }
    .await;
    let end_result = control.end_commit();
    if commit_result.is_err() {
        let _ = tokio::time::timeout(Duration::from_secs(3), sftp.remove_file(temporary)).await;
    }
    end_result?;
    commit_result?;
    Ok(bytes)
}

async fn download(
    sftp: &russh_sftp::client::SftpSession,
    session: &ConnectedSshSession,
    task: &TransferTask,
    control: &TransferControl,
    on_event: &(dyn Fn(TransferRuntimeEvent) + Send + Sync),
) -> Result<u64, AppError> {
    if task.remote_path.is_empty()
        || task.remote_path.len() > 4_096
        || task.remote_path.contains('\0')
        || task.local_path.is_empty()
        || task.local_path.len() > 4_096
    {
        return Err(invalid_remote_path_error());
    }
    let metadata = sftp
        .symlink_metadata(task.remote_path.clone())
        .await
        .map_err(|_| transfer_io_error("SFTP_STAT_FAILED", "errors.sftpFailed"))?;
    if metadata.is_symlink() {
        let canonical_source = sftp
            .canonicalize(task.remote_path.clone())
            .await
            .map_err(|_| symlink_target_unavailable_error())?;
        let target_metadata = sftp
            .metadata(canonical_source.clone())
            .await
            .map_err(|_| symlink_target_unavailable_error())?;
        if target_metadata.is_regular() {
            return download_regular_file(
                sftp,
                task,
                &canonical_source,
                &target_metadata,
                control,
                on_event,
            )
            .await;
        }
        if target_metadata.is_dir() {
            return download_directory(sftp, session, task, control, on_event).await;
        }
        return Err(symlink_target_unavailable_error());
    }
    if metadata.is_regular() {
        return download_regular_file(sftp, task, &task.remote_path, &metadata, control, on_event)
            .await;
    }
    if metadata.is_dir() {
        return download_directory(sftp, session, task, control, on_event).await;
    }
    Err(directory_tree_unsupported_error())
}

async fn download_regular_file(
    sftp: &russh_sftp::client::SftpSession,
    task: &TransferTask,
    source_remote_path: &str,
    source_metadata: &FileAttributes,
    control: &TransferControl,
    on_event: &(dyn Fn(TransferRuntimeEvent) + Send + Sync),
) -> Result<u64, AppError> {
    let mut target = std::path::PathBuf::from(&task.local_path);
    if target.as_os_str().is_empty() {
        return Err(transfer_io_error(
            "LOCAL_PATH_INVALID",
            "errors.localPathInvalid",
        ));
    }
    let source_size = source_metadata.size;
    let source_mtime_ms = source_metadata
        .mtime
        .map(|seconds| u64::from(seconds) * 1_000);
    let staged_len = if let Some(staging) = task.staging_path.as_deref() {
        match tokio::fs::symlink_metadata(staging).await {
            Ok(meta) if !meta.file_type().is_symlink() && meta.file_type().is_file() => {
                Some(meta.len())
            }
            _ => None,
        }
    } else {
        None
    };

    let plan = evaluate_resume_plan(task, source_size, source_mtime_ms, staged_len);
    let (staging_path, resume_offset, target, exists_at_start) = match plan {
        ResumePlan::IdentityChanged => {
            on_event(TransferRuntimeEvent::IdentityChanged);
            return Err(transfer_identity_changed_error());
        }
        ResumePlan::ResumeFromOffset { offset } => {
            let Some(staging) = task.staging_path.as_deref() else {
                return Err(transfer_io_error(
                    "TRANSFER_STAGING_MISSING",
                    "errors.localFileWriteFailed",
                ));
            };
            let staging_buf = PathBuf::from(staging);
            let exists = tokio::fs::try_exists(&target).await.unwrap_or(false);
            if exists {
                match task.conflict_policy {
                    ConflictPolicy::Ask => return Err(transfer_conflict_error()),
                    ConflictPolicy::Skip => {
                        let _ = tokio::fs::remove_file(&staging_buf).await;
                        return Ok(0);
                    }
                    ConflictPolicy::Overwrite => {}
                    ConflictPolicy::Rename => target = unique_local_path(&target).await?,
                }
            }
            (staging_buf, offset, target, exists)
        }
        ResumePlan::FreshStart | ResumePlan::RestartFromBeginning => {
            let exists = tokio::fs::try_exists(&target).await.unwrap_or(false);
            if exists {
                match task.conflict_policy {
                    ConflictPolicy::Ask => return Err(transfer_conflict_error()),
                    ConflictPolicy::Skip => return Ok(0),
                    ConflictPolicy::Overwrite => {}
                    ConflictPolicy::Rename => target = unique_local_path(&target).await?,
                }
            }
            let parent = target
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .ok_or_else(|| {
                    transfer_io_error("LOCAL_PATH_INVALID", "errors.localPathInvalid")
                })?;
            tokio::fs::create_dir_all(parent).await.map_err(|_| {
                transfer_io_error("LOCAL_DIRECTORY_FAILED", "errors.localFileWriteFailed")
            })?;
            let staging_buf = task
                .staging_path
                .as_deref()
                .map(PathBuf::from)
                .unwrap_or_else(|| deterministic_local_staging_path(parent, &task.id));
            if staging_buf.to_string_lossy().len() > 4_096 {
                return Err(directory_tree_limit_error());
            }
            (staging_buf, 0, target, exists)
        }
    };

    on_event(TransferRuntimeEvent::Metadata {
        source_size_bytes: source_size,
        source_mtime_ms,
        staging_path: Some(staging_path.to_string_lossy().into_owned()),
        resume_state: TransferResumeState::SafeToResume,
    });
    control.set_bytes_transferred(resume_offset);
    on_event(TransferRuntimeEvent::Progress {
        bytes_transferred: resume_offset,
        total_bytes: source_size,
    });

    let transfer_result = async {
        let mut remote = sftp
            .open(source_remote_path.to_owned())
            .await
            .map_err(|_| transfer_io_error("SFTP_OPEN_FAILED", "errors.sftpFailed"))?;
        let mut local = if resume_offset > 0 {
            remote
                .seek(SeekFrom::Start(resume_offset))
                .await
                .map_err(|_| transfer_io_error("SFTP_SEEK_FAILED", "errors.sftpFailed"))?;
            let mut file = tokio::fs::OpenOptions::new()
                .write(true)
                .open(&staging_path)
                .await
                .map_err(|_| {
                    transfer_io_error("LOCAL_FILE_WRITE_FAILED", "errors.localFileWriteFailed")
                })?;
            file.set_len(resume_offset).await.map_err(|_| {
                transfer_io_error("LOCAL_FILE_WRITE_FAILED", "errors.localFileWriteFailed")
            })?;
            file.seek(SeekFrom::Start(resume_offset))
                .await
                .map_err(|_| {
                    transfer_io_error("LOCAL_FILE_WRITE_FAILED", "errors.localFileWriteFailed")
                })?;
            file
        } else {
            tokio::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .open(&staging_path)
                .await
                .map_err(|_| {
                    transfer_io_error("LOCAL_FILE_WRITE_FAILED", "errors.localFileWriteFailed")
                })?
        };
        let forward_progress = |bytes, total_bytes| {
            on_event(TransferRuntimeEvent::Progress {
                bytes_transferred: bytes,
                total_bytes,
            });
        };
        let copy_result = copy_transfer_stream(
            &mut remote,
            &mut local,
            control,
            &forward_progress,
            resume_offset,
        )
        .await;
        let copied = match copy_result {
            Ok(bytes) => bytes,
            Err(error) => {
                let _ = local.flush().await;
                let _ = local.sync_all().await;
                let _ = tokio::time::timeout(Duration::from_secs(2), remote.close()).await;
                return Err(error);
            }
        };
        local.flush().await.map_err(|_| {
            transfer_io_error("LOCAL_FILE_FLUSH_FAILED", "errors.localFileWriteFailed")
        })?;
        local.sync_all().await.map_err(|_| {
            transfer_io_error("LOCAL_FILE_SYNC_FAILED", "errors.localFileWriteFailed")
        })?;
        remote
            .close()
            .await
            .map_err(|_| transfer_io_error("SFTP_CLOSE_FAILED", "errors.sftpFailed"))?;
        drop(local);

        let total_written = resume_offset.saturating_add(copied);
        let staged_meta = tokio::fs::metadata(&staging_path).await.map_err(|_| {
            transfer_io_error("LOCAL_FILE_WRITE_FAILED", "errors.localFileWriteFailed")
        })?;
        if staged_meta.len() != total_written
            || source_size.is_some_and(|expected| staged_meta.len() != expected)
        {
            return Err(transfer_size_mismatch_error());
        }
        let recheck = sftp
            .symlink_metadata(source_remote_path.to_owned())
            .await
            .map_err(|_| transfer_identity_changed_error())?;
        let recheck_mtime_ms = recheck.mtime.map(|seconds| u64::from(seconds) * 1_000);
        if recheck.is_symlink()
            || !recheck.is_regular()
            || !source_identity_matches(
                source_size,
                source_mtime_ms,
                recheck.size,
                recheck_mtime_ms,
            )
        {
            on_event(TransferRuntimeEvent::IdentityChanged);
            return Err(transfer_identity_changed_error());
        }

        control.begin_commit().await?;
        let commit_result = async {
            let mut commit_target = target.clone();
            let now_exists = tokio::fs::try_exists(&commit_target).await.unwrap_or(false);
            if now_exists && !exists_at_start {
                match task.conflict_policy {
                    ConflictPolicy::Ask => return Err(transfer_conflict_error()),
                    ConflictPolicy::Skip => return Ok(()),
                    ConflictPolicy::Overwrite => {}
                    ConflictPolicy::Rename => {
                        commit_target = unique_local_path(&commit_target).await?;
                    }
                }
            }
            atomic_commit_local_file(
                &staging_path,
                &commit_target,
                now_exists && task.conflict_policy == ConflictPolicy::Overwrite,
            )
            .await
        }
        .await;
        control.end_commit()?;
        commit_result?;
        Ok(staged_meta.len())
    }
    .await;
    if let Err(ref error) = transfer_result
        && !should_preserve_staging_on_error(error)
    {
        let _ = tokio::fs::remove_file(&staging_path).await;
    }
    transfer_result
}

async fn atomic_commit_local_file(
    staging_path: &std::path::Path,
    target: &std::path::Path,
    overwrite_existing: bool,
) -> Result<(), AppError> {
    let backup = if overwrite_existing {
        let parent = target
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .ok_or_else(|| transfer_io_error("LOCAL_PATH_INVALID", "errors.localPathInvalid"))?;
        let backup = parent.join(format!(".filex-backup-{}", uuid::Uuid::new_v4()));
        if backup.to_string_lossy().len() > 4_096 {
            return Err(directory_tree_limit_error());
        }
        tokio::fs::rename(target, &backup).await.map_err(|_| {
            transfer_io_error("LOCAL_REPLACE_FAILED", "errors.localFileWriteFailed")
        })?;
        Some(backup)
    } else {
        None
    };
    if tokio::fs::rename(staging_path, target).await.is_err() {
        if let Some(backup) = backup.as_ref() {
            let _ = tokio::fs::rename(backup, target).await;
        }
        return Err(transfer_io_error(
            "LOCAL_COMMIT_FAILED",
            "errors.localFileWriteFailed",
        ));
    }
    if let Some(backup) = backup {
        let _ = tokio::fs::remove_file(backup).await;
    }
    Ok(())
}

async fn download_directory(
    sftp: &russh_sftp::client::SftpSession,
    session: &ConnectedSshSession,
    task: &TransferTask,
    control: &TransferControl,
    on_event: &(dyn Fn(TransferRuntimeEvent) + Send + Sync),
) -> Result<u64, AppError> {
    let forward_progress = |bytes, total_bytes| {
        on_event(TransferRuntimeEvent::Progress {
            bytes_transferred: bytes,
            total_bytes,
        });
    };
    let source_root = sftp
        .canonicalize(task.remote_path.clone())
        .await
        .map_err(|_| transfer_io_error("SFTP_STAT_FAILED", "errors.sftpFailed"))?;
    let directory_reader = session
        .open_sftp_directory_reader()
        .await
        .map_err(|error| ssh_error(&error))?;
    let scan_result =
        scan_remote_download_tree(&directory_reader, sftp, &source_root, control).await;
    let close_result = directory_reader.close();
    let entries = scan_result?;
    close_result.map_err(|_| transfer_io_error("SFTP_CLOSE_FAILED", "errors.sftpFailed"))?;
    let mut target_root = PathBuf::from(&task.local_path);
    if target_root.as_os_str().is_empty() || target_root.to_string_lossy().len() > 4_096 {
        return Err(transfer_io_error(
            "LOCAL_PATH_INVALID",
            "errors.localPathInvalid",
        ));
    }
    let root_metadata = local_transfer_metadata(&target_root).await?;
    let mut merge_existing = false;
    if let Some(metadata) = root_metadata.as_ref() {
        if metadata.file_type().is_symlink() {
            return Err(directory_tree_unsupported_error());
        }
        match task.conflict_policy {
            ConflictPolicy::Ask => return Err(transfer_conflict_error()),
            ConflictPolicy::Skip => return Ok(0),
            ConflictPolicy::Overwrite if metadata.is_dir() => merge_existing = true,
            ConflictPolicy::Overwrite => return Err(directory_tree_unsupported_error()),
            ConflictPolicy::Rename => target_root = unique_local_path(&target_root).await?,
        }
    }
    if !target_root
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(valid_directory_sync_segment)
    {
        return Err(directory_tree_unsupported_error());
    }
    let mut total_size = Some(0_u64);
    for entry in entries.iter().filter(|entry| !entry.is_directory) {
        total_size = match (total_size, entry.size) {
            (Some(total), Some(size)) => Some(
                total
                    .checked_add(size)
                    .ok_or_else(directory_tree_limit_error)?,
            ),
            _ => None,
        };
    }
    on_event(TransferRuntimeEvent::Metadata {
        source_size_bytes: total_size,
        source_mtime_ms: None,
        staging_path: None,
        resume_state: TransferResumeState::RestartFromBeginning,
    });
    if let Some(total_size) = total_size {
        on_event(TransferRuntimeEvent::Progress {
            bytes_transferred: control.bytes_transferred(),
            total_bytes: Some(total_size),
        });
    }
    let parent = target_root
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or_else(|| transfer_io_error("LOCAL_PATH_INVALID", "errors.localPathInvalid"))?;
    let staging_root = if merge_existing {
        None
    } else {
        let path = parent.join(format!(".filex-transfer-{}", uuid::Uuid::new_v4()));
        if path.to_string_lossy().len() > 4_096 {
            return Err(directory_tree_limit_error());
        }
        if local_transfer_metadata(&path).await?.is_some() {
            return Err(transfer_conflict_error());
        }
        Some(path)
    };
    let working_root = staging_root.as_deref().unwrap_or(&target_root);
    validate_local_transfer_destinations(working_root, &entries, &task.conflict_policy, control)
        .await?;
    control.wait_until_running().await?;
    tokio::fs::create_dir_all(parent)
        .await
        .map_err(|_| transfer_io_error("LOCAL_DIRECTORY_FAILED", "errors.localFileWriteFailed"))?;

    let transfer_result = async {
        ensure_local_transfer_directory(working_root).await?;
        let mut total_bytes = 0_u64;
        for entry in entries.iter().filter(|entry| entry.is_directory) {
            control.wait_until_running().await?;
            let target = local_transfer_child_path(working_root, &entry.relative_path);
            ensure_local_transfer_directory(&target).await?;
        }
        for entry in entries.iter().filter(|entry| !entry.is_directory) {
            control.wait_until_running().await?;
            let target = local_transfer_child_path(working_root, &entry.relative_path);
            let copied = download_directory_file(
                sftp,
                &entry.remote_path,
                &target,
                &task.conflict_policy,
                control,
                &forward_progress,
                total_bytes,
            )
            .await?;
            total_bytes = total_bytes
                .checked_add(copied)
                .ok_or_else(directory_tree_limit_error)?;
        }
        if let Some(staging_root) = staging_root.as_ref() {
            control.begin_commit().await?;
            let commit_result = async {
                if local_transfer_metadata(&target_root).await?.is_some() {
                    return Err(transfer_conflict_error());
                }
                tokio::fs::rename(staging_root, &target_root)
                    .await
                    .map_err(|_| {
                        transfer_io_error("LOCAL_COMMIT_FAILED", "errors.localFileWriteFailed")
                    })
            }
            .await;
            if commit_result.is_err() {
                let _ = control.end_commit();
            }
            commit_result?;
        }
        Ok(total_bytes)
    }
    .await;
    if transfer_result.is_err() {
        if let Some(staging_root) = staging_root.as_ref() {
            let _ = tokio::time::timeout(
                Duration::from_secs(5),
                remove_local_transfer_tree(staging_root),
            )
            .await;
        }
    }
    transfer_result
}

async fn validate_remote_transfer_destinations(
    sftp: &russh_sftp::client::SftpSession,
    target_root: &str,
    entries: &[LocalTransferEntry],
    conflict_policy: &ConflictPolicy,
    control: &TransferControl,
) -> Result<(), AppError> {
    for entry in entries {
        validate_remote_transfer_destination_path(
            sftp,
            target_root,
            &entry.relative_path,
            entry.is_directory,
            conflict_policy,
            control,
        )
        .await?;
    }
    Ok(())
}

pub(crate) async fn validate_remote_transfer_destination_path(
    sftp: &russh_sftp::client::SftpSession,
    target_root: &str,
    relative_path: &str,
    is_directory: bool,
    conflict_policy: &ConflictPolicy,
    control: &TransferControl,
) -> Result<(), AppError> {
    control.wait_until_running().await?;
    let target = remote_transfer_child_path(target_root, relative_path);
    if target.len() > 4_096 {
        return Err(directory_tree_limit_error());
    }
    let metadata = tokio::select! {
        biased;
        () = control.cancellation.cancelled() => return Err(control.cancellation_error()),
        result = remote_transfer_metadata(sftp, &target) => result?,
    };
    let Some(metadata) = metadata else {
        return Ok(());
    };
    if metadata.is_symlink() {
        return Err(directory_tree_unsupported_error());
    }
    if is_directory {
        if !metadata.is_dir() {
            return Err(directory_tree_unsupported_error());
        }
    } else {
        if !metadata.is_regular() {
            return Err(directory_tree_unsupported_error());
        }
        if *conflict_policy == ConflictPolicy::Ask {
            return Err(transfer_conflict_error());
        }
    }
    Ok(())
}

async fn validate_local_transfer_destinations(
    target_root: &std::path::Path,
    entries: &[RemoteTransferEntry],
    conflict_policy: &ConflictPolicy,
    control: &TransferControl,
) -> Result<(), AppError> {
    for entry in entries {
        control.wait_until_running().await?;
        let target = local_transfer_child_path(target_root, &entry.relative_path);
        if target.to_string_lossy().len() > 4_096 {
            return Err(directory_tree_limit_error());
        }
        let metadata = tokio::select! {
            biased;
            () = control.cancellation.cancelled() => return Err(control.cancellation_error()),
            result = local_transfer_metadata(&target) => result?,
        };
        let Some(metadata) = metadata else {
            continue;
        };
        let file_type = metadata.file_type();
        if file_type.is_symlink() {
            return Err(directory_tree_unsupported_error());
        }
        if entry.is_directory {
            if !file_type.is_dir() {
                return Err(directory_tree_unsupported_error());
            }
        } else {
            if !file_type.is_file() {
                return Err(directory_tree_unsupported_error());
            }
            if *conflict_policy == ConflictPolicy::Ask {
                return Err(transfer_conflict_error());
            }
        }
    }
    Ok(())
}

pub(crate) async fn ensure_remote_transfer_directory(
    sftp: &russh_sftp::client::SftpSession,
    path: &str,
) -> Result<(), AppError> {
    if path.is_empty() || path.len() > 4_096 || path.contains('\0') {
        return Err(directory_tree_limit_error());
    }
    if let Some(metadata) = remote_transfer_metadata(sftp, path).await? {
        if metadata.is_dir() && !metadata.is_symlink() {
            return Ok(());
        }
        return Err(directory_tree_unsupported_error());
    }
    sftp.create_dir(path.to_owned())
        .await
        .map_err(|_| transfer_io_error("SFTP_CREATE_FAILED", "errors.sftpFailed"))
}

async fn ensure_local_transfer_directory(path: &std::path::Path) -> Result<(), AppError> {
    if path.as_os_str().is_empty() || path.to_string_lossy().len() > 4_096 {
        return Err(transfer_io_error(
            "LOCAL_PATH_INVALID",
            "errors.localPathInvalid",
        ));
    }
    if let Some(metadata) = local_transfer_metadata(path).await? {
        if metadata.is_dir() && !metadata.file_type().is_symlink() {
            return Ok(());
        }
        return Err(directory_tree_unsupported_error());
    }
    tokio::fs::create_dir(path)
        .await
        .map_err(|_| transfer_io_error("LOCAL_DIRECTORY_FAILED", "errors.localFileWriteFailed"))
}

async fn download_directory_file(
    sftp: &russh_sftp::client::SftpSession,
    source_path: &str,
    requested_target: &std::path::Path,
    conflict_policy: &ConflictPolicy,
    control: &TransferControl,
    on_progress: &(dyn Fn(u64, Option<u64>) + Send + Sync),
    base_bytes: u64,
) -> Result<u64, AppError> {
    let source_metadata = remote_transfer_metadata(sftp, source_path)
        .await?
        .ok_or_else(|| transfer_io_error("SFTP_STAT_FAILED", "errors.sftpFailed"))?;
    if source_metadata.is_symlink() || !source_metadata.is_regular() {
        return Err(directory_tree_unsupported_error());
    }
    let mut target = requested_target.to_path_buf();
    let existing = local_transfer_metadata(&target).await?;
    if let Some(metadata) = existing.as_ref() {
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(directory_tree_unsupported_error());
        }
        match conflict_policy {
            ConflictPolicy::Ask => return Err(transfer_conflict_error()),
            ConflictPolicy::Skip => return Ok(0),
            ConflictPolicy::Overwrite => {}
            ConflictPolicy::Rename => target = unique_local_path(&target).await?,
        }
    }
    if target.to_string_lossy().len() > 4_096 {
        return Err(directory_tree_limit_error());
    }
    let parent = target
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or_else(|| transfer_io_error("LOCAL_PATH_INVALID", "errors.localPathInvalid"))?;
    let temporary = parent.join(format!(".filex-part-{}", uuid::Uuid::new_v4()));
    if temporary.to_string_lossy().len() > 4_096 {
        return Err(directory_tree_limit_error());
    }
    let transfer_result = async {
        let mut remote = sftp
            .open(source_path.to_owned())
            .await
            .map_err(|_| transfer_io_error("SFTP_OPEN_FAILED", "errors.sftpFailed"))?;
        let mut local = tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .await
            .map_err(|_| {
                transfer_io_error("LOCAL_FILE_WRITE_FAILED", "errors.localFileWriteFailed")
            })?;
        let bytes =
            copy_transfer_stream(&mut remote, &mut local, control, on_progress, base_bytes).await?;
        control.begin_commit().await?;
        let commit_result = async {
            local.flush().await.map_err(|_| {
                transfer_io_error("LOCAL_FILE_FLUSH_FAILED", "errors.localFileWriteFailed")
            })?;
            local.sync_all().await.map_err(|_| {
                transfer_io_error("LOCAL_FILE_SYNC_FAILED", "errors.localFileWriteFailed")
            })?;
            remote
                .close()
                .await
                .map_err(|_| transfer_io_error("SFTP_CLOSE_FAILED", "errors.sftpFailed"))?;
            drop(local);
            atomic_commit_local_file(
                &temporary,
                &target,
                existing.is_some() && *conflict_policy == ConflictPolicy::Overwrite,
            )
            .await
        }
        .await;
        let end_result = control.end_commit();
        end_result?;
        commit_result?;
        Ok(bytes)
    }
    .await;
    if transfer_result.is_err() {
        let _ = tokio::fs::remove_file(&temporary).await;
    }
    transfer_result
}

async fn scan_local_transfer_tree(
    root: &std::path::Path,
    control: &TransferControl,
) -> Result<Vec<LocalTransferEntry>, AppError> {
    let mut entries = Vec::new();
    let mut directories = vec![(root.to_path_buf(), String::new(), 0_usize)];

    while let Some((directory_path, relative_parent, depth)) = directories.pop() {
        control.wait_until_running().await?;
        let mut directory = tokio::select! {
            biased;
            () = control.cancellation.cancelled() => return Err(control.cancellation_error()),
            result = tokio::fs::read_dir(&directory_path) => {
                result.map_err(|_| transfer_io_error("LOCAL_DIRECTORY_FAILED", "errors.localFileReadFailed"))?
            }
        };
        let mut child_directories = Vec::new();
        loop {
            control.wait_until_running().await?;
            let next = tokio::select! {
                biased;
                () = control.cancellation.cancelled() => return Err(control.cancellation_error()),
                result = directory.next_entry() => {
                    result.map_err(|_| transfer_io_error("LOCAL_DIRECTORY_FAILED", "errors.localFileReadFailed"))?
                },
            };
            let Some(entry) = next else {
                break;
            };
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| directory_tree_unsupported_error())?;
            if !valid_directory_sync_segment(&name) {
                return Err(directory_tree_unsupported_error());
            }
            let relative_path = join_relative_sync_path(&relative_parent, &name);
            if relative_path.len() > 4_096 || entries.len() >= DIRECTORY_SYNC_MAX_ENTRIES {
                return Err(directory_tree_limit_error());
            }
            let source_path = entry.path();
            if source_path.to_string_lossy().len() > 4_096 {
                return Err(directory_tree_limit_error());
            }
            let metadata = tokio::select! {
                biased;
                () = control.cancellation.cancelled() => return Err(control.cancellation_error()),
                result = tokio::fs::symlink_metadata(&source_path) => {
                    result.map_err(|_| transfer_io_error("LOCAL_FILE_READ_FAILED", "errors.localFileReadFailed"))?
                },
            };
            let file_type = metadata.file_type();
            if file_type.is_symlink() || (!file_type.is_dir() && !file_type.is_file()) {
                return Err(directory_tree_unsupported_error());
            }
            let is_directory = file_type.is_dir();
            entries.push(LocalTransferEntry {
                source_path: source_path.clone(),
                relative_path: relative_path.clone(),
                is_directory,
                size: if is_directory { 0 } else { metadata.len() },
            });
            if is_directory {
                if depth >= DIRECTORY_SYNC_MAX_DEPTH {
                    return Err(directory_tree_limit_error());
                }
                child_directories.push((source_path, relative_path, depth + 1));
            }
        }
        child_directories.sort_by(|left, right| right.1.cmp(&left.1));
        directories.extend(child_directories);
    }
    entries.sort_by(|left, right| {
        left.relative_path
            .matches('/')
            .count()
            .cmp(&right.relative_path.matches('/').count())
            .then_with(|| left.relative_path.cmp(&right.relative_path))
    });
    Ok(entries)
}

pub(crate) async fn scan_remote_download_tree(
    directory_reader: &SftpDirectoryReader,
    sftp: &russh_sftp::client::SftpSession,
    root: &str,
    control: &TransferControl,
) -> Result<Vec<RemoteTransferEntry>, AppError> {
    if root.is_empty() || root.len() > 4_096 {
        return Err(directory_tree_limit_error());
    }
    let mut entries = Vec::new();
    let initial_ancestors = BTreeSet::from([root.to_owned()]);
    let mut directories = vec![(root.to_owned(), String::new(), 0_usize, initial_ancestors)];

    while let Some((directory_path, relative_parent, depth, ancestors)) = directories.pop() {
        control.wait_until_running().await?;
        let remaining = DIRECTORY_SYNC_MAX_ENTRIES.saturating_sub(entries.len());
        let listed = directory_reader
            .read_dir_limited(&directory_path, remaining, control.cancellation.cancelled())
            .await
            .map_err(map_transfer_directory_read_error)?;
        let mut child_directories = Vec::new();
        for entry in listed {
            control.wait_until_running().await?;
            if control.cancellation.is_cancelled() {
                return Err(transfer_cancelled_error());
            }
            let name = entry.name;
            if name == "." || name == ".." {
                continue;
            }
            if !valid_directory_sync_segment(&name) {
                return Err(directory_tree_unsupported_error());
            }
            let relative_path = join_relative_sync_path(&relative_parent, &name);
            if relative_path.len() > 4_096 || entries.len() >= DIRECTORY_SYNC_MAX_ENTRIES {
                return Err(directory_tree_limit_error());
            }
            let remote_path = join_remote_directory_path(&directory_path, &name);
            if remote_path.len() > 4_096 {
                return Err(directory_tree_limit_error());
            }
            let metadata = entry.attributes;
            if metadata.is_symlink() {
                let canon_result = tokio::select! {
                    biased;
                    () = control.cancellation.cancelled() => return Err(control.cancellation_error()),
                    result = sftp.canonicalize(remote_path.clone()) => result,
                };
                let Ok(canon_target) = canon_result else {
                    continue;
                };
                if canon_target.len() > 4_096 {
                    return Err(directory_tree_limit_error());
                }
                let meta_result = tokio::select! {
                    biased;
                    () = control.cancellation.cancelled() => return Err(control.cancellation_error()),
                    result = sftp.metadata(canon_target.clone()) => result,
                };
                let Ok(target_meta) = meta_result else {
                    continue;
                };
                if target_meta.is_dir() {
                    if ancestors.contains(&canon_target) {
                        continue;
                    }
                    entries.push(RemoteTransferEntry {
                        remote_path: canon_target.clone(),
                        relative_path: relative_path.clone(),
                        is_directory: true,
                        size: Some(0),
                        permissions: target_meta.permissions,
                    });
                    if depth >= DIRECTORY_SYNC_MAX_DEPTH {
                        return Err(directory_tree_limit_error());
                    }
                    let mut next_ancestors = ancestors.clone();
                    next_ancestors.insert(canon_target.clone());
                    child_directories.push((
                        canon_target,
                        relative_path,
                        depth + 1,
                        next_ancestors,
                    ));
                } else if target_meta.is_regular() {
                    entries.push(RemoteTransferEntry {
                        remote_path: canon_target,
                        relative_path,
                        is_directory: false,
                        size: target_meta.size,
                        permissions: target_meta.permissions,
                    });
                }
                continue;
            }
            let is_directory = metadata.is_dir();
            if !is_directory && !metadata.is_regular() {
                continue;
            }
            entries.push(RemoteTransferEntry {
                remote_path: remote_path.clone(),
                relative_path: relative_path.clone(),
                is_directory,
                size: if is_directory { Some(0) } else { metadata.size },
                permissions: metadata.permissions,
            });
            if is_directory {
                if depth >= DIRECTORY_SYNC_MAX_DEPTH {
                    return Err(directory_tree_limit_error());
                }
                let canon_dir = tokio::select! {
                    biased;
                    () = control.cancellation.cancelled() => return Err(control.cancellation_error()),
                    result = sftp.canonicalize(remote_path.clone()) => result.unwrap_or(remote_path),
                };
                if ancestors.contains(&canon_dir) {
                    continue;
                }
                let mut next_ancestors = ancestors.clone();
                next_ancestors.insert(canon_dir.clone());
                child_directories.push((canon_dir, relative_path, depth + 1, next_ancestors));
            }
        }
        child_directories.sort_by(|left, right| right.1.cmp(&left.1));
        directories.extend(child_directories);
    }
    entries.sort_by(|left, right| {
        left.relative_path
            .matches('/')
            .count()
            .cmp(&right.relative_path.matches('/').count())
            .then_with(|| left.relative_path.cmp(&right.relative_path))
    });
    Ok(entries)
}

pub(crate) async fn scan_remote_transfer_tree(
    directory_reader: &SftpDirectoryReader,
    root: &str,
    control: Option<&TransferControl>,
    copy_control: Option<&CopyOperationControl>,
) -> Result<Vec<RemoteTransferEntry>, AppError> {
    if root.is_empty() || root.len() > 4_096 {
        return Err(directory_tree_limit_error());
    }
    let mut entries = Vec::new();
    let mut directories = vec![(root.to_owned(), String::new(), 0_usize)];

    while let Some((directory_path, relative_parent, depth)) = directories.pop() {
        if let Some(control) = control {
            control.wait_until_running().await?;
        }
        if let Some(copy_control) = copy_control {
            copy_control.check_cancelled()?;
        }
        let remaining = DIRECTORY_SYNC_MAX_ENTRIES.saturating_sub(entries.len());
        let listed = if let Some(control) = control {
            directory_reader
                .read_dir_limited(&directory_path, remaining, control.cancellation.cancelled())
                .await
                .map_err(map_transfer_directory_read_error)?
        } else if let Some(copy_control) = copy_control {
            directory_reader
                .read_dir_limited(
                    &directory_path,
                    remaining,
                    copy_control.cancellation_token().cancelled(),
                )
                .await
                .map_err(map_transfer_directory_read_error)?
        } else {
            directory_reader
                .read_dir_limited(&directory_path, remaining, std::future::pending::<()>())
                .await
                .map_err(map_transfer_directory_read_error)?
        };
        let mut child_directories = Vec::new();
        for entry in listed {
            if let Some(control) = control {
                control.wait_until_running().await?;
                if control.cancellation.is_cancelled() {
                    return Err(transfer_cancelled_error());
                }
            }
            if let Some(copy_control) = copy_control {
                copy_control.check_cancelled()?;
            }
            let name = entry.name;
            if name == "." || name == ".." {
                continue;
            }
            if !valid_directory_sync_segment(&name) {
                return Err(directory_tree_unsupported_error());
            }
            let relative_path = join_relative_sync_path(&relative_parent, &name);
            if relative_path.len() > 4_096 || entries.len() >= DIRECTORY_SYNC_MAX_ENTRIES {
                return Err(directory_tree_limit_error());
            }
            let remote_path = join_remote_directory_path(&directory_path, &name);
            if remote_path.len() > 4_096 {
                return Err(directory_tree_limit_error());
            }
            let metadata = entry.attributes;
            let is_directory = metadata.is_dir();
            if metadata.is_symlink() || (!is_directory && !metadata.is_regular()) {
                return Err(directory_tree_unsupported_error());
            }
            entries.push(RemoteTransferEntry {
                remote_path: remote_path.clone(),
                relative_path: relative_path.clone(),
                is_directory,
                size: if is_directory { Some(0) } else { metadata.size },
                permissions: metadata.permissions,
            });
            if is_directory {
                if depth >= DIRECTORY_SYNC_MAX_DEPTH {
                    return Err(directory_tree_limit_error());
                }
                child_directories.push((remote_path, relative_path, depth + 1));
            }
        }
        child_directories.sort_by(|left, right| right.1.cmp(&left.1));
        directories.extend(child_directories);
    }
    entries.sort_by(|left, right| {
        left.relative_path
            .matches('/')
            .count()
            .cmp(&right.relative_path.matches('/').count())
            .then_with(|| left.relative_path.cmp(&right.relative_path))
    });
    Ok(entries)
}

fn map_transfer_directory_read_error(error: SshError) -> AppError {
    match error {
        SshError::DirectoryEntryLimit => directory_tree_limit_error(),
        SshError::Cancelled => transfer_cancelled_error(),
        _ => transfer_io_error("SFTP_LIST_FAILED", "errors.sftpFailed"),
    }
}

async fn copy_stream_cancellable<R, W>(
    reader: &mut R,
    writer: &mut W,
    cancellation: &CancellationToken,
) -> std::io::Result<u64>
where
    R: AsyncRead + Unpin + ?Sized,
    W: AsyncWrite + Unpin + ?Sized,
{
    let mut buffer = vec![0_u8; 64 * 1024];
    let mut copied = 0_u64;
    loop {
        let read = tokio::select! {
            biased;
            () = cancellation.cancelled() => {
                return Err(std::io::Error::new(std::io::ErrorKind::Interrupted, "copy cancelled"));
            }
            result = reader.read(&mut buffer) => result?,
        };
        if read == 0 {
            return Ok(copied);
        }
        tokio::select! {
            biased;
            () = cancellation.cancelled() => {
                return Err(std::io::Error::new(std::io::ErrorKind::Interrupted, "copy cancelled"));
            }
            result = writer.write_all(&buffer[..read]) => result?,
        }
        copied = copied.checked_add(read as u64).ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, "copy byte count overflow")
        })?;
    }
}

pub(crate) async fn remote_transfer_metadata(
    sftp: &russh_sftp::client::SftpSession,
    path: &str,
) -> Result<Option<FileAttributes>, AppError> {
    match sftp.symlink_metadata(path.to_owned()).await {
        Ok(metadata) => Ok(Some(metadata)),
        Err(russh_sftp::client::error::Error::Status(status))
            if status.status_code == russh_sftp::protocol::StatusCode::NoSuchFile =>
        {
            Ok(None)
        }
        Err(_) => Err(transfer_io_error("SFTP_STAT_FAILED", "errors.sftpFailed")),
    }
}

pub(crate) async fn remove_remote_tree(
    session: &ConnectedSshSession,
    sftp: &russh_sftp::client::SftpSession,
    root: &str,
) -> Result<(), AppError> {
    if root.is_empty() || root.len() > 4_096 {
        return Err(directory_tree_limit_error());
    }
    let directory_reader = session
        .open_sftp_directory_reader()
        .await
        .map_err(|_| remote_copy_error())?;
    let cleanup_result = async {
        let mut pending = vec![(root.to_owned(), 0_usize, false)];
        let mut visited_entries = 0_usize;
        while let Some((path, depth, remove_directory)) = pending.pop() {
            if remove_directory {
                sftp.remove_dir(path)
                    .await
                    .map_err(|_| remote_copy_error())?;
                continue;
            }
            let Some(metadata) = remote_transfer_metadata(sftp, &path).await? else {
                continue;
            };
            if metadata.is_symlink() || metadata.is_regular() {
                sftp.remove_file(path)
                    .await
                    .map_err(|_| remote_copy_error())?;
                continue;
            }
            if !metadata.is_dir() || depth > DIRECTORY_SYNC_MAX_DEPTH {
                return Err(directory_tree_limit_error());
            }
            if let Some(permissions) = metadata.permissions {
                let mut attributes = FileAttributes::empty();
                attributes.permissions = Some(permissions | 0o700);
                let _ = sftp.set_metadata(path.clone(), attributes).await;
            }
            let remaining = DIRECTORY_SYNC_MAX_ENTRIES.saturating_sub(visited_entries);
            let entries = directory_reader
                .read_dir_limited(&path, remaining, std::future::pending::<()>())
                .await
                .map_err(map_transfer_directory_read_error)?;
            pending.push((path.clone(), depth, true));
            for entry in entries {
                let name = entry.name;
                if !valid_directory_sync_segment(&name) {
                    return Err(directory_tree_unsupported_error());
                }
                visited_entries = visited_entries.saturating_add(1);
                if visited_entries > DIRECTORY_SYNC_MAX_ENTRIES {
                    return Err(directory_tree_limit_error());
                }
                let child_path = join_remote_directory_path(&path, &name);
                if child_path.len() > 4_096 {
                    return Err(directory_tree_limit_error());
                }
                pending.push((child_path, depth + 1, false));
            }
        }
        Ok(())
    }
    .await;
    let close_result = directory_reader.close();
    cleanup_result?;
    close_result.map_err(|_| remote_copy_error())?;
    Ok(())
}

pub(crate) async fn canonical_remote_transfer_target(
    sftp: &russh_sftp::client::SftpSession,
    requested_path: &str,
) -> Result<String, AppError> {
    if requested_path.is_empty() || requested_path.len() > 4_096 || requested_path.contains('\0') {
        return Err(invalid_remote_path_error());
    }
    let (requested_parent, name) = split_remote_parent(requested_path)?;
    if !valid_directory_sync_segment(name) {
        return Err(invalid_remote_path_error());
    }
    let parent = sftp
        .canonicalize(requested_parent.to_owned())
        .await
        .map_err(|_| invalid_remote_path_error())?;
    let metadata = sftp
        .metadata(parent.clone())
        .await
        .map_err(|_| invalid_remote_path_error())?;
    if !metadata.is_dir() {
        return Err(invalid_remote_path_error());
    }
    let target = join_remote_directory_path(&parent, name);
    if target.len() > 4_096 {
        return Err(directory_tree_limit_error());
    }
    Ok(target)
}

async fn local_transfer_metadata(
    path: &std::path::Path,
) -> Result<Option<std::fs::Metadata>, AppError> {
    match tokio::fs::symlink_metadata(path).await {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(transfer_io_error(
            "LOCAL_PATH_INVALID",
            "errors.localPathInvalid",
        )),
    }
}

async fn remove_local_transfer_tree(root: &std::path::Path) -> Result<(), AppError> {
    let mut pending = vec![(root.to_path_buf(), 0_usize, false)];
    let mut visited_entries = 0_usize;
    while let Some((path, depth, remove_directory)) = pending.pop() {
        if remove_directory {
            tokio::fs::remove_dir(&path).await.map_err(|_| {
                transfer_io_error("LOCAL_FILE_WRITE_FAILED", "errors.localFileWriteFailed")
            })?;
            continue;
        }
        let metadata = match tokio::fs::symlink_metadata(&path).await {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => {
                return Err(transfer_io_error(
                    "LOCAL_PATH_INVALID",
                    "errors.localPathInvalid",
                ));
            }
        };
        let file_type = metadata.file_type();
        if file_type.is_symlink() || file_type.is_file() {
            tokio::fs::remove_file(&path).await.map_err(|_| {
                transfer_io_error("LOCAL_FILE_WRITE_FAILED", "errors.localFileWriteFailed")
            })?;
        } else if file_type.is_dir() {
            if depth > DIRECTORY_SYNC_MAX_DEPTH {
                return Err(directory_tree_limit_error());
            }
            let mut directory = tokio::fs::read_dir(&path).await.map_err(|_| {
                transfer_io_error("LOCAL_DIRECTORY_FAILED", "errors.localFileWriteFailed")
            })?;
            pending.push((path, depth, true));
            while let Some(entry) = directory.next_entry().await.map_err(|_| {
                transfer_io_error("LOCAL_DIRECTORY_FAILED", "errors.localFileWriteFailed")
            })? {
                visited_entries = visited_entries.saturating_add(1);
                if visited_entries > DIRECTORY_SYNC_MAX_ENTRIES {
                    return Err(directory_tree_limit_error());
                }
                pending.push((entry.path(), depth + 1, false));
            }
        } else {
            return Err(directory_tree_unsupported_error());
        }
    }
    Ok(())
}

pub(crate) fn remote_transfer_child_path(root: &str, relative_path: &str) -> String {
    if relative_path.is_empty() {
        root.to_owned()
    } else {
        join_remote_directory_path(root, relative_path)
    }
}

fn local_transfer_child_path(root: &std::path::Path, relative_path: &str) -> PathBuf {
    root.join(relative_path)
}

pub(crate) async fn copy_transfer_stream<R, W>(
    reader: &mut R,
    writer: &mut W,
    control: &TransferControl,
    on_progress: &(dyn Fn(u64, Option<u64>) + Send + Sync),
    base_bytes: u64,
) -> Result<u64, AppError>
where
    R: AsyncRead + Unpin,
    W: tokio::io::AsyncWrite + Unpin,
{
    const BUFFER_BYTES: usize = 64 * 1024;
    const PROGRESS_INTERVAL: Duration = Duration::from_millis(250);

    let mut buffer = vec![0_u8; BUFFER_BYTES];
    let mut copied = 0_u64;
    let mut reported_bytes = base_bytes;
    let mut last_reported_at = Instant::now();

    loop {
        control.wait_until_running().await?;
        let read = tokio::select! {
            result = reader.read(&mut buffer) => match result {
                Ok(n) => n,
                Err(_) => {
                    let aggregate = base_bytes.saturating_add(copied);
                    control.bytes_transferred.store(aggregate, Ordering::Release);
                    on_progress(aggregate, None);
                    return Err(transfer_io_error("TRANSFER_STREAM_FAILED", "errors.transferStreamFailed"));
                }
            },
            () = control.cancellation.cancelled() => return Err(control.cancellation_error()),
        };
        if read == 0 {
            break;
        }

        control.wait_until_running().await?;
        tokio::select! {
            result = writer.write_all(&buffer[..read]) => {
                if result.is_err() {
                    let aggregate = base_bytes.saturating_add(copied);
                    control.bytes_transferred.store(aggregate, Ordering::Release);
                    on_progress(aggregate, None);
                    return Err(transfer_io_error("TRANSFER_STREAM_FAILED", "errors.transferStreamFailed"));
                }
            },
            () = control.cancellation.cancelled() => return Err(control.cancellation_error()),
        }

        copied = copied.saturating_add(read as u64);
        let aggregate = base_bytes.saturating_add(copied);
        control
            .bytes_transferred
            .store(aggregate, Ordering::Release);
        if last_reported_at.elapsed() >= PROGRESS_INTERVAL {
            on_progress(aggregate, None);
            reported_bytes = aggregate;
            last_reported_at = Instant::now();
        }
    }

    let aggregate = base_bytes.saturating_add(copied);
    if aggregate != reported_bytes {
        control
            .bytes_transferred
            .store(aggregate, Ordering::Release);
        on_progress(aggregate, None);
    }
    Ok(copied)
}

pub(crate) async fn unique_remote_path(
    sftp: &russh_sftp::client::SftpSession,
    original: &str,
) -> Result<String, AppError> {
    for suffix in 1..=1000 {
        let candidate = format!("{original}.copy-{suffix}");
        let exists = sftp
            .try_exists(candidate.clone())
            .await
            .map_err(|_| transfer_io_error("SFTP_STAT_FAILED", "errors.sftpFailed"))?;
        if !exists {
            return Ok(candidate);
        }
    }
    Err(transfer_io_error(
        "TRANSFER_RENAME_EXHAUSTED",
        "errors.transferConflict",
    ))
}

async fn unique_local_path(original: &std::path::Path) -> Result<std::path::PathBuf, AppError> {
    for suffix in 1..=1000 {
        let candidate = original.with_extension(format!(
            "{}.copy-{suffix}",
            original
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or_default()
        ));
        if !tokio::fs::try_exists(&candidate).await.unwrap_or(false) {
            return Ok(candidate);
        }
    }
    Err(transfer_io_error(
        "TRANSFER_RENAME_EXHAUSTED",
        "errors.transferConflict",
    ))
}

pub(crate) fn build_remote_tar_command(
    remote_directory: &str,
    entry_names: &[String],
) -> Result<String, AppError> {
    const MAX_ARCHIVE_ENTRIES: usize = 256;
    let dir = remote_directory.trim();
    if dir.is_empty() || dir.len() > 4_096 || dir.contains('\0') {
        return Err(transfer_io_error(
            "REMOTE_ARCHIVE_INVALID_PATH",
            "errors.remoteArchiveFailed",
        ));
    }
    if entry_names.is_empty() || entry_names.len() > MAX_ARCHIVE_ENTRIES {
        return Err(transfer_io_error(
            "REMOTE_ARCHIVE_INVALID_ENTRIES",
            "errors.remoteArchiveFailed",
        ));
    }
    let mut parts = Vec::with_capacity(entry_names.len() + 4);
    parts.push("tar -czf - -C".to_owned());
    parts.push(posix_single_quote(dir));
    parts.push("--".to_owned());
    for name in entry_names {
        let trimmed = name.trim();
        if trimmed.is_empty()
            || trimmed.len() > 255
            || trimmed == "."
            || trimmed == ".."
            || trimmed.contains('/')
            || trimmed.contains('\\')
            || trimmed.contains('\0')
        {
            return Err(transfer_io_error(
                "REMOTE_ARCHIVE_INVALID_ENTRIES",
                "errors.remoteArchiveFailed",
            ));
        }
        parts.push(posix_single_quote(trimmed));
    }
    Ok(parts.join(" "))
}

pub(crate) const REMOTE_DIRECTORY_USAGE_SCRIPT: &str = r#"target=$(cd -- "$1" 2>/dev/null && pwd -P) || exit 2
if LC_ALL=C du -ah -0 --max-depth=0 -- /dev/null >/dev/null 2>&1; then
  printf 'NUL\0%s\0' "$target"
  if [ "$target" = "/" ]; then
    LC_ALL=C du -ah -0 --max-depth=1 --exclude=/proc --exclude=/sys --exclude=/dev -- "$target" 2>/dev/null
  else
    LC_ALL=C du -ah -0 --max-depth=1 -- "$target" 2>/dev/null
  fi
  exit $?
fi
printf 'NL\n%s\n' "$target"
if [ "$target" = "/" ]; then
  LC_ALL=C du -ahx -d 1 -- "$target" 2>/dev/null || LC_ALL=C du -ahx --max-depth=1 -- "$target" 2>/dev/null
else
  LC_ALL=C du -ah -d 1 -- "$target" 2>/dev/null || LC_ALL=C du -ah --max-depth=1 -- "$target" 2>/dev/null
fi"#;

fn build_remote_directory_usage_command(path: &str) -> String {
    format!(
        "LC_ALL=C sh -c {} _ {}",
        posix_single_quote(REMOTE_DIRECTORY_USAGE_SCRIPT),
        posix_single_quote(path)
    )
}

fn normalize_posix_usage_path(raw: &str) -> String {
    let trimmed = raw.trim_end_matches('/');
    if trimmed.is_empty() {
        "/".to_owned()
    } else {
        trimmed.to_owned()
    }
}

pub(crate) fn parse_remote_directory_usage_output(
    stdout: &[u8],
    exit_status: Option<u32>,
) -> Result<RemoteDirectoryUsage, AppError> {
    let (resolved_path, records): (String, Vec<String>) =
        if let Some(rest) = stdout.strip_prefix(b"NUL\0") {
            let mut iter = rest.split(|byte| *byte == 0);
            let target_bytes = iter.next().ok_or_else(directory_usage_failed_error)?;
            let target = normalize_posix_usage_path(&String::from_utf8_lossy(target_bytes));
            let lines = iter
                .filter(|chunk| !chunk.is_empty())
                .map(|chunk| String::from_utf8_lossy(chunk).into_owned())
                .collect();
            (target, lines)
        } else if let Some(rest) = stdout.strip_prefix(b"NL\n") {
            let text = String::from_utf8_lossy(rest);
            let mut lines = text.lines();
            let target_line = lines.next().ok_or_else(directory_usage_failed_error)?;
            let target = normalize_posix_usage_path(target_line);
            let records = lines
                .filter(|line| !line.is_empty())
                .map(str::to_owned)
                .collect();
            (target, records)
        } else {
            return Err(directory_usage_failed_error());
        };

    let mut total_size_label: Option<String> = None;
    let mut entry_size_labels = BTreeMap::new();
    let child_prefix = if resolved_path == "/" {
        "/".to_owned()
    } else {
        format!("{resolved_path}/")
    };

    for record in records {
        let Some((size_raw, path_raw)) = record.split_once('\t') else {
            continue;
        };
        let size_label = size_raw.trim();
        if size_label.is_empty() {
            continue;
        }
        let normalized_entry = normalize_posix_usage_path(path_raw);
        if normalized_entry == resolved_path {
            total_size_label = Some(size_label.to_owned());
        } else if let Some(child_name) = normalized_entry.strip_prefix(&child_prefix)
            && !child_name.is_empty()
            && !child_name.contains('/')
        {
            entry_size_labels.insert(child_name.to_owned(), size_label.to_owned());
        }
    }

    let total_size_label = total_size_label.ok_or_else(directory_usage_failed_error)?;
    Ok(RemoteDirectoryUsage {
        path: resolved_path,
        total_size_label,
        entry_size_labels,
        partial: exit_status != Some(0),
    })
}

async fn resolve_remote_copy_target_name(
    sftp: &russh_sftp::client::SftpSession,
    destination_parent: &str,
    requested_name: &str,
    is_directory: bool,
    auto_rename: bool,
    copy_suffix: &str,
    attempt: &mut usize,
) -> Result<String, AppError> {
    if !auto_rename {
        let target = join_remote_path(destination_parent, requested_name);
        if target.len() > 4_096 {
            return Err(invalid_remote_path_error());
        }
        if remote_entry_exists(sftp, target).await? {
            return Err(remote_move_target_exists_error());
        }
        return Ok(requested_name.to_owned());
    }
    while *attempt < 1_000 {
        let candidate =
            next_copy_candidate_name(requested_name, is_directory, copy_suffix, *attempt);
        let target = join_remote_path(destination_parent, &candidate);
        if target.len() > 4_096 {
            return Err(invalid_remote_path_error());
        }
        if !remote_entry_exists(sftp, target).await? {
            return Ok(candidate);
        }
        *attempt += 1;
    }
    Err(remote_move_target_exists_error())
}

pub(crate) fn posix_parent_path(path: &str) -> Option<String> {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() || trimmed == "/" {
        return None;
    }
    match trimmed.rsplit_once('/') {
        Some(("", _)) => Some("/".to_owned()),
        Some((parent, _)) => Some(parent.to_owned()),
        None => None,
    }
}

pub(crate) fn symlink_target_unavailable_error() -> AppError {
    AppError {
        code: "SYMLINK_TARGET_UNAVAILABLE".to_owned(),
        message_key: "errors.symlinkTargetUnavailable".to_owned(),
        retryable: false,
        remote_state: RemoteState::Unchanged,
        field: Some("path".to_owned()),
    }
}

pub(crate) fn directory_usage_failed_error() -> AppError {
    AppError {
        code: "DIRECTORY_USAGE_FAILED".to_owned(),
        message_key: "errors.directoryUsageFailed".to_owned(),
        retryable: true,
        remote_state: RemoteState::Unchanged,
        field: Some("path".to_owned()),
    }
}

fn posix_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

pub(crate) fn directory_tree_limit_error() -> AppError {
    AppError {
        code: "DIRECTORY_TREE_LIMIT_EXCEEDED".to_owned(),
        message_key: "errors.directoryTreeLimit".to_owned(),
        retryable: false,
        remote_state: RemoteState::NotApplicable,
        field: Some("path".to_owned()),
    }
}

pub(crate) fn directory_tree_unsupported_error() -> AppError {
    AppError {
        code: "DIRECTORY_TREE_UNSUPPORTED".to_owned(),
        message_key: "errors.directoryTreeUnsupported".to_owned(),
        retryable: false,
        remote_state: RemoteState::Unknown,
        field: Some("path".to_owned()),
    }
}

pub(crate) fn transfer_conflict_error() -> AppError {
    transfer_io_error("TRANSFER_CONFLICT", "errors.transferConflict")
}

fn transfer_cancelled_error() -> AppError {
    AppError {
        code: "TRANSFER_CANCELLED".to_owned(),
        message_key: "errors.transferCancelled".to_owned(),
        retryable: true,
        remote_state: RemoteState::Unknown,
        field: None,
    }
}

#[cfg(test)]
pub(crate) fn transfer_cancelled_error_for_test() -> AppError {
    transfer_cancelled_error()
}

fn copy_commit_in_progress_error() -> AppError {
    AppError {
        code: "FILE_COPY_COMMIT_IN_PROGRESS".to_owned(),
        message_key: "errors.fileCopyCommitInProgress".to_owned(),
        retryable: true,
        remote_state: RemoteState::Unknown,
        field: None,
    }
}

fn transfer_control_transition_error() -> AppError {
    AppError {
        code: "TRANSFER_INVALID_TRANSITION".to_owned(),
        message_key: "errors.transferInvalidTransition".to_owned(),
        retryable: false,
        remote_state: RemoteState::NotApplicable,
        field: None,
    }
}

pub(crate) fn transfer_io_error(code: &str, message_key: &str) -> AppError {
    AppError {
        code: code.to_owned(),
        message_key: message_key.to_owned(),
        retryable: true,
        remote_state: RemoteState::Unknown,
        field: None,
    }
}

#[cfg(test)]
mod tests {
    use filex_contracts::{
        AuthenticationMethod, ConnectionProfile, ConnectionState, EnvironmentKind,
    };

    use super::{
        SessionRuntime, parse_linux_network_output, parse_posix_process_output,
        permission_scope_matches, validate_remote_permission_input,
    };

    fn hex(value: &str) -> String {
        value
            .as_bytes()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    fn profile(
        authentication_method: AuthenticationMethod,
        proxy_jump: Option<&str>,
    ) -> ConnectionProfile {
        let identity_file = if authentication_method == AuthenticationMethod::PrivateKey {
            Some("fixture-private-key".to_owned())
        } else {
            None
        };
        ConnectionProfile {
            id: "profile-1".to_owned(),
            name: "test-host".to_owned(),
            group: "test".to_owned(),
            host: "example.com".to_owned(),
            port: 22,
            username: "operator".to_owned(),
            environment: EnvironmentKind::Development,
            favorite: false,
            tags: Vec::new(),
            authentication_method,
            identity_file,
            key_id: None,
            proxy_jump: proxy_jump.map(str::to_owned),
            proxy_jump_profile_ids: Vec::new(),
            proxy_profile_id: None,
            x11_forwarding: None,
            credential_ref: None,
            state: ConnectionState::Idle,
            latency_ms: None,
            last_used_at: None,
        }
    }

    #[test]
    fn allows_password_profiles_without_a_jump_host() {
        let profile = profile(AuthenticationMethod::Password, None);

        assert!(SessionRuntime::validate_profile_support(&profile).is_ok());
    }

    #[test]
    fn allows_private_key_and_agent_authentication() {
        let private_key = profile(AuthenticationMethod::PrivateKey, None);
        assert!(SessionRuntime::validate_profile_support(&private_key).is_ok());

        let agent = profile(AuthenticationMethod::Agent, None);
        assert!(SessionRuntime::validate_profile_support(&agent).is_ok());

        let mut missing_key = private_key;
        missing_key.identity_file = None;
        let path_error = SessionRuntime::validate_profile_support(&missing_key)
            .expect_err("private-key profiles require an identity file");
        assert_eq!(path_error.code, "SSH_PRIVATE_KEY_PATH_REQUIRED");

        let jump_host = profile(AuthenticationMethod::Password, Some("bastion.internal"));
        let jump_error = SessionRuntime::validate_profile_support(&jump_host)
            .expect_err("unmapped ProxyJump must not fall back to a direct connection");
        assert_eq!(jump_error.code, "SSH_PROXY_JUMP_MAPPING_REQUIRED");
    }

    #[test]
    fn permission_scope_distinguishes_files_and_directories() {
        use filex_contracts::RemotePermissionScope;

        assert!(permission_scope_matches(
            &RemotePermissionScope::All,
            false,
            true,
        ));
        assert!(permission_scope_matches(
            &RemotePermissionScope::All,
            true,
            false,
        ));
        assert!(!permission_scope_matches(
            &RemotePermissionScope::Files,
            true,
            false,
        ));
        assert!(!permission_scope_matches(
            &RemotePermissionScope::Directories,
            false,
            true,
        ));
    }

    #[test]
    fn recursive_permission_input_rejects_unsafe_paths_and_modes() {
        use filex_contracts::{RemotePermissionScope, UpdateRemotePermissionsInput};

        let mut input = UpdateRemotePermissionsInput {
            path: "/srv/app".to_owned(),
            mode: 0o750,
            recursive: true,
            scope: RemotePermissionScope::Files,
        };
        assert!(validate_remote_permission_input(&input).is_ok());
        input.path = "/srv/../etc".to_owned();
        assert!(validate_remote_permission_input(&input).is_err());
        input.path = "/srv/app".to_owned();
        input.mode = 0o10000;
        assert!(validate_remote_permission_input(&input).is_err());
    }

    #[test]
    fn parses_safe_process_detail_metadata() {
        let output = format!(
            "PLATFORM=POSIX\nP\t42\t1\t{}\t12.5\t00:01:02\t2048\tS\t{}\t120\t{}\n",
            hex("root"),
            hex("Mon Nov 10 10:00:00 2026"),
            hex("sshd"),
        );

        let parsed = parse_posix_process_output(&output, 1_700_000_000_000)
            .expect("process fixture should parse");
        assert_eq!(parsed.processes.len(), 1);
        let process = &parsed.processes[0];
        assert_eq!(process.pid, 42);
        assert_eq!(process.parent_pid, Some(1));
        assert_eq!(process.user.as_deref(), Some("root"));
        assert_eq!(process.name, "sshd");
        assert_eq!(process.memory_bytes, Some(2 * 1024 * 1024));
        assert_eq!(process.started_at_ms, Some(1_699_999_880_000));
        assert!(process.can_terminate);
    }

    #[test]
    fn parses_bounded_linux_interfaces_endpoints_and_routes() {
        let output = format!(
            "PLATFORM=LINUX\nI\t{}\t{}\t{}\t1500\t1000\t2000\t0\nE\t{}\t{}\t{}\t{}\t{}\nT\t{}\t{}\t{}\t100\t{}\n",
            hex("eth0"),
            hex("up"),
            hex("10.0.0.2/24,fe80::1/64"),
            hex("tcp"),
            hex("LISTEN"),
            hex("0.0.0.0:22"),
            hex("*:*"),
            hex("users:((\"sshd\",pid=123,fd=3))"),
            hex("default"),
            hex("10.0.0.1"),
            hex("eth0"),
            hex("dhcp"),
        );

        let snapshot =
            parse_linux_network_output(&output, 1234).expect("network fixture should parse");
        assert_eq!(snapshot.interfaces[0].name, "eth0");
        assert_eq!(snapshot.interfaces[0].addresses.len(), 2);
        assert_eq!(snapshot.endpoints[0].local_port, Some(22));
        assert_eq!(snapshot.endpoints[0].pid, Some(123));
        assert_eq!(snapshot.endpoints[0].process_name.as_deref(), Some("sshd"));
        assert_eq!(snapshot.routes[0].destination, "default");
        assert_eq!(snapshot.routes[0].gateway.as_deref(), Some("10.0.0.1"));
    }

    #[test]
    fn selects_descending_cpu_and_memory_process_probes() {
        use super::{decode_process_name, posix_process_probe, windows_process_script};
        use filex_contracts::ProcessSortBy;

        let cpu_probe = posix_process_probe(ProcessSortBy::Cpu);
        let memory_probe = posix_process_probe(ProcessSortBy::Memory);
        assert!(cpu_probe.contains(
            "ps -e -o pid= -o ppid= -o user= -o pcpu= -o time= -o rss= -o vsz= -o stat="
        ));
        assert!(memory_probe.contains(
            "ps -e -o pid= -o ppid= -o user= -o pcpu= -o time= -o rss= -o vsz= -o stat="
        ));
        assert!(!cpu_probe.contains("pid=,ppid="));
        assert!(!memory_probe.contains("pid=,ppid="));
        assert!(cpu_probe.contains("sort -k4,4nr -k6,6nr"));
        assert!(memory_probe.contains("sort -k6,6nr -k4,4nr"));
        assert!(
            windows_process_script(ProcessSortBy::Cpu)
                .contains("Sort-Object -Property CPU,WorkingSet64 -Descending")
        );
        assert!(
            windows_process_script(ProcessSortBy::Memory)
                .contains("Sort-Object -Property WorkingSet64,CPU -Descending")
        );
        assert_eq!(
            decode_process_name(&hex("kworker/0:0H"), true).as_deref(),
            Some("kworker/0:0H")
        );
        assert_eq!(
            decode_process_name(&hex("/usr/sbin/sshd"), true).as_deref(),
            Some("sshd")
        );
    }

    #[test]
    fn parses_enriched_posix_process_and_redacts_command_line_secrets() {
        let cmd = "java -Dfile.encoding=UTF-8 -Ddb.password=s3cr3t --token mytok123 --mysql-native-password=on mysql://root:topsecret@127.0.0.1:3306/app -jar /opt/app.jar";
        let output = format!(
            "PLATFORM=POSIX\nP\t26126\t26105\t{}\t0.4\t00:12:34\t843571\tSsl\t{}\t3600\t{}\t3145728\t48\t{}\t{}\t{}\n",
            hex("root"),
            hex("Mon Nov 10 10:00:00 2026"),
            hex("java"),
            hex("/usr/local/jdk1.8.0_251/bin/java"),
            hex("/opt/kkFileView-4.1.0"),
            hex(cmd),
        );

        let parsed = parse_posix_process_output(&output, 1_700_000_000_000)
            .expect("enriched process fixture should parse");
        assert_eq!(parsed.processes.len(), 1);
        let process = &parsed.processes[0];
        assert_eq!(process.virtual_memory_bytes, Some(3_145_728 * 1024));
        assert_eq!(process.threads, Some(48));
        assert_eq!(
            process.executable_path.as_deref(),
            Some("/usr/local/jdk1.8.0_251/bin/java")
        );
        assert_eq!(
            process.working_directory.as_deref(),
            Some("/opt/kkFileView-4.1.0")
        );
        let redacted = process
            .command_line
            .as_deref()
            .expect("command line should be populated");
        assert!(redacted.contains("-Dfile.encoding=UTF-8"));
        assert!(redacted.contains("-Ddb.password=[REDACTED]"));
        assert!(redacted.contains("--token [REDACTED]"));
        assert!(redacted.contains("--mysql-native-password=on"));
        assert!(redacted.contains("mysql://root:[REDACTED]@127.0.0.1:3306/app"));
        assert!(!redacted.contains("s3cr3t"));
        assert!(!redacted.contains("mytok123"));
        assert!(!redacted.contains("topsecret"));
    }

    #[test]
    fn parses_enriched_linux_interfaces_endpoints_and_routes() {
        let output = format!(
            "PLATFORM=LINUX\nI\t{}\t{}\t{}\t1500\t1000\t2000\t0\t{}\t10000\t120\t240\t1\t2\nE\t{}\t{}\t{}\t{}\t{}\t12\t34\nT\t{}\t{}\t{}\t100\t{}\t{}\t{}\t{}\t{}\n",
            hex("eth0"),
            hex("up"),
            hex("10.0.0.2/24"),
            hex("00:16:3e:11:22:33"),
            hex("tcp"),
            hex("ESTAB"),
            hex("10.0.0.2:22"),
            hex("27.8.49.219:9799"),
            hex("users:((\"sshd\",pid=1069,fd=4))"),
            hex("10.0.0.0/24"),
            hex(""),
            hex("eth0"),
            hex("kernel"),
            hex("main"),
            hex("link"),
            hex("10.0.0.2"),
            hex("unicast"),
        );

        let snapshot = parse_linux_network_output(&output, 1234)
            .expect("enriched network fixture should parse");
        let iface = &snapshot.interfaces[0];
        assert_eq!(iface.mac_address.as_deref(), Some("00:16:3e:11:22:33"));
        assert_eq!(iface.speed_mbps, Some(10000));
        assert_eq!(iface.rx_packets, Some(120));
        assert_eq!(iface.tx_packets, Some(240));
        assert_eq!(iface.rx_errors, Some(1));
        assert_eq!(iface.tx_errors, Some(2));

        let endpoint = &snapshot.endpoints[0];
        assert_eq!(endpoint.recv_q, Some(12));
        assert_eq!(endpoint.send_q, Some(34));
        assert_eq!(endpoint.remote_address.as_deref(), Some("27.8.49.219"));
        assert_eq!(endpoint.remote_port, Some(9799));

        let route = &snapshot.routes[0];
        assert_eq!(route.table.as_deref(), Some("main"));
        assert_eq!(route.scope.as_deref(), Some("link"));
        assert_eq!(route.source_address.as_deref(), Some("10.0.0.2"));
        assert_eq!(route.route_type.as_deref(), Some("unicast"));
    }

    #[test]
    fn parses_fast_batch_p2_e2_t2_records() {
        let proc_output = "PLATFORM=POSIX\nP2\t26126\t26105\troot\t0.4\t00:12:34\t843571\tSsl\tMon Nov 10 10:00:00 2026\t3600\tjava\t3145728\t48\t/usr/local/jdk1.8.0_251/bin/java\t/opt/kkFileView-4.1.0\tjava --token secret123 -jar /opt/app.jar\n";
        let parsed = parse_posix_process_output(proc_output, 1_700_000_000_000)
            .expect("P2 batch fixture should parse");
        assert_eq!(parsed.processes.len(), 1);
        let process = &parsed.processes[0];
        assert_eq!(process.pid, 26126);
        assert_eq!(process.name, "java");
        assert_eq!(process.user.as_deref(), Some("root"));
        assert_eq!(process.threads, Some(48));
        assert_eq!(
            process.executable_path.as_deref(),
            Some("/usr/local/jdk1.8.0_251/bin/java")
        );
        assert_eq!(
            process.working_directory.as_deref(),
            Some("/opt/kkFileView-4.1.0")
        );
        assert_eq!(
            process.command_line.as_deref(),
            Some("java --token [REDACTED] -jar /opt/app.jar")
        );
        assert!(process.can_terminate);

        let net_output = "PLATFORM=LINUX\nE2\ttcp\tESTAB\t10.0.0.2:22\t27.8.49.219:9799\tusers:((\"sshd\",pid=1069,fd=4))\t0\t64\nT2\tdefault\t10.0.0.1\teth0\t100\tdhcp\tmain\t\t10.0.0.2\tunicast\n";
        let net = parse_linux_network_output(net_output, 1234)
            .expect("E2/T2 batch network fixture should parse");
        assert_eq!(net.endpoints.len(), 1);
        assert_eq!(net.endpoints[0].pid, Some(1069));
        assert_eq!(net.endpoints[0].send_q, Some(64));
        assert_eq!(net.routes.len(), 1);
        assert_eq!(net.routes[0].destination, "default");
        assert_eq!(net.routes[0].source_address.as_deref(), Some("10.0.0.2"));
    }

    #[cfg(unix)]
    #[test]
    fn executes_posix_process_probes_with_populated_metrics_and_order() {
        use super::posix_process_probe;
        use filex_contracts::ProcessSortBy;
        use std::process::Command;

        for sort_by in [ProcessSortBy::Cpu, ProcessSortBy::Memory] {
            let started = std::time::Instant::now();
            let output = Command::new("sh")
                .arg("-c")
                .arg(posix_process_probe(sort_by))
                .output()
                .expect("sh should execute posix process probe");
            assert!(
                output.status.success(),
                "posix process probe should succeed"
            );
            assert!(
                started.elapsed() < std::time::Duration::from_secs(5),
                "batch posix process probe should finish well under timeout"
            );
            let stdout = String::from_utf8_lossy(&output.stdout);
            let parsed = parse_posix_process_output(&stdout, 1_700_000_000_000)
                .expect("live posix probe output should parse");
            assert!(
                !parsed.processes.is_empty(),
                "live posix probe should return at least one process"
            );
            assert!(
                parsed
                    .processes
                    .iter()
                    .any(|entry| entry.parent_pid.is_some()
                        && entry.user.is_some()
                        && entry.cpu_percent.is_some()
                        && entry.memory_bytes.is_some()
                        && entry.virtual_memory_bytes.is_some()
                        && entry.command_line.is_some()
                        && entry.state.is_some()
                        && entry.can_terminate),
                "live posix probe should populate ppid, user, cpu, memory, vsz, command_line, state, and termination marker"
            );
            if sort_by == ProcessSortBy::Memory {
                let memories = parsed
                    .processes
                    .iter()
                    .filter_map(|entry| entry.memory_bytes)
                    .collect::<Vec<_>>();
                assert!(
                    memories.windows(2).all(|pair| pair[0] >= pair[1]),
                    "memory probe should return processes in descending memory order"
                );
            }
        }
    }

    #[test]
    fn parses_du_directory_usage_nul_and_newline_payloads() {
        let nul_payload = b"NUL\x00/srv/app\x004.2M\t/srv/app\x001.8M\t/srv/app/dist\x0012K\t/srv/app/README.md\x0099K\t/srv/app/dist/bundle.js\x00";
        let usage = super::parse_remote_directory_usage_output(nul_payload, Some(0))
            .expect("NUL du payload should parse");
        assert_eq!(usage.path, "/srv/app");
        assert_eq!(usage.total_size_label, "4.2M");
        assert_eq!(
            usage.entry_size_labels.get("dist").map(String::as_str),
            Some("1.8M")
        );
        assert_eq!(
            usage.entry_size_labels.get("README.md").map(String::as_str),
            Some("12K")
        );
        assert!(!usage.entry_size_labels.contains_key("dist/bundle.js"));
        assert!(!usage.partial);

        let nl_payload = b"NL\n/var/log/\n512M\t/var/log/\n128M\t/var/log/nginx\n";
        let partial_usage = super::parse_remote_directory_usage_output(nl_payload, Some(1))
            .expect("newline du payload should parse partial status");
        assert_eq!(partial_usage.path, "/var/log");
        assert_eq!(partial_usage.total_size_label, "512M");
        assert_eq!(
            partial_usage
                .entry_size_labels
                .get("nginx")
                .map(String::as_str),
            Some("128M")
        );
        assert!(partial_usage.partial);
    }

    #[test]
    fn copy_and_checksum_futures_stay_compact_for_windows_stack_budget() {
        fn future_size<A, F: std::future::Future>(_: impl FnOnce(A) -> F) -> usize {
            std::mem::size_of::<F>()
        }

        let copy_stream_size = future_size(
            |(reader, writer, token): (
                &mut tokio::io::Empty,
                &mut tokio::io::Sink,
                &tokio_util::sync::CancellationToken,
            )| super::copy_stream_cancellable(reader, writer, token),
        );
        let hash_reader_size = future_size(
            |(reader, token): (&mut tokio::io::Empty, &tokio_util::sync::CancellationToken)| {
                super::hash_reader(reader, token)
            },
        );
        let copy_remote_size = future_size(
            |(runtime, control): (&super::SessionRuntime, &super::CopyOperationControl)| {
                runtime.copy_remote_entry("session", "/src", "/dst", "name", false, None, control)
            },
        );
        let checksum_size = future_size(|runtime: &super::SessionRuntime| {
            runtime.compare_file_checksums("op", "session", "/local", "/remote")
        });

        assert!(
            copy_stream_size <= 4 * 1024,
            "copy_stream_cancellable future too large: {copy_stream_size} bytes"
        );
        assert!(
            hash_reader_size <= 4 * 1024,
            "hash_reader future too large: {hash_reader_size} bytes"
        );
        assert!(
            copy_remote_size <= 16 * 1024,
            "copy_remote_entry future too large: {copy_remote_size} bytes"
        );
        assert!(
            checksum_size <= 16 * 1024,
            "compare_file_checksums future too large: {checksum_size} bytes"
        );
    }

    #[test]
    fn http_connect_parser_accepts_valid_targets_and_rejects_non_connect_methods() {
        assert_eq!(
            super::parse_http_connect_target(
                "CONNECT api.example.com:443 HTTP/1.1\r\nHost: api.example.com:443\r\n\r\n"
            ),
            Ok(("api.example.com".to_owned(), 443))
        );
        assert_eq!(
            super::parse_http_connect_target("CONNECT [::1]:8443 HTTP/1.1\r\n\r\n"),
            Ok(("::1".to_owned(), 8443))
        );
        assert_eq!(
            super::parse_http_connect_target("GET http://example.com/ HTTP/1.1\r\n\r\n"),
            Err(("405 Method Not Allowed", "TUNNEL_HTTP_CONNECT_REJECTED"))
        );
        assert_eq!(
            super::parse_http_connect_target("CONNECT example.com:0 HTTP/1.1\r\n\r\n"),
            Err(("400 Bad Request", "TUNNEL_TARGET_INVALID"))
        );
    }

    #[test]
    fn terminal_prompt_state_guards_periodic_idle_input_safely() {
        let mut state = super::TerminalPromptState::default();
        assert!(!state.is_at_shell_prompt());

        // Standard Bash prompt with OSC title and ANSI colors
        state.observe_output(b"\x1b]0;root@app:~\x07\x1b[32m[root@app ~]#\x1b[0m ");
        assert!(state.is_at_shell_prompt());

        // Running a foreground command leaves no prompt on the current line
        state.observe_output(b"sleep 600\r\n");
        assert!(!state.is_at_shell_prompt());

        // Password prompt or confirmation must never trigger idle Enter
        state.observe_output(b"[sudo] password for ops: ");
        assert!(!state.is_at_shell_prompt());
        state.observe_output(b"\r\nProceed? [y/N] ");
        assert!(!state.is_at_shell_prompt());
        state.observe_output(b"\r\n--More--");
        assert!(!state.is_at_shell_prompt());
        state.observe_output(b"\r\n> ");
        assert!(!state.is_at_shell_prompt());

        // Entering alternate screen (vim/top/less), even split across chunks, blocks idle input
        state.observe_output(b"\r\n[root@app ~]# ");
        assert!(state.is_at_shell_prompt());
        state.observe_output(b"\x1b[?10");
        state.observe_output(b"49h[root@app ~]# ");
        assert!(!state.is_at_shell_prompt());

        // Leaving alternate screen and returning to prompt re-enables idle keepalive
        state.observe_output(b"\x1b[?1049l\r\n[cudp@app /opt]$ ");
        assert!(state.is_at_shell_prompt());
    }

    #[test]
    fn tracks_unsubmitted_terminal_input_across_control_keys() {
        assert!(!super::update_unsubmitted_input(false, b"\r"));
        assert!(super::update_unsubmitted_input(false, b"rm -rf /tmp/foo"));
        assert!(!super::update_unsubmitted_input(true, b"\r"));
        assert!(!super::update_unsubmitted_input(true, b"\x03"));
        assert!(!super::update_unsubmitted_input(true, b"\x15"));
        assert!(super::update_unsubmitted_input(false, b"ls\rpartial"));
        assert!(!super::update_unsubmitted_input(false, b"ls\r"));
    }
}
