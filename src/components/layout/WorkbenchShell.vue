<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import {
  Activity,
  Bot,
  Cable,
  CircleAlert,
  Command,
  Copy,
  Download,
  FolderOpen,
  Info,
  KeyRound,
  ListChecks,
  Maximize2,
  Minus,
  Monitor,
  Plus,
  Search,
  Settings,
  Shield,
  ShieldCheck,
  Square,
  Terminal,
  X,
  Zap,
} from 'lucide-vue-next';
import {
  closeCurrentWindow,
  desktopWindowControlsAvailable,
  isCurrentWindowMaximized,
  minimizeCurrentWindow,
  onCurrentWindowResized,
  startDraggingCurrentWindow,
  toggleCurrentWindowMaximize,
} from '@/api/domain/windowApi';
import ConnectionsPane from '@/components/connections/ConnectionsPane.vue';
import TerminalWorkspace from '@/components/terminal/TerminalWorkspace.vue';
import FileBrowserPanel from '@/components/files/FileBrowserPanel.vue';
import MonitorDetailsDialog from '@/components/monitor/MonitorDetailsDialog.vue';
import DockerDialog from '@/components/docker/DockerDialog.vue';
import OpsDetailsDialog from '@/components/ops/OpsDetailsDialog.vue';
import InspectorPane from '@/components/inspector/InspectorPane.vue';
import CommandPalette from '@/components/dialogs/CommandPalette.vue';
import CommandHistoryDialog from '@/components/dialogs/CommandHistoryDialog.vue';
import AssistantPanel from '@/components/assistant/AssistantPanel.vue';
import TaskDrawer from '@/components/tasks/TaskDrawer.vue';
import StatusBar from '@/components/layout/StatusBar.vue';
import { t } from '@/i18n';
import { useConnectionsStore } from '@/stores/connections';
import { useDockerStore } from '@/stores/docker';
import { useMonitorStore } from '@/stores/monitor';
import { useNetworkStore } from '@/stores/network';
import { useOpsStore } from '@/stores/ops';
import { useProcessesStore } from '@/stores/processes';
import { useSettingsStore } from '@/stores/settings';
import { useSessionsStore } from '@/stores/sessions';
import { useSftpStore } from '@/stores/sftp';
import { useRemoteJobsStore } from '@/stores/remoteJobs';
import { useTransfersStore } from '@/stores/transfers';
import { useTunnelsStore } from '@/stores/tunnels';
import { useUiStore } from '@/stores/ui';
import { useUpdatesStore } from '@/stores/updates';
import type { CommandPaletteCommand, CommandPaletteCommandId } from '@/types/commandPalette';
import {
  formatKeyboardShortcut,
  matchesKeyboardShortcut,
  type KeyboardShortcutAction,
} from '@/utils/keyboardShortcuts';
import { hasCapability, isLocalSession } from '@/domain/sessionCapabilities';
import { createAltLongPressController } from '@/domain/terminalInteractions';

const connections = useConnectionsStore();
const docker = useDockerStore();
const monitor = useMonitorStore();
const network = useNetworkStore();
const ops = useOpsStore();
const processes = useProcessesStore();
const settings = useSettingsStore();
const ui = useUiStore();
const sessions = useSessionsStore();
const sftp = useSftpStore();
const transfers = useTransfersStore();
const tunnels = useTunnelsStore();
const remoteJobs = useRemoteJobsStore();
const updates = useUpdatesStore();

const activeActivityCount = computed(() => (
  transfers.activeTasks.length
  + tunnels.tunnels.filter((item) => item.state === 'starting' || item.state === 'listening' || item.state === 'stopping').length
  + remoteJobs.activeJobs.length
));

watch(
  () => sessions.activeSessionId,
  (nextSessionId) => {
    ui.closeCommandHistory();
    ui.closeMonitorDetails();
    ui.closeDockerDialog();
    ui.closeOpsDialog();
    monitor.activateSession(nextSessionId ?? null);
    processes.activateSession(nextSessionId ?? null);
    network.activateSession(nextSessionId ?? null);
    docker.activateSession(nextSessionId ?? null);
    ops.activateSession(nextSessionId ?? null);
  },
  { flush: 'sync' },
);

watch(
  () => sessions.summaries.map((item) => item.id),
  (nextIds, previousIds) => {
    if (!previousIds) return;
    const valid = new Set(nextIds);
    for (const removedId of previousIds) {
      if (valid.has(removedId)) continue;
      sftp.dropSession(removedId);
      monitor.dropSession(removedId);
      processes.dropSession(removedId);
      network.dropSession(removedId);
      docker.dropSession(removedId);
      ops.dropSession(removedId);
    }
  },
);
const desktopWindowControls = desktopWindowControlsAvailable();
const windowMaximized = ref(false);
let windowControlsDisposed = false;
let removeWindowResizeListener: (() => void) | null = null;

function canOpenCommandHistoryViaAltLongPress(): boolean {
  if (sessions.activeSession?.state !== 'connected') return false;
  if (
    ui.settingsOpen
    || ui.commandPaletteOpen
    || ui.commandHistoryOpen
    || ui.addProfileOpen
    || ui.quickConnectOpen
    || ui.localTerminalDialogOpen
    || ui.remoteDesktopOpen
    || ui.protocolsOpen
    || ui.keyProxyLibraryOpen
    || ui.sshImportOpen
    || ui.transferDialog
    || ui.tunnelDialogOpen
    || ui.confirmation
    || ui.monitorDetailsView !== null
    || ui.dockerDialogOpen
    || ui.opsDialogCategory !== null
    || Boolean(sessions.challenge && sessions.challenge.trust !== 'trusted')
    || Boolean(sessions.passwordProfileId)
    || Boolean(sessions.privateKeyPassphraseProfileId)
  ) {
    return false;
  }
  return true;
}

const altLongPress = createAltLongPressController({
  onTrigger: () => {
    if (canOpenCommandHistoryViaAltLongPress()) {
      ui.openCommandHistory();
    }
  },
});

function handleAltLongPressKeydown(event: KeyboardEvent): void {
  altLongPress.handleKeydown(event);
}

function handleAltLongPressKeyup(event: KeyboardEvent): void {
  altLongPress.handleKeyup(event);
}

function cancelAltLongPress(): void {
  altLongPress.cancel();
}

function handleVisibilityChange(): void {
  if (document.hidden) altLongPress.cancel();
}
const sessionErrorVisible = computed(() => sessions.error !== null
  && sessions.passwordProfileId === null
  && sessions.privateKeyPassphraseProfileId === null
  && (!sessions.challenge || sessions.challenge.trust === 'trusted'));
const sessionErrorText = computed(() => sessionErrorVisible.value && sessions.error
  ? t(sessions.error.messageKey as Parameters<typeof t>[0])
  : '');
const connectionsPane = ref<{ focusFilter: () => void } | null>(null);
const terminalWorkspace = ref<{
  focusActiveTerminal: () => void;
  openSearch: () => void;
  selectRelativeSession: (direction: 1 | -1) => void;
} | null>(null);
const inspectorPane = ref<{ focusInspector: () => void } | null>(null);

const focusMode = computed(() => settings.value.focusMode);
const hasActiveSession = computed(() => sessions.activeSession !== null);
const fileBrowserVisible = computed(() => settings.value.fileBrowserOpen && !focusMode.value);
const fileBrowserRight = computed(() => settings.value.fileBrowserPosition === 'right');
const fileBrowserSlotStyle = computed(() => (fileBrowserRight.value
  ? { width: `${settings.value.fileBrowserWidth}px` }
  : { height: `${settings.value.fileBrowserHeight}px` }));
const detailsPaneVisible = computed(() => !focusMode.value && settings.value.detailsPaneOpen);

const commandPaletteCommands = computed<CommandPaletteCommand[]>(() => {
  const shortcuts = settings.value.shortcuts;
  const activeSession = sessions.activeSession;
  const canDisconnect = activeSession?.state === 'connected' && !sessions.busy;
  return [
    { id: 'quickConnect', label: t('commands.quickConnect'), shortcut: shortcuts.quickConnect, disabled: sessions.busy || Boolean(sessions.challenge) || Boolean(sessions.passwordProfileId) },
    { id: 'openLocalTerminal', label: t('commands.openLocalTerminal'), disabled: sessions.busy || Boolean(sessions.challenge) || Boolean(sessions.passwordProfileId) },
    { id: 'openRemoteDesktop', label: t('commands.openRemoteDesktop') },
    { id: 'openProtocols', label: t('commands.openProtocols') },
    { id: 'openKeyProxyLibrary', label: t('commands.openKeyProxyLibrary') },
    { id: 'newSession', label: t('commands.newSession'), shortcut: shortcuts.newSession, disabled: sessions.busy || Boolean(sessions.challenge) },
    { id: 'closeActiveTab', label: t('commands.closeActiveTab'), shortcut: shortcuts.closeActiveTab, disabled: !activeSession || sessions.busy },
    { id: 'nextSession', label: t('commands.nextSession'), shortcut: shortcuts.nextSession, disabled: sessions.summaries.length < 2 },
    { id: 'previousSession', label: t('commands.previousSession'), shortcut: shortcuts.previousSession, disabled: sessions.summaries.length < 2 },
    { id: 'terminalSearch', label: t('commands.terminalSearch'), shortcut: shortcuts.terminalSearch, disabled: !activeSession },
    { id: 'toggleCompactComposer', label: t('commands.toggleCompactComposer') },
    { id: 'toggleFiles', label: t('commands.showFiles'), shortcut: shortcuts.toggleFiles },
    { id: 'showMonitor', label: t('commands.showMonitor'), disabled: activeSession?.state !== 'connected' || !hasCapability(activeSession, 'host_monitoring') },
    { id: 'toggleFocusMode', label: t('commands.toggleFocusMode'), shortcut: shortcuts.toggleFocusMode },
    { id: 'toggleTaskDrawer', label: t('commands.toggleTaskDrawer'), shortcut: shortcuts.toggleTaskDrawer },
    { id: 'showEvents', label: t('commands.showEvents'), shortcut: shortcuts.showEvents },
    { id: 'toggleAssistant', label: t('commands.toggleAssistant'), shortcut: shortcuts.toggleAssistant },
    { id: 'focusConnections', label: t('commands.focusConnections'), shortcut: shortcuts.focusConnections },
    { id: 'focusTerminal', label: t('commands.focusTerminal'), shortcut: shortcuts.focusTerminal },
    { id: 'focusInspector', label: t('commands.focusInspector'), shortcut: shortcuts.focusInspector },
    { id: 'openOverview', label: t('commands.openOverview') },
    { id: 'openSettings', label: t('commands.openSettings'), shortcut: shortcuts.openSettings },
    { id: 'disconnectActiveSession', label: t('commands.disconnectActiveSession'), disabled: !canDisconnect },
  ];
});

async function startSession(): Promise<void> {
  const active = sessions.activeSession;
  const activeProfile = sessions.profileForSession(active) ?? connections.activeProfile;
  if (
    active
    && activeProfile?.id === active.profileId
    && ['disconnected', 'failed'].includes(active.state)
  ) await sessions.reconnectActive();
  else if (activeProfile && sessions.isQuickProfile(activeProfile.id)) {
    if (active?.state === 'connected') await sessions.duplicateSession(active.id);
    else await sessions.beginQuick({ host: activeProfile.host, port: activeProfile.port, username: activeProfile.username });
  } else if (activeProfile) await sessions.begin(activeProfile);
  else ui.openQuickConnect();
}

async function createNewSession(): Promise<void> {
  if (sessions.busy || sessions.challenge) return;
  const active = sessions.activeSession;
  const activeProfile = sessions.profileForSession(active) ?? connections.activeProfile;
  if (activeProfile && sessions.isQuickProfile(activeProfile.id)) {
    if (active?.state === 'connected') await sessions.duplicateSession(active.id);
    else await sessions.beginQuick({ host: activeProfile.host, port: activeProfile.port, username: activeProfile.username });
  } else if (activeProfile) await sessions.begin(activeProfile);
  else ui.openQuickConnect();
}

function toggleFocusMode(): void {
  settings.value.focusMode = !settings.value.focusMode;
}

async function focusInspector(): Promise<void> {
  ui.assistantOpen = false;
  settings.value.detailsPaneOpen = true;
  await nextTick();
  inspectorPane.value?.focusInspector();
}

function runShortcutAction(action: KeyboardShortcutAction): void {
  switch (action) {
    case 'quickConnect':
      if (sessions.busy || sessions.challenge || sessions.passwordProfileId) return;
      ui.openQuickConnect();
      break;
    case 'newSession':
      void createNewSession();
      break;
    case 'closeActiveTab':
      if (sessions.activeSession && !sessions.busy) void sessions.closeSession(sessions.activeSession.id);
      break;
    case 'nextSession':
      terminalWorkspace.value?.selectRelativeSession(1);
      break;
    case 'previousSession':
      terminalWorkspace.value?.selectRelativeSession(-1);
      break;
    case 'terminalSearch':
      terminalWorkspace.value?.openSearch();
      break;
    case 'toggleFiles':
      settings.value.fileBrowserOpen = !settings.value.fileBrowserOpen;
      break;
    case 'toggleFocusMode':
      toggleFocusMode();
      break;
    case 'toggleTaskDrawer':
      settings.value.taskDrawerOpen = !settings.value.taskDrawerOpen;
      break;
    case 'commandPalette':
      ui.openCommandPalette();
      break;
    case 'toggleAssistant':
      ui.toggleAssistant();
      break;
    case 'focusConnections':
      void connectionsPane.value?.focusFilter();
      break;
    case 'focusTerminal':
      terminalWorkspace.value?.focusActiveTerminal();
      break;
    case 'focusInspector':
      void focusInspector();
      break;
    case 'openSettings':
      ui.openSettings();
      break;
    case 'showEvents':
      settings.value.taskTab = 'events';
      settings.value.taskDrawerOpen = true;
      break;
  }
}

function runCommand(commandId: CommandPaletteCommandId): void {
  if (commandId === 'openOverview') {
    ui.openOverview();
    return;
  }
  if (commandId === 'openLocalTerminal') {
    if (!sessions.busy && !sessions.challenge && !sessions.passwordProfileId) {
      ui.openLocalTerminalDialog();
    }
    return;
  }
  if (commandId === 'openRemoteDesktop') {
    ui.openRemoteDesktop();
    return;
  }
  if (commandId === 'openProtocols') {
    ui.openProtocols();
    return;
  }
  if (commandId === 'openKeyProxyLibrary') {
    ui.openKeyProxyLibrary();
    return;
  }
  if (commandId === 'toggleCompactComposer') {
    settings.value.compactComposerOpen = !settings.value.compactComposerOpen;
    return;
  }
  if (commandId === 'showMonitor') {
    if (sessions.activeSession?.state === 'connected' && hasCapability(sessions.activeSession, 'host_monitoring')) {
      ui.openMonitorDetails('overview');
    }
    return;
  }
  if (commandId === 'disconnectActiveSession') {
    if (!sessions.busy && sessions.activeSession?.state === 'connected') void sessions.disconnectActive();
    return;
  }
  runShortcutAction(commandId);
}

async function startSessionForActiveProfile(): Promise<void> {
  await startSession();
}

function beginPaneResize(side: 'connections' | 'inspector' | 'assistant' | 'host', event: PointerEvent): void {
  event.preventDefault();
  const startX = event.clientX;
  const initial = side === 'connections'
    ? settings.value.connectionsPaneWidth
    : side === 'host'
      ? settings.value.hostPanelWidth
      : side === 'assistant'
        ? settings.value.assistantPaneWidth
        : settings.value.inspectorPaneWidth;
  const move = (next: PointerEvent) => {
    const delta = side === 'inspector' || side === 'assistant' ? startX - next.clientX : next.clientX - startX;
    let min = 180;
    let max = 420;
    if (side === 'host') {
      min = 200;
      max = 420;
    } else if (side === 'assistant') {
      min = 300;
      max = 520;
    } else if (side === 'inspector') {
      min = settings.value.dualPaneSftp ? 540 : 220;
      max = settings.value.dualPaneSftp ? 760 : 480;
    }
    const width = Math.min(max, Math.max(min, Math.round(initial + delta)));
    if (side === 'connections') settings.value.connectionsPaneWidth = width;
    else if (side === 'host') settings.value.hostPanelWidth = width;
    else if (side === 'assistant') settings.value.assistantPaneWidth = width;
    else settings.value.inspectorPaneWidth = width;
  };
  const stop = () => {
    window.removeEventListener('pointermove', move);
    window.removeEventListener('pointerup', stop);
  };
  window.addEventListener('pointermove', move);
  window.addEventListener('pointerup', stop, { once: true });
}

function beginFileBrowserResize(event: PointerEvent): void {
  event.preventDefault();
  if (fileBrowserRight.value) {
    const startX = event.clientX;
    const initial = settings.value.fileBrowserWidth;
    const availableWidth = (event.currentTarget as HTMLElement | null)?.parentElement?.clientWidth
      ?? window.innerWidth - 24;
    const maxWidth = Math.min(1_200, Math.max(260, Math.round(availableWidth - 240)));
    const move = (next: PointerEvent) => {
      const delta = startX - next.clientX;
      settings.value.fileBrowserWidth = Math.min(maxWidth, Math.max(260, Math.round(initial + delta)));
    };
    const stop = () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', stop);
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', stop, { once: true });
    return;
  }
  const startY = event.clientY;
  const initial = settings.value.fileBrowserHeight;
  const availableHeight = (event.currentTarget as HTMLElement | null)?.parentElement?.clientHeight
    ?? window.innerHeight - 24;
  const maxHeight = Math.max(160, Math.round(availableHeight - 5));
  const move = (next: PointerEvent) => {
    const delta = startY - next.clientY;
    settings.value.fileBrowserHeight = Math.min(maxHeight, Math.max(160, Math.round(initial + delta)));
  };
  const stop = () => {
    window.removeEventListener('pointermove', move);
    window.removeEventListener('pointerup', stop);
  };
  window.addEventListener('pointermove', move);
  window.addEventListener('pointerup', stop, { once: true });
}

function resizePaneByKeyboard(side: 'connections' | 'inspector' | 'assistant' | 'host', event: KeyboardEvent): void {
  if (!['ArrowLeft', 'ArrowRight'].includes(event.key)) return;
  event.preventDefault();
  const direction = event.key === 'ArrowRight' ? 1 : -1;
  if (side === 'connections') {
    settings.value.connectionsPaneWidth = Math.min(420, Math.max(180, settings.value.connectionsPaneWidth + direction * 12));
  } else if (side === 'host') {
    settings.value.hostPanelWidth = Math.min(420, Math.max(200, settings.value.hostPanelWidth + direction * 12));
  } else if (side === 'assistant') {
    settings.value.assistantPaneWidth = Math.min(520, Math.max(300, settings.value.assistantPaneWidth - direction * 12));
  } else {
    const min = settings.value.dualPaneSftp ? 540 : 220;
    const max = settings.value.dualPaneSftp ? 760 : 480;
    settings.value.inspectorPaneWidth = Math.min(max, Math.max(min, settings.value.inspectorPaneWidth - direction * 12));
  }
}

function resizeFileBrowserByKeyboard(event: KeyboardEvent): void {
  if (fileBrowserRight.value) {
    if (!['ArrowLeft', 'ArrowRight'].includes(event.key)) return;
    event.preventDefault();
    const direction = event.key === 'ArrowLeft' ? 1 : -1;
    const availableWidth = (event.currentTarget as HTMLElement | null)?.parentElement?.clientWidth
      ?? window.innerWidth - 24;
    const maxWidth = Math.min(1_200, Math.max(260, Math.round(availableWidth - 240)));
    settings.value.fileBrowserWidth = Math.min(
      maxWidth,
      Math.max(260, settings.value.fileBrowserWidth + direction * 16),
    );
    return;
  }
  if (!['ArrowUp', 'ArrowDown'].includes(event.key)) return;
  event.preventDefault();
  const direction = event.key === 'ArrowUp' ? 1 : -1;
  const availableHeight = (event.currentTarget as HTMLElement | null)?.parentElement?.clientHeight
    ?? window.innerHeight - 24;
  const maxHeight = Math.max(160, Math.round(availableHeight - 5));
  settings.value.fileBrowserHeight = Math.min(
    maxHeight,
    Math.max(160, settings.value.fileBrowserHeight + direction * 12),
  );
}

function handleShortcut(event: KeyboardEvent): void {
  if (event.defaultPrevented || ui.settingsOpen) return;
  const target = event.target instanceof HTMLElement ? event.target : null;
  const actions = Object.keys(settings.value.shortcuts) as KeyboardShortcutAction[];
  const action = actions.find((candidate) => matchesKeyboardShortcut(event, settings.value.shortcuts[candidate]));
  if (!action) return;
  if (event.repeat) {
    event.preventDefault();
    event.stopPropagation();
    return;
  }

  if (ui.commandPaletteOpen) {
    if (action === 'commandPalette') {
      event.preventDefault();
      event.stopPropagation();
      ui.closeCommandPalette();
    }
    return;
  }
  if (
    ui.addProfileOpen
    || ui.commandHistoryOpen
    || ui.quickConnectOpen
    || ui.localTerminalDialogOpen
    || ui.remoteDesktopOpen
    || ui.protocolsOpen
    || ui.keyProxyLibraryOpen
    || ui.sshImportOpen
    || ui.transferDialog
    || ui.tunnelDialogOpen
    || ui.confirmation
    || Boolean(sessions.challenge && sessions.challenge.trust !== 'trusted')
    || Boolean(sessions.passwordProfileId)
    || Boolean(sessions.privateKeyPassphraseProfileId)
  ) return;
  if (target?.closest('[role="dialog"], .dialog-layer')) return;

  const isEditing = target?.matches('input, textarea, select, [contenteditable="true"], [role="textbox"]') === true;
  const isTerminalInput = Boolean(target?.closest('.xterm'));
  const globalWhileEditing = ['quickConnect', 'commandPalette', 'openSettings'].includes(action);
  if (isEditing && !isTerminalInput && !globalWhileEditing) return;
  if (action === 'terminalSearch' && !sessions.activeSession) return;
  if (['nextSession', 'previousSession'].includes(action) && sessions.summaries.length < 2) return;
  if (action === 'closeActiveTab' && (!sessions.activeSession || sessions.busy)) return;
  if (action === 'newSession' && (sessions.busy || sessions.challenge)) return;

  event.preventDefault();
  event.stopPropagation();
  runShortcutAction(action);
}

async function minimizeDesktopWindow(): Promise<void> {
  if (!await minimizeCurrentWindow()) ui.notify(t('app.windowActionFailed'));
}

async function toggleDesktopWindowMaximize(): Promise<void> {
  const maximized = await toggleCurrentWindowMaximize();
  if (maximized === null) {
    ui.notify(t('app.windowActionFailed'));
    return;
  }
  windowMaximized.value = maximized;
}

async function closeDesktopWindow(): Promise<void> {
  if (!await closeCurrentWindow()) ui.notify(t('app.windowActionFailed'));
}

function handleTitlebarDoubleClick(event: MouseEvent): void {
  const target = event.target instanceof Element ? event.target : null;
  if (target?.closest('button, input, select, textarea, a, label')) return;
  void toggleDesktopWindowMaximize();
}

function handleTitlebarPointerDown(event: PointerEvent): void {
  if (event.button !== 0) return;
  const target = event.target instanceof Element ? event.target : null;
  if (target?.closest('button, input, select, textarea, a, label')) return;
  event.preventDefault();
  void startDraggingCurrentWindow();
}

onMounted(() => {
  window.addEventListener('keydown', handleShortcut, true);
  window.addEventListener('keydown', handleAltLongPressKeydown, true);
  window.addEventListener('keyup', handleAltLongPressKeyup, true);
  window.addEventListener('blur', cancelAltLongPress);
  window.addEventListener('pointerdown', cancelAltLongPress, true);
  document.addEventListener('visibilitychange', handleVisibilityChange);
  if (!desktopWindowControls) return;
  void isCurrentWindowMaximized().then((maximized) => {
    if (!windowControlsDisposed) windowMaximized.value = maximized;
  });
  void onCurrentWindowResized(() => {
    void isCurrentWindowMaximized().then((maximized) => {
      if (!windowControlsDisposed) windowMaximized.value = maximized;
    });
  }).then((removeListener) => {
    if (windowControlsDisposed) removeListener();
    else removeWindowResizeListener = removeListener;
  });
});

onBeforeUnmount(() => {
  windowControlsDisposed = true;
  removeWindowResizeListener?.();
  altLongPress.dispose();
  window.removeEventListener('keydown', handleShortcut, true);
  window.removeEventListener('keydown', handleAltLongPressKeydown, true);
  window.removeEventListener('keyup', handleAltLongPressKeyup, true);
  window.removeEventListener('blur', cancelAltLongPress);
  window.removeEventListener('pointerdown', cancelAltLongPress, true);
  document.removeEventListener('visibilitychange', handleVisibilityChange);
});
</script>

<template>
  <main class="workbench-shell" :class="{ 'task-open': settings.value.taskDrawerOpen, 'focus-mode': focusMode }">
    <header
      class="context-bar"
      @pointerdown="handleTitlebarPointerDown"
      @dblclick="handleTitlebarDoubleClick"
    >
      <button
        type="button"
        class="brand brand-button"
        :aria-label="t('overview.openButton')"
        :title="t('overview.openButton')"
        @pointerdown.stop
        @click="ui.openOverview()"
      >
        <span class="brand-mark"><Terminal :size="15" /></span>
        <span>FILEX</span>
      </button>
      <label class="global-search">
        <Search :size="14" aria-hidden="true" />
        <span class="sr-only">{{ t('app.searchPlaceholder') }}</span>
        <input v-model="connections.query" type="search" :placeholder="t('app.searchPlaceholder')">
      </label>
      <div class="context-actions">
        <button type="button" class="button primary" :disabled="sessions.busy" @click="startSessionForActiveProfile">
          <Plus :size="14" />
          <span>{{ t('app.newSession') }}</span>
        </button>
        <button
          type="button"
          class="icon-button"
          :aria-label="t('app.quickConnect')"
          :title="`${t('app.quickConnect')} · ${formatKeyboardShortcut(settings.value.shortcuts.quickConnect)}`"
          :disabled="sessions.busy || Boolean(sessions.challenge) || Boolean(sessions.passwordProfileId)"
          @click="ui.openQuickConnect"
        >
          <Zap :size="15" />
        </button>
        <button
          type="button"
          class="icon-button"
          :aria-label="t('localTerminal.title')"
          :title="t('localTerminal.title')"
          :disabled="sessions.busy || Boolean(sessions.challenge) || Boolean(sessions.passwordProfileId)"
          @click="ui.openLocalTerminalDialog"
        >
          <Terminal :size="15" />
        </button>
        <button
          type="button"
          class="icon-button"
          :class="{ active: ui.remoteDesktopOpen }"
          :aria-pressed="ui.remoteDesktopOpen"
          :aria-label="t('remoteDesktop.dialogTitle')"
          :title="t('remoteDesktop.dialogTitle')"
          @click="ui.openRemoteDesktop"
        >
          <Monitor :size="15" />
        </button>
        <button
          type="button"
          class="icon-button"
          :class="{ active: ui.protocolsOpen }"
          :aria-pressed="ui.protocolsOpen"
          :aria-label="t('protocols.dialogTitle')"
          :title="t('protocols.dialogTitle')"
          @click="ui.openProtocols"
        >
          <Cable :size="15" />
        </button>
        <span class="toolbar-divider" />
        <button
          type="button"
          class="icon-button"
          :class="{ active: fileBrowserVisible }"
          :aria-pressed="fileBrowserVisible"
          :aria-label="t('terminal.files')"
          :title="`${t('terminal.files')} · ${formatKeyboardShortcut(settings.value.shortcuts.toggleFiles)}`"
          @click="settings.value.fileBrowserOpen = !settings.value.fileBrowserOpen"
        >
          <FolderOpen :size="15" />
        </button>
        <button
          type="button"
          class="icon-button"
          :class="{ active: ui.monitorDetailsView !== null }"
          :aria-pressed="ui.monitorDetailsView !== null"
          :aria-label="t('terminal.monitor')"
          :title="t('terminal.monitor')"
          :disabled="sessions.activeSession?.state !== 'connected' || isLocalSession(sessions.activeSession)"
          @click="ui.openMonitorDetails('overview')"
        >
          <Activity :size="15" />
        </button>
        <button
          type="button"
          class="icon-button"
          :class="{ active: ui.keyProxyLibraryOpen }"
          :aria-pressed="ui.keyProxyLibraryOpen"
          :aria-label="t('keyProxyLibrary.openButton')"
          :title="t('keyProxyLibrary.openButton')"
          @click="ui.openKeyProxyLibrary()"
        >
          <Shield :size="15" />
        </button>
        <button
          type="button"
          class="icon-button"
          :aria-label="t('terminal.tunnel')"
          :title="t('terminal.tunnel')"
          :disabled="sessions.activeSession?.state !== 'connected' || !hasCapability(sessions.activeSession, 'tunneling')"
          @click="ui.openTunnel()"
        >
          <KeyRound :size="15" />
        </button>
        <button
          type="button"
          class="icon-button"
          :class="{ active: ui.assistantOpen }"
          :aria-pressed="ui.assistantOpen"
          :aria-label="t('assistant.title')"
          :title="t('assistant.title')"
          @click="ui.toggleAssistant"
        >
          <Bot :size="15" />
        </button>
        <button
          type="button"
          class="icon-button activity-toggle-button"
          :class="{ active: settings.value.taskDrawerOpen }"
          :aria-pressed="settings.value.taskDrawerOpen"
          :aria-label="t('tasks.activityLabel')"
          :title="`${t('tasks.activityLabel')} · ${formatKeyboardShortcut(settings.value.shortcuts.toggleTaskDrawer)}`"
          @click="settings.value.taskDrawerOpen = !settings.value.taskDrawerOpen"
        >
          <ListChecks :size="15" />
          <span v-if="activeActivityCount > 0" class="activity-badge">{{ activeActivityCount }}</span>
        </button>
        <button
          type="button"
          class="icon-button"
          :class="{ active: detailsPaneVisible }"
          :aria-pressed="detailsPaneVisible"
          :aria-label="t('terminal.details')"
          :title="t('terminal.details')"
          @click="settings.value.detailsPaneOpen = !settings.value.detailsPaneOpen"
        >
          <Info :size="15" />
        </button>
        <span class="toolbar-divider" />
        <button
          type="button"
          class="icon-button"
          :class="{ active: focusMode }"
          :aria-pressed="focusMode"
          :aria-label="t('commands.toggleFocusMode')"
          :title="`${t('commands.toggleFocusMode')} · ${formatKeyboardShortcut(settings.value.shortcuts.toggleFocusMode)}`"
          @click="toggleFocusMode"
        >
          <Maximize2 :size="15" />
        </button>
        <button type="button" class="icon-button" :aria-label="t('commands.title')" :title="`${t('commands.title')} · ${formatKeyboardShortcut(settings.value.shortcuts.commandPalette)}`" @click="ui.openCommandPalette">
          <Command :size="15" />
        </button>
        <button
          v-if="updates.hasUpdateAvailable"
          type="button"
          class="icon-button update-available-button"
          :class="{ active: updates.dialogOpen }"
          :aria-label="t('updates.indicator', { version: updates.availableVersion ?? '' })"
          :title="t('updates.indicator', { version: updates.availableVersion ?? '' })"
          @click="updates.openDialog"
        >
          <Download :size="15" />
        </button>
        <button type="button" class="icon-button" :aria-label="t('app.settings')" :title="t('app.settings')" @click="ui.openSettings()">
          <Settings :size="15" />
        </button>
        <div v-if="desktopWindowControls" class="window-controls">
          <button
            type="button"
            class="window-control"
            :aria-label="t('app.minimizeWindow')"
            :title="t('app.minimizeWindow')"
            @click.stop="minimizeDesktopWindow"
          >
            <Minus :size="15" />
          </button>
          <button
            type="button"
            class="window-control"
            :aria-label="t(windowMaximized ? 'app.restoreWindow' : 'app.maximizeWindow')"
            :title="t(windowMaximized ? 'app.restoreWindow' : 'app.maximizeWindow')"
            @click.stop="toggleDesktopWindowMaximize"
          >
            <Copy v-if="windowMaximized" :size="13" />
            <Square v-else :size="12" />
          </button>
          <button
            type="button"
            class="window-control window-control-close"
            :aria-label="t('app.closeWindow')"
            :title="t('app.closeWindow')"
            @click.stop="closeDesktopWindow"
          >
            <X :size="15" />
          </button>
        </div>
      </div>
    </header>

    <section class="workbench-main">
      <ConnectionsPane v-if="!focusMode" ref="connectionsPane" />
      <button
        v-if="!focusMode"
        class="pane-resizer"
        type="button"
        role="separator"
        aria-orientation="vertical"
        aria-label="Resize connections pane"
        @pointerdown="beginPaneResize('connections', $event)"
        @keydown="resizePaneByKeyboard('connections', $event)"
      />
      <div class="center-column">
        <div class="session-tabs-bar">
          <div id="session-tabs-slot" class="session-tabs-slot" />
          <div v-if="sessionErrorVisible" class="security-summary error" role="alert" :title="sessionErrorText">
            <CircleAlert :size="13" />
            <span>{{ sessionErrorText }}</span>
            <button type="button" class="icon-button" :aria-label="t('app.dismissNotice')" :title="t('app.dismissNotice')" @click="sessions.clearError"><X :size="12" /></button>
          </div>
          <div v-else-if="!hasActiveSession" class="security-summary">
            <ShieldCheck :size="13" />
            <span>{{ t('inspector.trustUnknown') }}</span>
          </div>
        </div>
        <div class="workspace-split" :class="{ 'dock-right': fileBrowserRight }">
          <TerminalWorkspace ref="terminalWorkspace" />
          <template v-if="fileBrowserVisible">
            <button
              class="pane-resizer"
              :class="{ horizontal: !fileBrowserRight }"
              type="button"
              role="separator"
              :aria-orientation="fileBrowserRight ? 'vertical' : 'horizontal'"
              :aria-label="t('files.resizeBrowser')"
              @pointerdown="beginFileBrowserResize($event)"
              @keydown="resizeFileBrowserByKeyboard($event)"
            />
            <div
              class="file-browser-panel-slot"
              :class="{ 'dock-right': fileBrowserRight }"
              :style="fileBrowserSlotStyle"
            >
              <FileBrowserPanel />
            </div>
          </template>
        </div>
      </div>
      <template v-if="!focusMode">
        <template v-if="ui.assistantOpen">
          <button
            class="pane-resizer"
            type="button"
            role="separator"
            aria-orientation="vertical"
            :aria-label="t('assistant.resizePane')"
            @pointerdown="beginPaneResize('assistant', $event)"
            @keydown="resizePaneByKeyboard('assistant', $event)"
          />
          <AssistantPanel />
        </template>
        <InspectorPane v-else-if="detailsPaneVisible" ref="inspectorPane" />
      </template>
    </section>

    <TaskDrawer v-if="settings.value.taskDrawerOpen" />
    <StatusBar />
    <CommandPalette
      v-if="ui.commandPaletteOpen"
      :commands="commandPaletteCommands"
      @select="runCommand"
      @close="ui.closeCommandPalette"
    />
    <CommandHistoryDialog
      v-if="ui.commandHistoryOpen"
      @close="ui.closeCommandHistory"
      @terminal-focus="terminalWorkspace?.focusActiveTerminal()"
    />
    <MonitorDetailsDialog
      v-if="ui.monitorDetailsView"
      :initial-view="ui.monitorDetailsView"
      @close="ui.closeMonitorDetails"
    />
    <DockerDialog
      v-if="ui.dockerDialogOpen"
      @close="ui.closeDockerDialog"
    />
    <OpsDetailsDialog
      v-if="ui.opsDialogCategory"
      :initial-category="ui.opsDialogCategory"
      @close="ui.closeOpsDialog"
    />
    <div class="sr-only" role="status" aria-live="polite">
      {{ (sessions.profileForSession(sessions.activeSession) ?? connections.activeProfile) ? `Selected ${(sessions.profileForSession(sessions.activeSession) ?? connections.activeProfile)!.name}` : '' }}
    </div>
  </main>
</template>
