import { defineStore } from 'pinia';
import { ref } from 'vue';
import {
  connectFtpProfile,
  connectSerialProfile,
  connectTelnetProfile,
  createFtpDirectory,
  createFtpProfile,
  createSerialProfile,
  createTelnetProfile,
  deleteFtpEntry,
  deleteFtpProfile,
  deleteSerialProfile,
  deleteTelnetProfile,
  disconnectFtpSession,
  disconnectSerialSession,
  disconnectTelnetSession,
  downloadFtpFile,
  listFtpDirectory,
  listFtpProfiles,
  listSerialPorts,
  listSerialProfiles,
  listTelnetProfiles,
  probeFtpProfile,
  renameFtpEntry,
  updateFtpProfile,
  updateSerialProfile,
  updateTelnetProfile,
  uploadFtpFile,
  writeSerialInput,
  writeTelnetInput,
  resizeTelnet,
} from '@/api/domain/protocolsApi';
import type {
  CreateFtpProfileInput,
  CreateSerialProfileInput,
  CreateTelnetProfileInput,
  FtpProbeResult,
  FtpProfile,
  RemoteFileEntry,
  SerialPortInfo,
  SerialProfile,
  SessionSummary,
  TelnetProfile,
  UpdateFtpProfileInput,
  UpdateSerialProfileInput,
  UpdateTelnetProfileInput,
} from '@/types/contracts';

export const useProtocolsStore = defineStore('protocols', () => {
  const ftpProfiles = ref<FtpProfile[]>([]);
  const telnetProfiles = ref<TelnetProfile[]>([]);
  const serialProfiles = ref<SerialProfile[]>([]);
  const serialPorts = ref<SerialPortInfo[]>([]);
  const ftpEntriesBySession = ref<Record<string, RemoteFileEntry[]>>({});
  const ftpPathBySession = ref<Record<string, string>>({});
  const loading = ref(false);
  const lastError = ref<string | null>(null);

  async function loadAll(): Promise<void> {
    loading.value = true;
    lastError.value = null;
    try {
      const [ftpRes, telnetRes, serialRes, portsRes] = await Promise.all([
        listFtpProfiles(),
        listTelnetProfiles(),
        listSerialProfiles(),
        listSerialPorts(),
      ]);
      if (ftpRes.ok) ftpProfiles.value = ftpRes.data;
      if (telnetRes.ok) telnetProfiles.value = telnetRes.data;
      if (serialRes.ok) serialProfiles.value = serialRes.data;
      if (portsRes.ok) serialPorts.value = portsRes.data;
    } finally {
      loading.value = false;
    }
  }

  async function refreshSerialPorts(): Promise<void> {
    const res = await listSerialPorts();
    if (res.ok) serialPorts.value = res.data;
  }

  // FTP / FTPS
  async function saveFtpProfile(input: CreateFtpProfileInput | UpdateFtpProfileInput, id?: string): Promise<FtpProfile | null> {
    lastError.value = null;
    const res = id
      ? await updateFtpProfile(id, input as UpdateFtpProfileInput)
      : await createFtpProfile(input);
    if (res.ok) {
      ftpProfiles.value = id
        ? ftpProfiles.value.map((p) => (p.id === id ? res.data : p))
        : [...ftpProfiles.value, res.data];
      return res.data;
    }
    lastError.value = res.error.messageKey;
    return null;
  }

  async function removeFtpProfile(id: string): Promise<boolean> {
    const res = await deleteFtpProfile(id);
    if (res.ok) {
      ftpProfiles.value = ftpProfiles.value.filter((p) => p.id !== id);
      return true;
    }
    lastError.value = res.error.messageKey;
    return false;
  }

  async function probeFtp(profileId: string): Promise<FtpProbeResult | null> {
    lastError.value = null;
    const res = await probeFtpProfile(profileId);
    if (res.ok) return res.data;
    lastError.value = res.error.messageKey;
    return null;
  }

  async function connectFtp(params: Parameters<typeof connectFtpProfile>[0]): Promise<SessionSummary | null> {
    lastError.value = null;
    const res = await connectFtpProfile(params);
    if (res.ok) {
      ftpPathBySession.value[res.data.id] = '/';
      await loadFtpDir(res.data.id, '/');
      return res.data;
    }
    lastError.value = res.error.messageKey;
    return null;
  }

  async function loadFtpDir(sessionId: string, path: string): Promise<boolean> {
    lastError.value = null;
    const res = await listFtpDirectory(sessionId, path);
    if (res.ok) {
      ftpPathBySession.value[sessionId] = path;
      ftpEntriesBySession.value[sessionId] = res.data;
      return true;
    }
    lastError.value = res.error.messageKey;
    return false;
  }

  async function mkdirFtp(sessionId: string, path: string): Promise<boolean> {
    const res = await createFtpDirectory(sessionId, path);
    if (!res.ok) {
      lastError.value = res.error.messageKey;
      return false;
    }
    return true;
  }

  async function removeFtpEntry(sessionId: string, path: string, isDirectory: boolean): Promise<boolean> {
    const res = await deleteFtpEntry(sessionId, path, isDirectory);
    if (!res.ok) {
      lastError.value = res.error.messageKey;
      return false;
    }
    return true;
  }

  async function moveFtpEntry(sessionId: string, from: string, to: string): Promise<boolean> {
    const res = await renameFtpEntry(sessionId, from, to);
    if (!res.ok) {
      lastError.value = res.error.messageKey;
      return false;
    }
    return true;
  }

  async function downloadFtp(sessionId: string, remotePath: string, localPath: string): Promise<boolean> {
    const res = await downloadFtpFile(sessionId, remotePath, localPath);
    if (!res.ok) {
      lastError.value = res.error.messageKey;
      return false;
    }
    return true;
  }

  async function uploadFtp(sessionId: string, localPath: string, remotePath: string): Promise<boolean> {
    const res = await uploadFtpFile(sessionId, localPath, remotePath);
    if (!res.ok) {
      lastError.value = res.error.messageKey;
      return false;
    }
    return true;
  }

  async function disconnectFtp(sessionId: string): Promise<void> {
    await disconnectFtpSession(sessionId);
    delete ftpEntriesBySession.value[sessionId];
    delete ftpPathBySession.value[sessionId];
  }

  // Telnet
  async function saveTelnetProfile(input: CreateTelnetProfileInput | UpdateTelnetProfileInput, id?: string): Promise<TelnetProfile | null> {
    lastError.value = null;
    const res = id
      ? await updateTelnetProfile(id, input as UpdateTelnetProfileInput)
      : await createTelnetProfile(input);
    if (res.ok) {
      telnetProfiles.value = id
        ? telnetProfiles.value.map((p) => (p.id === id ? res.data : p))
        : [...telnetProfiles.value, res.data];
      return res.data;
    }
    lastError.value = res.error.messageKey;
    return null;
  }

  async function removeTelnetProfile(id: string): Promise<boolean> {
    const res = await deleteTelnetProfile(id);
    if (res.ok) {
      telnetProfiles.value = telnetProfiles.value.filter((p) => p.id !== id);
      return true;
    }
    lastError.value = res.error.messageKey;
    return false;
  }

  async function connectTelnet(profileId: string): Promise<SessionSummary | null> {
    lastError.value = null;
    const res = await connectTelnetProfile(profileId);
    if (res.ok) return res.data;
    lastError.value = res.error.messageKey;
    return null;
  }

  async function sendTelnet(sessionId: string, data: number[]): Promise<void> {
    await writeTelnetInput(sessionId, data);
  }

  async function syncTelnetSize(sessionId: string, columns: number, rows: number): Promise<void> {
    await resizeTelnet(sessionId, columns, rows);
  }

  async function disconnectTelnet(sessionId: string): Promise<void> {
    await disconnectTelnetSession(sessionId);
  }

  // Serial
  async function saveSerialProfile(input: CreateSerialProfileInput | UpdateSerialProfileInput, id?: string): Promise<SerialProfile | null> {
    lastError.value = null;
    const res = id
      ? await updateSerialProfile(id, input as UpdateSerialProfileInput)
      : await createSerialProfile(input);
    if (res.ok) {
      serialProfiles.value = id
        ? serialProfiles.value.map((p) => (p.id === id ? res.data : p))
        : [...serialProfiles.value, res.data];
      return res.data;
    }
    lastError.value = res.error.messageKey;
    return null;
  }

  async function removeSerialProfile(id: string): Promise<boolean> {
    const res = await deleteSerialProfile(id);
    if (res.ok) {
      serialProfiles.value = serialProfiles.value.filter((p) => p.id !== id);
      return true;
    }
    lastError.value = res.error.messageKey;
    return false;
  }

  async function connectSerial(profileId: string): Promise<SessionSummary | null> {
    lastError.value = null;
    const res = await connectSerialProfile(profileId);
    if (res.ok) return res.data;
    lastError.value = res.error.messageKey;
    return null;
  }

  async function sendSerial(sessionId: string, data: number[]): Promise<void> {
    await writeSerialInput(sessionId, data);
  }

  async function disconnectSerial(sessionId: string): Promise<void> {
    await disconnectSerialSession(sessionId);
  }

  return {
    ftpProfiles,
    telnetProfiles,
    serialProfiles,
    serialPorts,
    ftpEntriesBySession,
    ftpPathBySession,
    loading,
    lastError,
    loadAll,
    refreshSerialPorts,
    saveFtpProfile,
    removeFtpProfile,
    probeFtp,
    connectFtp,
    loadFtpDir,
    mkdirFtp,
    removeFtpEntry,
    moveFtpEntry,
    downloadFtp,
    uploadFtp,
    disconnectFtp,
    saveTelnetProfile,
    removeTelnetProfile,
    connectTelnet,
    sendTelnet,
    syncTelnetSize,
    disconnectTelnet,
    saveSerialProfile,
    removeSerialProfile,
    connectSerial,
    sendSerial,
    disconnectSerial,
  };
});
