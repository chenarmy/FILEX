import { invoke } from '@tauri-apps/api/core';
import { failure, isTauriRuntime, normalizeUnknownError, success } from '@/api/common';
import type {
  CreateFtpProfileInput,
  CreateSerialProfileInput,
  CreateTelnetProfileInput,
  FtpProbeResult,
  FtpProfile,
  OperationResult,
  RemoteFileEntry,
  SerialPortInfo,
  SerialProfile,
  SessionSummary,
  TelnetProfile,
  UpdateFtpProfileInput,
  UpdateSerialProfileInput,
  UpdateTelnetProfileInput,
} from '@/types/contracts';

function desktopOnly<T>(): OperationResult<T> {
  return failure({
    code: 'PROTOCOL_DESKTOP_ONLY',
    messageKey: 'errors.sshDesktopOnly',
    retryable: false,
    remoteState: 'not_applicable',
  });
}

// ── FTP / FTPS ──────────────────────────────────────────────────────────────

export async function listFtpProfiles(): Promise<OperationResult<FtpProfile[]>> {
  if (!isTauriRuntime()) return success([]);
  try {
    return await invoke<OperationResult<FtpProfile[]>>('list_ftp_profiles');
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'FTP_LIST_FAILED'));
  }
}

export async function createFtpProfile(input: CreateFtpProfileInput): Promise<OperationResult<FtpProfile>> {
  if (!isTauriRuntime()) return desktopOnly();
  try {
    return await invoke<OperationResult<FtpProfile>>('create_ftp_profile', { input });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'FTP_CREATE_FAILED'));
  }
}

export async function updateFtpProfile(id: string, input: UpdateFtpProfileInput): Promise<OperationResult<FtpProfile>> {
  if (!isTauriRuntime()) return desktopOnly();
  try {
    return await invoke<OperationResult<FtpProfile>>('update_ftp_profile', { id, input });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'FTP_UPDATE_FAILED'));
  }
}

export async function deleteFtpProfile(id: string): Promise<OperationResult<void>> {
  if (!isTauriRuntime()) return desktopOnly();
  try {
    return await invoke<OperationResult<void>>('delete_ftp_profile', { id });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'FTP_DELETE_FAILED'));
  }
}

export async function probeFtpProfile(profileId: string): Promise<OperationResult<FtpProbeResult>> {
  if (!isTauriRuntime()) return desktopOnly();
  try {
    return await invoke<OperationResult<FtpProbeResult>>('probe_ftp_profile', { profileId });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'FTP_PROBE_FAILED'));
  }
}

export async function connectFtpProfile(params: {
  profileId: string;
  password?: string | null;
  savePassword: boolean;
  acceptTrust: boolean;
  allowInsecurePlain: boolean;
  expectedFingerprintSha256?: string | null;
  expectedAlgorithm?: string | null;
  certSubject?: string | null;
  certNotAfter?: string | null;
}): Promise<OperationResult<SessionSummary>> {
  if (!isTauriRuntime()) return desktopOnly();
  try {
    return await invoke<OperationResult<SessionSummary>>('connect_ftp_profile', {
      profileId: params.profileId,
      password: params.password ?? null,
      savePassword: params.savePassword,
      acceptTrust: params.acceptTrust,
      allowInsecurePlain: params.allowInsecurePlain,
      expectedFingerprintSha256: params.expectedFingerprintSha256 ?? null,
      expectedAlgorithm: params.expectedAlgorithm ?? null,
      certSubject: params.certSubject ?? null,
      certNotAfter: params.certNotAfter ?? null,
    });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'FTP_CONNECT_FAILED'));
  }
}

export async function listFtpDirectory(sessionId: string, path: string): Promise<OperationResult<RemoteFileEntry[]>> {
  if (!isTauriRuntime()) return desktopOnly();
  try {
    return await invoke<OperationResult<RemoteFileEntry[]>>('list_ftp_directory', { sessionId, path });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'FTP_DIR_LIST_FAILED'));
  }
}

export async function createFtpDirectory(sessionId: string, path: string): Promise<OperationResult<void>> {
  if (!isTauriRuntime()) return desktopOnly();
  try {
    return await invoke<OperationResult<void>>('create_ftp_directory', { sessionId, path });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'FTP_MKDIR_FAILED'));
  }
}

export async function deleteFtpEntry(sessionId: string, path: string, isDirectory: boolean): Promise<OperationResult<void>> {
  if (!isTauriRuntime()) return desktopOnly();
  try {
    return await invoke<OperationResult<void>>('delete_ftp_entry', { sessionId, path, isDirectory });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'FTP_DELETE_ENTRY_FAILED'));
  }
}

export async function renameFtpEntry(sessionId: string, from: string, to: string): Promise<OperationResult<void>> {
  if (!isTauriRuntime()) return desktopOnly();
  try {
    return await invoke<OperationResult<void>>('rename_ftp_entry', { sessionId, from, to });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'FTP_RENAME_FAILED'));
  }
}

export async function downloadFtpFile(sessionId: string, remotePath: string, localPath: string): Promise<OperationResult<number>> {
  if (!isTauriRuntime()) return desktopOnly();
  try {
    return await invoke<OperationResult<number>>('download_ftp_file', { sessionId, remotePath, localPath });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'FTP_DOWNLOAD_FAILED'));
  }
}

export async function uploadFtpFile(sessionId: string, localPath: string, remotePath: string): Promise<OperationResult<number>> {
  if (!isTauriRuntime()) return desktopOnly();
  try {
    return await invoke<OperationResult<number>>('upload_ftp_file', { sessionId, localPath, remotePath });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'FTP_UPLOAD_FAILED'));
  }
}

export async function disconnectFtpSession(sessionId: string): Promise<OperationResult<void>> {
  if (!isTauriRuntime()) return success(undefined);
  try {
    return await invoke<OperationResult<void>>('disconnect_ftp_session', { sessionId });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'FTP_DISCONNECT_FAILED'));
  }
}

// ── Telnet ──────────────────────────────────────────────────────────────────

export async function listTelnetProfiles(): Promise<OperationResult<TelnetProfile[]>> {
  if (!isTauriRuntime()) return success([]);
  try {
    return await invoke<OperationResult<TelnetProfile[]>>('list_telnet_profiles');
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'TELNET_LIST_FAILED'));
  }
}

export async function createTelnetProfile(input: CreateTelnetProfileInput): Promise<OperationResult<TelnetProfile>> {
  if (!isTauriRuntime()) return desktopOnly();
  try {
    return await invoke<OperationResult<TelnetProfile>>('create_telnet_profile', { input });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'TELNET_CREATE_FAILED'));
  }
}

export async function updateTelnetProfile(id: string, input: UpdateTelnetProfileInput): Promise<OperationResult<TelnetProfile>> {
  if (!isTauriRuntime()) return desktopOnly();
  try {
    return await invoke<OperationResult<TelnetProfile>>('update_telnet_profile', { id, input });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'TELNET_UPDATE_FAILED'));
  }
}

export async function deleteTelnetProfile(id: string): Promise<OperationResult<void>> {
  if (!isTauriRuntime()) return desktopOnly();
  try {
    return await invoke<OperationResult<void>>('delete_telnet_profile', { id });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'TELNET_DELETE_FAILED'));
  }
}

export async function connectTelnetProfile(
  profileId: string,
  columns = 120,
  rows = 32,
): Promise<OperationResult<SessionSummary>> {
  if (!isTauriRuntime()) return desktopOnly();
  try {
    return await invoke<OperationResult<SessionSummary>>('connect_telnet_profile', { profileId, columns, rows });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'TELNET_CONNECT_FAILED'));
  }
}

export async function writeTelnetInput(sessionId: string, data: number[]): Promise<OperationResult<void>> {
  if (!isTauriRuntime()) return desktopOnly();
  try {
    return await invoke<OperationResult<void>>('write_telnet_input', { sessionId, data });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'TELNET_WRITE_FAILED'));
  }
}

export async function resizeTelnet(sessionId: string, columns: number, rows: number): Promise<OperationResult<void>> {
  if (!isTauriRuntime()) return success(undefined);
  try {
    return await invoke<OperationResult<void>>('resize_telnet', { sessionId, columns, rows });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'TELNET_RESIZE_FAILED'));
  }
}

export async function disconnectTelnetSession(sessionId: string): Promise<OperationResult<void>> {
  if (!isTauriRuntime()) return success(undefined);
  try {
    return await invoke<OperationResult<void>>('disconnect_telnet_session', { sessionId });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'TELNET_DISCONNECT_FAILED'));
  }
}

// ── Serial ──────────────────────────────────────────────────────────────────

export async function listSerialPorts(): Promise<OperationResult<SerialPortInfo[]>> {
  if (!isTauriRuntime()) return success([]);
  try {
    return await invoke<OperationResult<SerialPortInfo[]>>('list_serial_ports');
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'SERIAL_PORTS_FAILED'));
  }
}

export async function listSerialProfiles(): Promise<OperationResult<SerialProfile[]>> {
  if (!isTauriRuntime()) return success([]);
  try {
    return await invoke<OperationResult<SerialProfile[]>>('list_serial_profiles');
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'SERIAL_LIST_FAILED'));
  }
}

export async function createSerialProfile(input: CreateSerialProfileInput): Promise<OperationResult<SerialProfile>> {
  if (!isTauriRuntime()) return desktopOnly();
  try {
    return await invoke<OperationResult<SerialProfile>>('create_serial_profile', { input });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'SERIAL_CREATE_FAILED'));
  }
}

export async function updateSerialProfile(id: string, input: UpdateSerialProfileInput): Promise<OperationResult<SerialProfile>> {
  if (!isTauriRuntime()) return desktopOnly();
  try {
    return await invoke<OperationResult<SerialProfile>>('update_serial_profile', { id, input });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'SERIAL_UPDATE_FAILED'));
  }
}

export async function deleteSerialProfile(id: string): Promise<OperationResult<void>> {
  if (!isTauriRuntime()) return desktopOnly();
  try {
    return await invoke<OperationResult<void>>('delete_serial_profile', { id });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'SERIAL_DELETE_FAILED'));
  }
}

export async function connectSerialProfile(profileId: string): Promise<OperationResult<SessionSummary>> {
  if (!isTauriRuntime()) return desktopOnly();
  try {
    return await invoke<OperationResult<SessionSummary>>('connect_serial_profile', { profileId });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'SERIAL_CONNECT_FAILED'));
  }
}

export async function writeSerialInput(sessionId: string, data: number[]): Promise<OperationResult<void>> {
  if (!isTauriRuntime()) return desktopOnly();
  try {
    return await invoke<OperationResult<void>>('write_serial_input', { sessionId, data });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'SERIAL_WRITE_FAILED'));
  }
}

export async function disconnectSerialSession(sessionId: string): Promise<OperationResult<void>> {
  if (!isTauriRuntime()) return success(undefined);
  try {
    return await invoke<OperationResult<void>>('disconnect_serial_session', { sessionId });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'SERIAL_DISCONNECT_FAILED'));
  }
}
