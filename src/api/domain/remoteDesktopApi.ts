import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { failure, isTauriRuntime, normalizeUnknownError, success } from '@/api/common';
import type {
  CreateRemoteDesktopProfileInput,
  OperationResult,
  RemoteDesktopClipboardEvent,
  RemoteDesktopClosedEvent,
  RemoteDesktopConnectInput,
  RemoteDesktopFrameEvent,
  RemoteDesktopInputEvent,
  RemoteDesktopProbeResult,
  RemoteDesktopProfile,
  SessionSummary,
  UpdateRemoteDesktopProfileInput,
} from '@/types/contracts';

function desktopOnly<T>(): OperationResult<T> {
  return failure({
    code: 'REMOTE_DESKTOP_ONLY',
    messageKey: 'errors.sshDesktopOnly',
    retryable: false,
    remoteState: 'not_applicable',
  });
}

export async function listRemoteDesktopProfiles(): Promise<OperationResult<RemoteDesktopProfile[]>> {
  if (!isTauriRuntime()) return success([]);
  try {
    return await invoke<OperationResult<RemoteDesktopProfile[]>>('list_remote_desktop_profiles');
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'REMOTE_DESKTOP_LIST_FAILED'));
  }
}

export async function createRemoteDesktopProfile(
  input: CreateRemoteDesktopProfileInput,
): Promise<OperationResult<RemoteDesktopProfile>> {
  if (!isTauriRuntime()) return desktopOnly();
  try {
    return await invoke<OperationResult<RemoteDesktopProfile>>('create_remote_desktop_profile', { input });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'REMOTE_DESKTOP_CREATE_FAILED'));
  }
}

export async function updateRemoteDesktopProfile(
  id: string,
  input: UpdateRemoteDesktopProfileInput,
): Promise<OperationResult<RemoteDesktopProfile>> {
  if (!isTauriRuntime()) return desktopOnly();
  try {
    return await invoke<OperationResult<RemoteDesktopProfile>>('update_remote_desktop_profile', { id, input });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'REMOTE_DESKTOP_UPDATE_FAILED'));
  }
}

export async function deleteRemoteDesktopProfile(id: string): Promise<OperationResult<void>> {
  if (!isTauriRuntime()) return desktopOnly();
  try {
    return await invoke<OperationResult<void>>('delete_remote_desktop_profile', { id });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'REMOTE_DESKTOP_DELETE_FAILED'));
  }
}

export async function probeRemoteDesktop(
  profileId: string,
  sshSessionId?: string | null,
): Promise<OperationResult<RemoteDesktopProbeResult>> {
  if (!isTauriRuntime()) return desktopOnly();
  try {
    return await invoke<OperationResult<RemoteDesktopProbeResult>>('probe_remote_desktop', {
      profileId,
      sshSessionId: sshSessionId ?? null,
    });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'REMOTE_DESKTOP_PROBE_FAILED'));
  }
}

export async function connectRemoteDesktop(
  input: RemoteDesktopConnectInput,
  password?: string | null,
): Promise<OperationResult<SessionSummary>> {
  if (!isTauriRuntime()) return desktopOnly();
  try {
    return await invoke<OperationResult<SessionSummary>>('connect_remote_desktop', {
      input,
      password: password ?? null,
    });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'REMOTE_DESKTOP_CONNECT_FAILED'));
  }
}

export async function sendRemoteDesktopInput(
  sessionId: string,
  event: RemoteDesktopInputEvent,
): Promise<OperationResult<void>> {
  if (!isTauriRuntime()) return desktopOnly();
  try {
    return await invoke<OperationResult<void>>('send_remote_desktop_input', { sessionId, event });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'REMOTE_DESKTOP_INPUT_FAILED'));
  }
}

export async function disconnectRemoteDesktop(sessionId: string): Promise<OperationResult<void>> {
  if (!isTauriRuntime()) return success(undefined);
  try {
    return await invoke<OperationResult<void>>('disconnect_remote_desktop', { sessionId });
  } catch (error: unknown) {
    return failure(normalizeUnknownError(error, 'REMOTE_DESKTOP_DISCONNECT_FAILED'));
  }
}

export async function subscribeRemoteDesktopEvents(handlers: {
  onFrame: (event: RemoteDesktopFrameEvent) => void;
  onClipboard: (event: RemoteDesktopClipboardEvent) => void;
  onClosed: (event: RemoteDesktopClosedEvent) => void;
}): Promise<UnlistenFn> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  const unlistenFrame = await listen<RemoteDesktopFrameEvent>('remote-desktop-frame', (ev) => {
    handlers.onFrame(ev.payload);
  });
  const unlistenClipboard = await listen<RemoteDesktopClipboardEvent>('remote-desktop-clipboard', (ev) => {
    handlers.onClipboard(ev.payload);
  });
  const unlistenClosed = await listen<RemoteDesktopClosedEvent>('remote-desktop-closed', (ev) => {
    handlers.onClosed(ev.payload);
  });
  return () => {
    unlistenFrame();
    unlistenClipboard();
    unlistenClosed();
  };
}
