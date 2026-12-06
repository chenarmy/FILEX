import { defineStore } from 'pinia';
import { ref } from 'vue';
import {
  connectRemoteDesktop,
  createRemoteDesktopProfile,
  deleteRemoteDesktopProfile,
  disconnectRemoteDesktop,
  listRemoteDesktopProfiles,
  probeRemoteDesktop,
  sendRemoteDesktopInput,
  subscribeRemoteDesktopEvents,
  updateRemoteDesktopProfile,
} from '@/api/domain/remoteDesktopApi';
import type {
  CreateRemoteDesktopProfileInput,
  RemoteDesktopClipboardEvent,
  RemoteDesktopClosedEvent,
  RemoteDesktopConnectInput,
  RemoteDesktopFrameEvent,
  RemoteDesktopInputEvent,
  RemoteDesktopProbeResult,
  RemoteDesktopProfile,
  RemoteDesktopScaleMode,
  SessionSummary,
  UpdateRemoteDesktopProfileInput,
} from '@/types/contracts';

type FrameListener = (event: RemoteDesktopFrameEvent) => void;

export const useRemoteDesktopStore = defineStore('remoteDesktop', () => {
  const profiles = ref<RemoteDesktopProfile[]>([]);
  const loading = ref(false);
  const lastError = ref<string | null>(null);
  const scaleModeBySession = ref<Record<string, RemoteDesktopScaleMode>>({});
  const desktopTitleBySession = ref<Record<string, string>>({});
  const desktopSizeBySession = ref<Record<string, { width: number; height: number }>>({});
  const closedReasonBySession = ref<Record<string, string | null>>({});

  let unlisten: (() => void) | null = null;
  const frameListeners = new Map<string, Set<FrameListener>>();

  async function ensureEventSubscription(): Promise<void> {
    if (unlisten) return;
    unlisten = await subscribeRemoteDesktopEvents({
      onFrame: (event: RemoteDesktopFrameEvent) => {
        desktopSizeBySession.value[event.sessionId] = {
          width: event.desktopWidth,
          height: event.desktopHeight,
        };
        if (event.desktopName) {
          desktopTitleBySession.value[event.sessionId] = event.desktopName;
        }
        const listeners = frameListeners.get(event.sessionId);
        if (listeners) {
          for (const listener of listeners) {
            listener(event);
          }
        }
      },
      onClipboard: (event: RemoteDesktopClipboardEvent) => {
        if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
          void navigator.clipboard.writeText(event.text).catch(() => {});
        }
      },
      onClosed: (event: RemoteDesktopClosedEvent) => {
        closedReasonBySession.value[event.sessionId] = event.reason ?? 'disconnected';
      },
    });
  }

  function onFrame(sessionId: string, listener: FrameListener): () => void {
    let set = frameListeners.get(sessionId);
    if (!set) {
      set = new Set();
      frameListeners.set(sessionId, set);
    }
    set.add(listener);
    return () => {
      set?.delete(listener);
      if (set && set.size === 0) {
        frameListeners.delete(sessionId);
      }
    };
  }

  async function loadProfiles(): Promise<void> {
    loading.value = true;
    lastError.value = null;
    try {
      const result = await listRemoteDesktopProfiles();
      if (result.ok) {
        profiles.value = result.data;
      } else {
        lastError.value = result.error.messageKey;
      }
    } finally {
      loading.value = false;
    }
  }

  async function createProfile(input: CreateRemoteDesktopProfileInput): Promise<RemoteDesktopProfile | null> {
    loading.value = true;
    lastError.value = null;
    try {
      const result = await createRemoteDesktopProfile(input);
      if (result.ok) {
        profiles.value = [...profiles.value, result.data];
        return result.data;
      }
      lastError.value = result.error.messageKey;
      return null;
    } finally {
      loading.value = false;
    }
  }

  async function updateProfile(
    id: string,
    input: UpdateRemoteDesktopProfileInput,
  ): Promise<RemoteDesktopProfile | null> {
    loading.value = true;
    lastError.value = null;
    try {
      const result = await updateRemoteDesktopProfile(id, input);
      if (result.ok) {
        profiles.value = profiles.value.map((item) => (item.id === id ? result.data : item));
        return result.data;
      }
      lastError.value = result.error.messageKey;
      return null;
    } finally {
      loading.value = false;
    }
  }

  async function removeProfile(id: string): Promise<boolean> {
    loading.value = true;
    lastError.value = null;
    try {
      const result = await deleteRemoteDesktopProfile(id);
      if (result.ok) {
        profiles.value = profiles.value.filter((item) => item.id !== id);
        return true;
      }
      lastError.value = result.error.messageKey;
      return false;
    } finally {
      loading.value = false;
    }
  }

  async function probe(profileId: string, sshSessionId?: string | null): Promise<RemoteDesktopProbeResult | null> {
    loading.value = true;
    lastError.value = null;
    try {
      const result = await probeRemoteDesktop(profileId, sshSessionId);
      if (result.ok) return result.data;
      lastError.value = result.error.messageKey;
      return null;
    } finally {
      loading.value = false;
    }
  }

  async function connect(
    input: RemoteDesktopConnectInput,
    password?: string | null,
  ): Promise<SessionSummary | null> {
    loading.value = true;
    lastError.value = null;
    try {
      await ensureEventSubscription();
      const result = await connectRemoteDesktop(input, password);
      if (result.ok) {
        delete closedReasonBySession.value[result.data.id];
        return result.data;
      }
      lastError.value = result.error.messageKey;
      return null;
    } finally {
      loading.value = false;
    }
  }

  async function sendInput(sessionId: string, event: RemoteDesktopInputEvent): Promise<void> {
    await sendRemoteDesktopInput(sessionId, event);
  }

  async function disconnect(sessionId: string): Promise<void> {
    await disconnectRemoteDesktop(sessionId);
    delete scaleModeBySession.value[sessionId];
    delete desktopTitleBySession.value[sessionId];
    delete desktopSizeBySession.value[sessionId];
    delete closedReasonBySession.value[sessionId];
    frameListeners.delete(sessionId);
  }

  function setScaleMode(sessionId: string, mode: RemoteDesktopScaleMode): void {
    scaleModeBySession.value[sessionId] = mode;
  }

  return {
    profiles,
    loading,
    lastError,
    scaleModeBySession,
    desktopTitleBySession,
    desktopSizeBySession,
    closedReasonBySession,
    ensureEventSubscription,
    onFrame,
    loadProfiles,
    createProfile,
    updateProfile,
    removeProfile,
    probe,
    connect,
    sendInput,
    disconnect,
    setScaleMode,
  };
});
