import { ref } from 'vue';
import { defineStore } from 'pinia';
import type { MonitorDetailsView, OpsCategory, TransferDirection } from '@/types/contracts';

export type SettingsSection =
  | 'appearance'
  | 'assistant'
  | 'terminal'
  | 'connections'
  | 'mcp'
  | 'security'
  | 'storage'
  | 'updates'
  | 'shortcuts';

export type KeyProxyLibraryTab = 'keys' | 'proxies';
export type ConnectionFormProtocol = 'ssh' | 'vnc' | 'rdp' | 'ftp' | 'telnet' | 'serial' | 'local';
export type ProtocolConnectKind = 'vnc' | 'rdp' | 'ftp';

export const useUiStore = defineStore('ui', () => {
  const settingsOpen = ref(false);
  const settingsSection = ref<SettingsSection>('appearance');
  const quickConnectOpen = ref(false);
  const quickConnectPrefill = ref<{ host: string; port: number; username?: string } | null>(null);
  const localTerminalDialogOpen = ref(false);
  const protocolConnectTarget = ref<{ kind: ProtocolConnectKind; profileId: string } | null>(null);
  const elevatedAccessSessionId = ref<string | null>(null);
  const keyProxyLibraryOpen = ref(false);
  const keyProxyLibraryTab = ref<KeyProxyLibraryTab>('keys');
  const addProfileOpen = ref(false);
  const editingProfileId = ref<string | null>(null);
  const editingProfileProtocol = ref<ConnectionFormProtocol>('ssh');
  const defaultProfileProtocol = ref<ConnectionFormProtocol>('ssh');
  const defaultProfileGroup = ref<string | null>(null);
  const sshImportOpen = ref(false);
  const transferDialog = ref<{
    direction: TransferDirection;
    remotePath: string;
    localPath?: string;
    profileId?: string;
    destinationProfileId?: string;
    destinationRemotePath?: string;
  } | null>(null);
  const tunnelDialogOpen = ref(false);
  const tunnelDialogRuleId = ref<string | null>(null);
  const assistantOpen = ref(false);
  const overviewOpen = ref(false);
  const commandPaletteOpen = ref(false);
  const commandHistoryOpen = ref(false);
  const monitorDetailsView = ref<MonitorDetailsView | null>(null);
  const dockerDialogOpen = ref(false);
  const opsDialogCategory = ref<OpsCategory | null>(null);
  const assistantTerminalSelection = ref<{ host: string; text: string; truncated: boolean } | null>(null);
  const assistantFocusToken = ref(0);
  const toast = ref<string | null>(null);
  const toastTone = ref<'success' | 'error'>('success');
  const confirmation = ref<{
    title: string;
    message: string;
    confirmLabel: string;
    danger: boolean;
  } | null>(null);
  let toastTimer: number | null = null;
  let confirmationResolver: ((accepted: boolean) => void) | null = null;

  function notify(message: string, tone: 'success' | 'error' = 'success'): void {
    toast.value = message;
    toastTone.value = tone;
    if (toastTimer !== null) window.clearTimeout(toastTimer);
    toastTimer = window.setTimeout(() => {
      toast.value = null;
      toastTone.value = 'success';
      toastTimer = null;
    }, 3200);
  }

  function openSettings(section: SettingsSection = 'appearance'): void {
    settingsSection.value = section;
    settingsOpen.value = true;
  }

  function openCommandPalette(): void {
    commandPaletteOpen.value = true;
  }

  function closeCommandPalette(): void {
    commandPaletteOpen.value = false;
  }

  function openCommandHistory(): void {
    commandHistoryOpen.value = true;
  }

  function closeCommandHistory(): void {
    commandHistoryOpen.value = false;
  }

  function toggleCommandHistory(): void {
    commandHistoryOpen.value = !commandHistoryOpen.value;
  }

  function openMonitorDetails(view: MonitorDetailsView = 'overview'): void {
    monitorDetailsView.value = view;
  }

  function closeMonitorDetails(): void {
    monitorDetailsView.value = null;
  }

  function openDockerDialog(): void {
    dockerDialogOpen.value = true;
  }

  function closeDockerDialog(): void {
    dockerDialogOpen.value = false;
  }

  function openOpsDialog(category: OpsCategory = 'ports'): void {
    opsDialogCategory.value = category;
  }

  function closeOpsDialog(): void {
    opsDialogCategory.value = null;
  }

  function closeSettings(): void {
    settingsOpen.value = false;
  }

  function openQuickConnect(): void {
    quickConnectPrefill.value = null;
    quickConnectOpen.value = true;
  }

  function openQuickConnectWithPrefill(prefill: {
    host: string;
    port: number;
    username?: string;
  }): void {
    quickConnectPrefill.value = prefill;
    quickConnectOpen.value = true;
  }

  function closeQuickConnect(): void {
    quickConnectOpen.value = false;
    quickConnectPrefill.value = null;
  }

  function openLocalTerminalDialog(): void {
    localTerminalDialogOpen.value = true;
  }

  function closeLocalTerminalDialog(): void {
    localTerminalDialogOpen.value = false;
  }

  function openProtocolConnect(kind: ProtocolConnectKind, profileId: string): void {
    protocolConnectTarget.value = { kind, profileId };
  }

  function closeProtocolConnect(): void {
    protocolConnectTarget.value = null;
  }

  function openKeyProxyLibrary(tab: KeyProxyLibraryTab = 'keys'): void {
    keyProxyLibraryTab.value = tab;
    keyProxyLibraryOpen.value = true;
  }

  function closeKeyProxyLibrary(): void {
    keyProxyLibraryOpen.value = false;
  }

  function openOverview(): void {
    overviewOpen.value = true;
  }

  function closeOverview(): void {
    overviewOpen.value = false;
  }

  function openAddProfile(defaultGroup?: string, protocol: ConnectionFormProtocol = 'ssh'): void {
    editingProfileId.value = null;
    editingProfileProtocol.value = protocol;
    defaultProfileProtocol.value = protocol;
    defaultProfileGroup.value = defaultGroup ?? null;
    addProfileOpen.value = true;
  }

  function openEditProfile(id: string, protocol: ConnectionFormProtocol = 'ssh'): void {
    editingProfileId.value = id;
    editingProfileProtocol.value = protocol;
    defaultProfileProtocol.value = protocol;
    defaultProfileGroup.value = null;
    addProfileOpen.value = true;
  }

  function closeAddProfile(): void {
    addProfileOpen.value = false;
    editingProfileId.value = null;
    editingProfileProtocol.value = 'ssh';
    defaultProfileProtocol.value = 'ssh';
    defaultProfileGroup.value = null;
  }

  function openSshImport(): void {
    sshImportOpen.value = true;
  }

  function closeSshImport(): void {
    sshImportOpen.value = false;
  }

  function openTransfer(
    direction: TransferDirection,
    remotePath: string,
    localPath?: string,
    profileId?: string,
    destinationProfileId?: string,
    destinationRemotePath?: string,
  ): void {
    transferDialog.value = {
      direction,
      remotePath,
      ...(localPath === undefined ? {} : { localPath }),
      ...(profileId === undefined ? {} : { profileId }),
      ...(destinationProfileId === undefined ? {} : { destinationProfileId }),
      ...(destinationRemotePath === undefined ? {} : { destinationRemotePath }),
    };
  }

  function closeTransfer(): void {
    transferDialog.value = null;
  }

  function openTunnel(ruleId?: string): void {
    tunnelDialogRuleId.value = ruleId ?? null;
    tunnelDialogOpen.value = true;
  }

  function openElevatedAccessDialog(sessionId: string): void {
    elevatedAccessSessionId.value = sessionId;
  }

  function closeElevatedAccessDialog(): void {
    elevatedAccessSessionId.value = null;
  }

  function closeTunnel(): void {
    tunnelDialogOpen.value = false;
    tunnelDialogRuleId.value = null;
  }

  function confirm(options: { title: string; message: string; confirmLabel: string; danger?: boolean }): Promise<boolean> {
    if (confirmationResolver) confirmationResolver(false);
    confirmation.value = { ...options, danger: options.danger === true };
    return new Promise<boolean>((resolve) => {
      confirmationResolver = resolve;
    });
  }

  function resolveConfirmation(accepted: boolean): void {
    confirmationResolver?.(accepted);
    confirmationResolver = null;
    confirmation.value = null;
  }

  function toggleAssistant(): void {
    assistantOpen.value = !assistantOpen.value;
  }

  function requestAssistantFocus(): void {
    assistantFocusToken.value += 1;
  }

  function attachTerminalSelection(host: string, selectedText: string): void {
    const text = selectedText.trim();
    if (!text) return;
    const characters = Array.from(text);
    assistantTerminalSelection.value = {
      host,
      text: characters.slice(-4_000).join(''),
      truncated: characters.length > 4_000,
    };
    assistantOpen.value = true;
    requestAssistantFocus();
  }

  function clearTerminalSelection(): void {
    assistantTerminalSelection.value = null;
  }

  return {
    settingsOpen,
    settingsSection,
    quickConnectOpen,
    localTerminalDialogOpen,
    keyProxyLibraryOpen,
    keyProxyLibraryTab,
    addProfileOpen,
    editingProfileId,
    editingProfileProtocol,
    defaultProfileProtocol,
    defaultProfileGroup,
    sshImportOpen,
    transferDialog,
    tunnelDialogOpen,
    tunnelDialogRuleId,
    assistantOpen,
    overviewOpen,
    commandPaletteOpen,
    commandHistoryOpen,
    monitorDetailsView,
    dockerDialogOpen,
    opsDialogCategory,
    assistantTerminalSelection,
    assistantFocusToken,
    toast,
    toastTone,
    confirmation,
    notify,
    openSettings,
    openCommandPalette,
    closeCommandPalette,
    openCommandHistory,
    closeCommandHistory,
    toggleCommandHistory,
    openMonitorDetails,
    closeMonitorDetails,
    openDockerDialog,
    closeDockerDialog,
    openOpsDialog,
    closeOpsDialog,
    closeSettings,
    openQuickConnect,
    openQuickConnectWithPrefill,
    closeQuickConnect,
    quickConnectPrefill,
    openLocalTerminalDialog,
    closeLocalTerminalDialog,
    protocolConnectTarget,
    openProtocolConnect,
    closeProtocolConnect,
    openKeyProxyLibrary,
    closeKeyProxyLibrary,
    openOverview,
    closeOverview,
    elevatedAccessSessionId,
    openElevatedAccessDialog,
    closeElevatedAccessDialog,
    openAddProfile,
    openEditProfile,
    closeAddProfile,
    openSshImport,
    closeSshImport,
    openTransfer,
    closeTransfer,
    openTunnel,
    closeTunnel,
    confirm,
    resolveConfirmation,
    toggleAssistant,
    requestAssistantFocus,
    attachTerminalSelection,
    clearTerminalSelection,
  };
});
