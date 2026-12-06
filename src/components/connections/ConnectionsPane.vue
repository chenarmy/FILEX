<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue';
import {
  Cable,
  ChevronDown,
  CircleAlert,
  Download,
  FileInput,
  FolderLock,
  FolderOpen,
  FolderPlus,
  LoaderCircle,
  Monitor,
  MonitorSmartphone,
  Plus,
  Search,
  Server,
  SquareTerminal,
  Star,
  Terminal,
} from 'lucide-vue-next';
import { t } from '@/i18n';
import { DEFAULT_CONNECTION_GROUP, useConnectionsStore } from '@/stores/connections';
import { useLocalTerminalsStore } from '@/stores/localTerminals';
import { useProtocolsStore } from '@/stores/protocols';
import { useRemoteDesktopStore } from '@/stores/remoteDesktop';
import { useSessionsStore } from '@/stores/sessions';
import { useUiStore } from '@/stores/ui';
import type { ConnectionProfile, ConnectionState } from '@/types/contracts';
import { filterProfiles } from '@/domain/connections';
import { connectionStateForProfile } from '@/domain/connectionStatus';
import {
  buildUnifiedConnectionItems,
  type ConnectionTypeFilter,
  filterUnifiedConnections,
  groupUnifiedConnections,
  type UnifiedConnectionItem,
} from '@/domain/unifiedConnections';
import ConnectionContextMenu, { type ConnectionContextAction, type ConnectionContextTarget } from '@/components/connections/ConnectionContextMenu.vue';
import SnippetPane from '@/components/connections/SnippetPane.vue';
import TunnelsPane from '@/components/connections/TunnelsPane.vue';
import GroupNameDialog from '@/components/dialogs/GroupNameDialog.vue';

const connections = useConnectionsStore();
const localTerminals = useLocalTerminalsStore();
const remoteDesktop = useRemoteDesktopStore();
const protocols = useProtocolsStore();
const sessions = useSessionsStore();
const ui = useUiStore();
const activeMode = ref<'connections' | 'recent' | 'tunnels' | 'snippets'>('connections');
const filterInput = ref<HTMLInputElement | null>(null);
const showFavoritesOnly = ref(false);
const activeTypeFilter = ref<ConnectionTypeFilter>('all');
const selectedNonSshKey = ref<string | null>(null);

const typeFilterOptions: Array<{ id: ConnectionTypeFilter; labelKey: Parameters<typeof t>[0] }> = [
  { id: 'all', labelKey: 'nav.filterAll' },
  { id: 'ssh', labelKey: 'profile.protocolSsh' },
  { id: 'vnc', labelKey: 'profile.protocolVnc' },
  { id: 'rdp', labelKey: 'profile.protocolRdp' },
  { id: 'ftp', labelKey: 'profile.protocolFtp' },
  { id: 'telnet', labelKey: 'profile.protocolTelnet' },
  { id: 'serial', labelKey: 'profile.protocolSerial' },
  { id: 'local', labelKey: 'profile.protocolLocal' },
];
const COLLAPSED_GROUPS_KEY = 'filex.collapsedGroups.v1';

function loadCollapsedGroups(): Set<string> {
  try {
    const raw = window.localStorage.getItem(COLLAPSED_GROUPS_KEY);
    if (!raw) return new Set();
    const parsed: unknown = JSON.parse(raw);
    return Array.isArray(parsed) ? new Set(parsed.filter((item): item is string => typeof item === 'string')) : new Set();
  } catch {
    return new Set();
  }
}

function persistCollapsedGroups(groups: Set<string>): void {
  try {
    window.localStorage.setItem(COLLAPSED_GROUPS_KEY, JSON.stringify([...groups]));
  } catch {
    // Ignore storage failures.
  }
}

const collapsedGroups = ref<Set<string>>(loadCollapsedGroups());
const contextMenu = ref<{ target: ConnectionContextTarget; position: { x: number; y: number } } | null>(null);
const groupDialog = ref<{
  mode: 'create' | 'rename' | 'createAndMove';
  sourceGroup?: string;
  moveProfile?: ConnectionProfile;
  errorMessage?: string;
} | null>(null);

const allUnifiedItems = computed(() => buildUnifiedConnectionItems({
  sshProfiles: connections.profiles,
  remoteDesktopProfiles: remoteDesktop.profiles,
  ftpProfiles: protocols.ftpProfiles,
  telnetProfiles: protocols.telnetProfiles,
  serialProfiles: protocols.serialProfiles,
  localProfiles: localTerminals.profiles,
  serialBadgeLabel: t('protocols.serialTab'),
  localBadgeLabel: t('profile.protocolLocal'),
  localDefaultSubtitle: t('localTerminal.defaultShellOption'),
}));
const displayedUnifiedItems = computed(() =>
  filterUnifiedConnections(allUnifiedItems.value, connections.query, showFavoritesOnly.value, activeTypeFilter.value),
);
const displayedGroups = computed(() =>
  groupUnifiedConnections(
    displayedUnifiedItems.value,
    connections.customGroups,
    !showFavoritesOnly.value && activeTypeFilter.value === 'all' && connections.query.trim().length === 0,
  ),
);
const allAvailableGroups = computed(() => {
  const names = new Set<string>(connections.allGroupNames);
  for (const item of allUnifiedItems.value) {
    if (item.group.trim()) names.add(item.group);
  }
  return [...names];
});
const quickConnectionProfiles = computed<ConnectionProfile[]>(() => {
  if (showFavoritesOnly.value || (activeTypeFilter.value !== 'all' && activeTypeFilter.value !== 'ssh')) return [];
  return filterProfiles(
    Object.values(sessions.quickProfiles)
      .flatMap((profile) => {
        const session = [...sessions.summaries]
          .reverse()
          .find((candidate) => candidate.profileId === profile.id && candidate.state !== 'closed');
        return session ? [profile] : [];
      }),
    connections.query,
  );
});
const hasDisplayedProfiles = computed(() => displayedUnifiedItems.value.length > 0
  || quickConnectionProfiles.value.length > 0
  || (!showFavoritesOnly.value && activeTypeFilter.value === 'all' && !connections.query.trim() && connections.customGroups.length > 0));
const recentEntries = computed(() => {
  const timestamp = (value: string | null): number => {
    if (!value) return 0;
    return /^\d+$/.test(value) ? Number(value) : Date.parse(value) || 0;
  };
  return [...connections.recentProfiles, ...Object.values(sessions.quickProfiles)]
    .filter((profile) => Boolean(profile.lastUsedAt))
    .sort((left, right) => timestamp(right.lastUsedAt) - timestamp(left.lastUsedAt))
    .slice(0, 20);
});
const emptyProfileMessage = computed(() => {
  if (showFavoritesOnly.value) {
    return allUnifiedItems.value.some((item) => item.favorite) && (connections.query.trim() || activeTypeFilter.value !== 'all')
      ? t('nav.favoritesNoMatches')
      : t('nav.favoritesEmpty');
  }
  if (activeTypeFilter.value !== 'all' && allUnifiedItems.value.length > 0) {
    return t('nav.filterTypeEmpty');
  }
  return t('nav.empty');
});

function typeFilterCount(filter: ConnectionTypeFilter): number {
  if (filter === 'all') return allUnifiedItems.value.length;
  return allUnifiedItems.value.filter((item) => item.kind === filter).length;
}

function openAddForCurrentFilter(group?: string): void {
  const defaultProtocol = activeTypeFilter.value === 'all' ? 'ssh' : activeTypeFilter.value;
  ui.openAddProfile(group, defaultProtocol);
}

const stateLabelKeys: Record<ConnectionState, Parameters<typeof t>[0]> = {
  idle: 'terminal.stateIdle',
  connecting: 'terminal.stateConnecting',
  connected: 'terminal.stateConnected',
  degraded: 'terminal.stateDisconnected',
  failed: 'terminal.stateFailed',
};

function profileState(profile: ConnectionProfile): ConnectionState {
  return connectionStateForProfile(profile.id, sessions.summaries, sessions.activeSessionId);
}

function itemState(item: UnifiedConnectionItem): ConnectionState {
  return connectionStateForProfile(item.id, sessions.summaries, sessions.activeSessionId);
}

function isItemSelected(item: UnifiedConnectionItem): boolean {
  if (item.kind === 'ssh') {
    return selectedNonSshKey.value === null && item.id === connections.activeProfileId;
  }
  return selectedNonSshKey.value === item.key;
}

function selectUnifiedItem(item: UnifiedConnectionItem): void {
  if (item.kind === 'ssh') {
    selectedNonSshKey.value = null;
    connections.select(item.id);
    return;
  }
  selectedNonSshKey.value = item.key;
}

async function openUnifiedItem(item: UnifiedConnectionItem): Promise<void> {
  selectUnifiedItem(item);
  if (item.kind === 'ssh' && item.sshProfile) {
    await openProfile(item.sshProfile);
    return;
  }

  const existing = [...sessions.summaries]
    .reverse()
    .find((session) => session.profileId === item.id && session.state !== 'closed');
  if (existing) {
    sessions.selectSession(existing.id);
    return;
  }

  if (item.kind === 'vnc' || item.kind === 'rdp' || item.kind === 'ftp') {
    ui.openProtocolConnect(item.kind, item.id);
    return;
  }

  if (item.kind === 'telnet' && item.telnetProfile) {
    const accepted = await ui.confirm({
      title: t('protocols.telnetWarningTitle'),
      message: t('protocols.telnetWarningMessage', {
        host: `${item.telnetProfile.host}:${item.telnetProfile.port}`,
      }),
      confirmLabel: t('protocols.connectAnyway'),
      danger: true,
    });
    if (!accepted) return;
    const summary = await protocols.connectTelnet(item.telnetProfile.id);
    if (summary) {
      sessions.registerExternalSession(summary, item.telnetProfile.name);
    } else if (protocols.lastError) {
      ui.notify(t(protocols.lastError as Parameters<typeof t>[0]), 'error');
    }
    return;
  }

  if (item.kind === 'serial' && item.serialProfile) {
    const summary = await protocols.connectSerial(item.serialProfile.id);
    if (summary) {
      sessions.registerExternalSession(summary, item.serialProfile.name);
    } else if (protocols.lastError) {
      ui.notify(t(protocols.lastError as Parameters<typeof t>[0]), 'error');
    }
    return;
  }

  if (item.kind === 'local' && item.localProfile) {
    const opened = await sessions.openLocalSession({
      shellKind: item.localProfile.shellKind,
      workingDirectory: item.localProfile.workingDirectory,
      columns: 120,
      rows: 32,
    });
    if (!opened && sessions.error) {
      ui.notify(t(sessions.error.messageKey as Parameters<typeof t>[0]), 'error');
    }
  }
}

async function toggleUnifiedFavorite(item: UnifiedConnectionItem): Promise<void> {
  if (item.kind === 'ssh') {
    await connections.toggleFavorite(item.id);
    return;
  }
  if ((item.kind === 'vnc' || item.kind === 'rdp') && item.remoteDesktopProfile) {
    const p = item.remoteDesktopProfile;
    await remoteDesktop.updateProfile(p.id, {
      name: p.name,
      group: p.group,
      protocol: p.protocol,
      host: p.host,
      port: p.port,
      username: p.username,
      domain: p.domain ?? null,
      sshRelayProfileId: p.sshRelayProfileId ?? null,
      proxyProfileId: p.proxyProfileId ?? null,
      allowInsecureDirect: p.allowInsecureDirect,
      clipboardSync: p.clipboardSync,
      width: p.width,
      height: p.height,
      tags: [...p.tags],
      favorite: !p.favorite,
    });
    return;
  }
  if (item.kind === 'ftp' && item.ftpProfile) {
    const p = item.ftpProfile;
    await protocols.saveFtpProfile({
      name: p.name,
      group: p.group,
      host: p.host,
      port: p.port,
      username: p.username,
      securityMode: p.securityMode,
      passiveMode: p.passiveMode,
      proxyProfileId: p.proxyProfileId ?? null,
      tags: [...p.tags],
      favorite: !p.favorite,
    }, p.id);
    return;
  }
  if (item.kind === 'telnet' && item.telnetProfile) {
    const p = item.telnetProfile;
    await protocols.saveTelnetProfile({
      name: p.name,
      group: p.group,
      host: p.host,
      port: p.port,
      proxyProfileId: p.proxyProfileId ?? null,
      terminalType: p.terminalType,
      encoding: p.encoding,
      tags: [...p.tags],
      favorite: !p.favorite,
    }, p.id);
    return;
  }
  if (item.kind === 'serial' && item.serialProfile) {
    const p = item.serialProfile;
    await protocols.saveSerialProfile({
      name: p.name,
      group: p.group,
      portName: p.portName,
      baudRate: p.baudRate,
      dataBits: p.dataBits,
      stopBits: p.stopBits,
      parity: p.parity,
      flowControl: p.flowControl,
      encoding: p.encoding,
      tags: [...p.tags],
      favorite: !p.favorite,
    }, p.id);
    return;
  }
  if (item.kind === 'local' && item.localProfile) {
    const p = item.localProfile;
    localTerminals.updateProfile(p.id, {
      name: p.name,
      group: p.group,
      shellKind: p.shellKind,
      workingDirectory: p.workingDirectory,
      tags: [...p.tags],
      favorite: !p.favorite,
    });
  }
}

async function moveUnifiedToGroup(item: UnifiedConnectionItem, group: string): Promise<void> {
  if ((item.kind === 'vnc' || item.kind === 'rdp') && item.remoteDesktopProfile) {
    const p = item.remoteDesktopProfile;
    if (await remoteDesktop.updateProfile(p.id, {
      name: p.name,
      group,
      protocol: p.protocol,
      host: p.host,
      port: p.port,
      username: p.username,
      domain: p.domain ?? null,
      sshRelayProfileId: p.sshRelayProfileId ?? null,
      proxyProfileId: p.proxyProfileId ?? null,
      allowInsecureDirect: p.allowInsecureDirect,
      clipboardSync: p.clipboardSync,
      width: p.width,
      height: p.height,
      tags: [...p.tags],
      favorite: p.favorite,
    })) {
      ui.notify(t('nav.groupMoved', { name: p.name, group }));
    }
    return;
  }
  if (item.kind === 'ftp' && item.ftpProfile) {
    const p = item.ftpProfile;
    if (await protocols.saveFtpProfile({
      name: p.name,
      group,
      host: p.host,
      port: p.port,
      username: p.username,
      securityMode: p.securityMode,
      passiveMode: p.passiveMode,
      proxyProfileId: p.proxyProfileId ?? null,
      tags: [...p.tags],
      favorite: p.favorite,
    }, p.id)) {
      ui.notify(t('nav.groupMoved', { name: p.name, group }));
    }
    return;
  }
  if (item.kind === 'telnet' && item.telnetProfile) {
    const p = item.telnetProfile;
    if (await protocols.saveTelnetProfile({
      name: p.name,
      group,
      host: p.host,
      port: p.port,
      proxyProfileId: p.proxyProfileId ?? null,
      terminalType: p.terminalType,
      encoding: p.encoding,
      tags: [...p.tags],
      favorite: p.favorite,
    }, p.id)) {
      ui.notify(t('nav.groupMoved', { name: p.name, group }));
    }
    return;
  }
  if (item.kind === 'serial' && item.serialProfile) {
    const p = item.serialProfile;
    if (await protocols.saveSerialProfile({
      name: p.name,
      group,
      portName: p.portName,
      baudRate: p.baudRate,
      dataBits: p.dataBits,
      stopBits: p.stopBits,
      parity: p.parity,
      flowControl: p.flowControl,
      encoding: p.encoding,
      tags: [...p.tags],
      favorite: p.favorite,
    }, p.id)) {
      ui.notify(t('nav.groupMoved', { name: p.name, group }));
    }
    return;
  }
  if (item.kind === 'local' && item.localProfile) {
    const p = item.localProfile;
    if (localTerminals.updateProfile(p.id, {
      name: p.name,
      group,
      shellKind: p.shellKind,
      workingDirectory: p.workingDirectory,
      tags: [...p.tags],
      favorite: p.favorite,
    })) {
      ui.notify(t('nav.groupMoved', { name: p.name, group }));
    }
  }
}

async function deleteUnifiedItem(item: UnifiedConnectionItem): Promise<void> {
  const accepted = await ui.confirm({
    title: t('nav.contextDelete'),
    message: t('nav.contextDeleteConfirm', { name: item.name }),
    confirmLabel: t('profile.delete'),
    danger: true,
  });
  if (!accepted) return;
  let removed = false;
  if (item.kind === 'vnc' || item.kind === 'rdp') {
    removed = await remoteDesktop.removeProfile(item.id);
  } else if (item.kind === 'ftp') {
    removed = await protocols.removeFtpProfile(item.id);
  } else if (item.kind === 'telnet') {
    removed = await protocols.removeTelnetProfile(item.id);
  } else if (item.kind === 'serial') {
    removed = await protocols.removeSerialProfile(item.id);
  } else if (item.kind === 'local') {
    removed = localTerminals.removeProfile(item.id);
  }
  if (removed) {
    if (selectedNonSshKey.value === item.key) selectedNonSshKey.value = null;
    ui.notify(t('profile.deleted'));
  }
}

function stateLabel(state: ConnectionState): string {
  return t(stateLabelKeys[state]);
}

function recentDate(value: string | null): string {
  if (!value) return '';
  const parsed = /^\d+$/.test(value) ? Number(value) : Date.parse(value);
  return Number.isFinite(parsed) ? new Date(parsed).toLocaleString() : value;
}

async function openProfile(profile: ConnectionProfile): Promise<void> {
  if (sessions.busy) return;
  connections.select(profile.id);
  const currentActive = sessions.activeSession;
  const existing = currentActive?.profileId === profile.id && currentActive.state !== 'closed'
    ? currentActive
    : [...sessions.summaries].reverse().find((session) => session.profileId === profile.id && session.state !== 'closed');
  if (existing) {
    sessions.selectSession(existing.id);
    if (existing.state === 'disconnected' || existing.state === 'failed') await sessions.reconnectActive();
    return;
  }
  if (sessions.isQuickProfile(profile.id)) {
    await sessions.beginQuick({ host: profile.host, port: profile.port, username: profile.username });
    return;
  }
  await sessions.begin(profile);
}

function selectConnectionsEntry(profile: ConnectionProfile): void {
  connections.select(profile.id);
  if (!sessions.isQuickProfile(profile.id)) return;
  const session = [...sessions.summaries]
    .reverse()
    .find((candidate) => candidate.profileId === profile.id && candidate.state !== 'closed');
  if (session) sessions.selectSession(session.id);
}

watch(
  () => sessions.activeSession?.profileId,
  (profileId) => {
    if (profileId) connections.select(profileId);
  },
  { immediate: true },
);

async function focusFilter(): Promise<void> {
  activeMode.value = 'connections';
  await nextTick();
  filterInput.value?.focus();
  filterInput.value?.select();
}

async function exportAllProfiles(): Promise<void> {
  if (connections.profiles.length === 0 || connections.exporting) return;
  const accepted = await ui.confirm({
    title: t('profile.exportConfirmTitle'),
    message: t('profile.exportConfirmMessage', { count: connections.profiles.length }),
    confirmLabel: t('profile.exportProfiles'),
  });
  if (!accepted) return;

  const result = await connections.exportProfiles();
  if (!result.ok) {
    ui.notify(t(result.error.messageKey as Parameters<typeof t>[0]));
    return;
  }
  if (result.data) ui.notify(`${t('profile.exported')} ${result.data.path}`);
}

function isGroupCollapsed(group: string): boolean {
  return !connections.query.trim() && collapsedGroups.value.has(group);
}

function toggleGroupCollapsed(group: string): void {
  const next = new Set(collapsedGroups.value);
  if (next.has(group)) next.delete(group);
  else next.add(group);
  collapsedGroups.value = next;
  persistCollapsedGroups(next);
}

function expandAllGroups(): void {
  collapsedGroups.value = new Set();
  persistCollapsedGroups(collapsedGroups.value);
}

function collapseAllGroups(): void {
  collapsedGroups.value = new Set(displayedGroups.value.keys());
  persistCollapsedGroups(collapsedGroups.value);
}

function openContextMenu(event: MouseEvent, target: ConnectionContextTarget): void {
  if (target.kind === 'profile') {
    selectedNonSshKey.value = null;
    connections.select(target.profile.id);
  } else if (target.kind === 'unifiedProfile') {
    selectUnifiedItem(target.item);
  } else if (target.kind === 'quickProfile') {
    selectedNonSshKey.value = null;
    selectConnectionsEntry(target.profile);
  }
  contextMenu.value = {
    target,
    position: { x: event.clientX, y: event.clientY },
  };
}

function openCreateGroupDialog(): void {
  groupDialog.value = { mode: 'create' };
}

function groupValidationMessage(reason: 'empty' | 'reserved' | 'duplicate' | 'failed' | undefined, name: string): string {
  if (reason === 'reserved') return t('nav.groupErrorReserved');
  if (reason === 'duplicate') return t('nav.groupErrorDuplicate', { name });
  if (reason === 'failed') return t(connections.error?.messageKey as Parameters<typeof t>[0] ?? 'errors.unknown');
  return t('nav.groupErrorEmpty');
}

async function submitGroupDialog(rawName: string): Promise<void> {
  const dialog = groupDialog.value;
  if (!dialog) return;
  const trimmed = rawName.trim();
  if (dialog.mode === 'create') {
    const result = connections.createGroup(trimmed);
    if (!result.ok) {
      dialog.errorMessage = groupValidationMessage(result.reason, trimmed);
      return;
    }
    groupDialog.value = null;
    ui.notify(t('nav.groupCreated', { name: trimmed }));
    return;
  }
  if (dialog.mode === 'createAndMove' && dialog.moveProfile) {
    const result = connections.createGroup(trimmed);
    if (!result.ok) {
      dialog.errorMessage = groupValidationMessage(result.reason, trimmed);
      return;
    }
    const targetProfile = dialog.moveProfile;
    groupDialog.value = null;
    if (await connections.moveToGroup(targetProfile.id, trimmed)) {
      ui.notify(t('nav.groupMoved', { name: targetProfile.name, group: trimmed }));
    }
    return;
  }
  if (dialog.mode === 'rename' && dialog.sourceGroup) {
    const result = await connections.renameGroup(dialog.sourceGroup, trimmed);
    if (!result.ok) {
      dialog.errorMessage = groupValidationMessage(result.reason, trimmed);
      return;
    }
    if (collapsedGroups.value.has(dialog.sourceGroup)) {
      const next = new Set(collapsedGroups.value);
      next.delete(dialog.sourceGroup);
      next.add(trimmed);
      collapsedGroups.value = next;
      persistCollapsedGroups(next);
    }
    groupDialog.value = null;
    ui.notify(t('nav.groupRenamed', { name: trimmed }));
  }
}

async function handleContextAction(action: ConnectionContextAction): Promise<void> {
  switch (action.type) {
    case 'open':
      await openProfile(action.profile);
      break;
    case 'openUnified':
      await openUnifiedItem(action.item);
      break;
    case 'newProfile':
      ui.openAddProfile(action.group);
      break;
    case 'edit':
      connections.select(action.profile.id);
      ui.openEditProfile(action.profile.id, 'ssh');
      break;
    case 'editUnified':
      ui.openEditProfile(action.item.id, action.item.kind);
      break;
    case 'duplicate':
      if (await connections.duplicate(action.profile.id)) ui.notify(t('profile.duplicated'));
      else if (connections.error) ui.notify(t(connections.error.messageKey as Parameters<typeof t>[0]));
      break;
    case 'toggleFavorite':
      await connections.toggleFavorite(action.profile.id);
      break;
    case 'toggleFavoriteUnified':
      await toggleUnifiedFavorite(action.item);
      break;
    case 'moveToGroup':
      if (await connections.moveToGroup(action.profile.id, action.group)) {
        ui.notify(t('nav.groupMoved', { name: action.profile.name, group: action.group }));
      } else if (connections.error) {
        ui.notify(t(connections.error.messageKey as Parameters<typeof t>[0]));
      }
      break;
    case 'moveUnifiedToGroup':
      await moveUnifiedToGroup(action.item, action.group);
      break;
    case 'newGroupAndMove':
      groupDialog.value = { mode: 'createAndMove', moveProfile: action.profile };
      break;
    case 'deleteProfile': {
      const accepted = await ui.confirm({
        title: t('nav.contextDelete'),
        message: t('nav.contextDeleteConfirm', { name: action.profile.name }),
        confirmLabel: t('profile.delete'),
        danger: true,
      });
      if (!accepted) return;
      if (await connections.remove(action.profile.id)) ui.notify(t('profile.deleted'));
      else if (connections.error) ui.notify(t(connections.error.messageKey as Parameters<typeof t>[0]));
      break;
    }
    case 'deleteUnified':
      await deleteUnifiedItem(action.item);
      break;
    case 'createGroup':
      openCreateGroupDialog();
      break;
    case 'renameGroup':
      if (action.group !== DEFAULT_CONNECTION_GROUP) {
        groupDialog.value = { mode: 'rename', sourceGroup: action.group };
      }
      break;
    case 'deleteGroup': {
      if (action.group === DEFAULT_CONNECTION_GROUP) return;
      const accepted = await ui.confirm({
        title: t('nav.groupDeleteTitle'),
        message: action.count > 0
          ? t('nav.groupDeleteConfirm', { name: action.group, count: action.count })
          : t('nav.groupDeleteEmptyConfirm', { name: action.group }),
        confirmLabel: t('nav.groupDelete'),
        danger: true,
      });
      if (!accepted) return;
      if (await connections.deleteGroup(action.group)) {
        const next = new Set(collapsedGroups.value);
        next.delete(action.group);
        collapsedGroups.value = next;
        persistCollapsedGroups(next);
        ui.notify(t('nav.groupDeleted', { name: action.group }));
      } else if (connections.error) {
        ui.notify(t(connections.error.messageKey as Parameters<typeof t>[0]));
      }
      break;
    }
    case 'toggleCollapse':
      toggleGroupCollapsed(action.group);
      break;
    case 'expandAll':
      expandAllGroups();
      break;
    case 'collapseAll':
      collapseAllGroups();
      break;
  }
}

defineExpose({ focusFilter });
</script>

<template>
  <aside class="connections-pane" :class="`mode-${activeMode}`" aria-label="Connections">
    <div class="pane-title-row">
      <strong>{{ activeMode === 'snippets' ? t('nav.snippets') : activeMode === 'recent' ? t('nav.recent') : activeMode === 'tunnels' ? t('nav.tunnels') : showFavoritesOnly ? t('nav.favorites') : t('nav.connections') }}</strong>
      <span v-if="activeMode === 'connections'" class="pane-title-actions">
        <button type="button" class="icon-button" :aria-label="t(showFavoritesOnly ? 'profile.showAllProfiles' : 'profile.filterFavorites')" :aria-pressed="showFavoritesOnly" :title="t(showFavoritesOnly ? 'profile.showAllProfiles' : 'profile.filterFavorites')" @click="showFavoritesOnly = !showFavoritesOnly">
          <Star :size="14" :class="showFavoritesOnly ? 'favorite' : 'row-muted'" />
        </button>
        <button type="button" class="icon-button" :aria-label="t('profile.exportProfiles')" :title="t('profile.exportProfiles')" :disabled="connections.profiles.length === 0 || connections.exporting" @click="exportAllProfiles">
          <Download :size="14" />
        </button>
        <button type="button" class="icon-button" :aria-label="t('profile.importSshConfig')" :title="t('profile.importSshConfig')" @click="ui.openSshImport">
          <FileInput :size="14" />
        </button>
        <button type="button" class="icon-button" :aria-label="t('nav.groupNew')" :title="t('nav.groupNew')" @click="openCreateGroupDialog">
          <FolderPlus :size="14" />
        </button>
        <button type="button" class="icon-button" :aria-label="t('app.addConnection')" :title="t('app.addConnection')" @click="openAddForCurrentFilter()">
          <Plus :size="14" />
        </button>
      </span>
    </div>
    <div v-if="activeMode === 'connections'" class="pane-search-block">
      <label class="pane-search">
        <Search :size="12" />
        <span class="sr-only">{{ t('nav.filter') }}</span>
        <input ref="filterInput" v-model="connections.query" type="search" :placeholder="t('nav.filter')">
      </label>
      <div class="connection-type-filters" role="group" :aria-label="t('nav.filterByType')">
        <button
          v-for="opt in typeFilterOptions"
          :key="opt.id"
          type="button"
          class="type-filter-chip"
          :class="{ active: activeTypeFilter === opt.id }"
          :aria-pressed="activeTypeFilter === opt.id"
          @click="activeTypeFilter = opt.id"
        >
          <Server v-if="opt.id === 'ssh'" :size="11" />
          <Monitor v-else-if="opt.id === 'vnc'" :size="11" />
          <MonitorSmartphone v-else-if="opt.id === 'rdp'" :size="11" />
          <FolderLock v-else-if="opt.id === 'ftp'" :size="11" />
          <Terminal v-else-if="opt.id === 'telnet'" :size="11" />
          <Cable v-else-if="opt.id === 'serial'" :size="11" />
          <SquareTerminal v-else-if="opt.id === 'local'" :size="11" />
          <span>{{ t(opt.labelKey) }}</span>
          <small v-if="typeFilterCount(opt.id) > 0 && opt.id !== 'all'">{{ typeFilterCount(opt.id) }}</small>
        </button>
      </div>
    </div>

    <div class="nav-mode" role="tablist" aria-label="Navigation mode">
      <button type="button" :aria-selected="activeMode === 'connections'" @click="activeMode = 'connections'">{{ t('nav.connections') }}</button>
      <button type="button" :aria-selected="activeMode === 'recent'" @click="activeMode = 'recent'">{{ t('nav.recent') }}</button>
      <button type="button" :aria-selected="activeMode === 'tunnels'" @click="activeMode = 'tunnels'">{{ t('nav.tunnels') }}</button>
      <button type="button" :aria-selected="activeMode === 'snippets'" @click="activeMode = 'snippets'">{{ t('nav.snippets') }}</button>
    </div>

    <SnippetPane v-if="activeMode === 'snippets'" />
    <div
      v-else-if="activeMode === 'connections'"
      class="connection-tree"
      @contextmenu.self.prevent="openContextMenu($event, { kind: 'empty' })"
    >
      <div v-if="connections.loading" class="pane-state">
        <LoaderCircle :size="16" class="spin" />
      </div>
      <div v-else-if="connections.error" class="pane-state error">
        <CircleAlert :size="16" />
        <span>{{ t(connections.error.messageKey as Parameters<typeof t>[0]) }}</span>
      </div>
      <div v-else-if="!hasDisplayedProfiles" class="pane-state" @contextmenu.prevent="openContextMenu($event, { kind: 'empty' })">
        {{ emptyProfileMessage }}
      </div>
      <template v-else>
        <section v-if="quickConnectionProfiles.length" class="connection-group">
          <h2>
            <ChevronDown :size="12" />
            <span>{{ t('nav.quickConnections') }}</span>
            <small>{{ quickConnectionProfiles.length }}</small>
          </h2>
          <div
            v-for="profile in quickConnectionProfiles"
            :key="profile.id"
            class="connection-row-shell"
            :class="{ selected: profile.id === connections.activeProfileId }"
            @contextmenu.prevent.stop="openContextMenu($event, { kind: 'quickProfile', profile })"
          >
            <button
              type="button"
              class="connection-row"
              :class="{ selected: profile.id === connections.activeProfileId }"
              :aria-pressed="profile.id === connections.activeProfileId"
              @click="selectConnectionsEntry(profile)"
              @dblclick.prevent="openProfile(profile)"
              @keydown.enter.prevent="openProfile(profile)"
            >
              <span
                class="state-dot"
                :class="profileState(profile)"
                role="img"
                :aria-label="stateLabel(profileState(profile))"
                :title="stateLabel(profileState(profile))"
              />
              <span class="connection-copy">
                <strong :title="profile.name">{{ profile.name }}</strong>
                <small class="mono" :title="`${profile.username}@${profile.host}`">{{ profile.username }}@{{ profile.host }}</small>
              </span>
            </button>
            <Server :size="11" class="row-muted connection-quick-icon" />
          </div>
        </section>
        <section v-for="[group, items] in displayedGroups" :key="group" class="connection-group">
          <h2 @contextmenu.prevent.stop="openContextMenu($event, { kind: 'group', group, count: items.length, collapsed: isGroupCollapsed(group) })">
            <button
              type="button"
              class="connection-group-toggle"
              :aria-expanded="!isGroupCollapsed(group)"
              @click="toggleGroupCollapsed(group)"
            >
              <ChevronDown :size="12" class="connection-group-chevron" :class="{ collapsed: isGroupCollapsed(group) }" />
              <span class="connection-group-name">{{ group }}</span>
              <small>{{ items.length }}</small>
            </button>
          </h2>
          <template v-if="!isGroupCollapsed(group)">
            <div
              v-for="item in items"
              :key="item.key"
              class="connection-row-shell"
              :class="{ selected: isItemSelected(item) }"
              @contextmenu.prevent.stop="openContextMenu($event, item.kind === 'ssh' && item.sshProfile ? { kind: 'profile', profile: item.sshProfile } : { kind: 'unifiedProfile', item })"
            >
              <button
                type="button"
                class="connection-row has-icon"
                :class="{ selected: isItemSelected(item) }"
                :aria-pressed="isItemSelected(item)"
                @click="selectUnifiedItem(item)"
                @dblclick.prevent="openUnifiedItem(item)"
                @keydown.enter.prevent="openUnifiedItem(item)"
              >
                <span
                  class="state-dot"
                  :class="itemState(item)"
                  role="img"
                  :aria-label="stateLabel(itemState(item))"
                  :title="stateLabel(itemState(item))"
                />
                <span class="connection-type-icon" :class="`kind-${item.iconKind}`" aria-hidden="true">
                  <Server v-if="item.iconKind === 'ssh'" :size="13" />
                  <Monitor v-else-if="item.iconKind === 'vnc'" :size="13" />
                  <MonitorSmartphone v-else-if="item.iconKind === 'rdp'" :size="13" />
                  <FolderLock v-else-if="item.iconKind === 'ftps'" :size="13" />
                  <FolderOpen v-else-if="item.iconKind === 'ftp'" :size="13" />
                  <Terminal v-else-if="item.iconKind === 'telnet'" :size="13" />
                  <Cable v-else-if="item.iconKind === 'serial'" :size="13" />
                  <SquareTerminal v-else :size="13" />
                </span>
                <span class="connection-copy">
                  <span class="connection-name-row">
                    <strong :title="item.name">{{ item.name }}</strong>
                    <span v-if="item.badge" class="connection-proto-badge" :class="item.badgeTone">{{ item.badge }}</span>
                  </span>
                  <small class="mono" :title="item.subtitle">{{ item.subtitle }}</small>
                </span>
              </button>
              <button
                type="button"
                class="connection-favorite-toggle"
                :aria-pressed="item.favorite"
                :aria-label="t(item.favorite ? 'profile.removeFavorite' : 'profile.addFavorite', { name: item.name })"
                :title="t(item.favorite ? 'profile.removeFavorite' : 'profile.addFavorite', { name: item.name })"
                :disabled="connections.saving || remoteDesktop.loading || protocols.loading"
                @click.stop="toggleUnifiedFavorite(item)"
              >
                <Star :size="13" :class="item.favorite ? 'favorite' : 'row-muted'" />
              </button>
            </div>
          </template>
        </section>
      </template>
    </div>
    <div v-else-if="activeMode === 'recent'" class="recent-list">
      <p v-if="recentEntries.length === 0" class="pane-state">{{ t('nav.recentEmpty') }}</p>
      <button v-for="profile in recentEntries" :key="profile.id" type="button" class="recent-row" :disabled="sessions.busy" @click="openProfile(profile)">
        <span
          class="state-dot"
          :class="profileState(profile)"
          role="img"
          :aria-label="stateLabel(profileState(profile))"
          :title="stateLabel(profileState(profile))"
        />
        <span class="recent-copy"><strong :title="profile.name">{{ profile.name }}</strong><small class="mono" :title="`${profile.username}@${profile.host}`">{{ profile.username }}@{{ profile.host }}</small><small>{{ t('nav.recentUsed', { time: recentDate(profile.lastUsedAt) }) }}</small></span>
        <Server :size="11" class="row-muted" />
      </button>
    </div>
    <TunnelsPane v-else-if="activeMode === 'tunnels'" />

    <ConnectionContextMenu
      v-if="contextMenu"
      :target="contextMenu.target"
      :position="contextMenu.position"
      :groups="allAvailableGroups"
      :busy="connections.saving || remoteDesktop.loading || protocols.loading || sessions.busy"
      @close="contextMenu = null"
      @action="handleContextAction"
    />

    <GroupNameDialog
      v-if="groupDialog"
      :title="groupDialog.mode === 'rename'
        ? t('nav.groupRename')
        : groupDialog.mode === 'createAndMove'
          ? t('nav.groupNewAndMoveTitle')
          : t('nav.groupNew')"
      :confirm-label="groupDialog.mode === 'rename'
        ? t('nav.groupRenameAction')
        : groupDialog.mode === 'createAndMove'
          ? t('nav.groupMoveAction')
          : t('nav.groupCreateAction')"
      :initial-value="groupDialog.sourceGroup ?? ''"
      :error-message="groupDialog.errorMessage"
      :busy="connections.saving"
      @close="groupDialog = null"
      @submit="submitGroupDialog"
    />
  </aside>
</template>

<style scoped>
.connections-pane {
  min-width: 0;
  overflow: hidden;
}
.connections-pane.mode-connections {
  grid-template-rows: 32px auto 30px minmax(0, 1fr);
}
.connections-pane.mode-recent,
.connections-pane.mode-tunnels,
.connections-pane.mode-snippets {
  grid-template-rows: 32px 30px minmax(0, 1fr);
}
.pane-search-block {
  display: flex;
  flex-direction: column;
  gap: 6px;
  min-width: 0;
  padding: 6px 8px 7px;
  border-bottom: 1px solid hsl(var(--border-subtle));
}
.pane-search-block .pane-search {
  margin: 0;
  height: 26px;
  min-width: 0;
}
.connection-type-filters {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px;
  min-width: 0;
}
.type-filter-chip {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  flex: 0 0 auto;
  height: 21px;
  padding: 0 6px;
  border-radius: 999px;
  border: 1px solid hsl(var(--border-subtle));
  background: hsl(var(--surface-inset));
  color: hsl(var(--muted-foreground));
  font-size: 0.6875rem;
  font-weight: 500;
  white-space: nowrap;
  cursor: pointer;
  transition:
    color var(--duration-micro) var(--ease-arco),
    background-color var(--duration-micro) var(--ease-arco),
    border-color var(--duration-micro) var(--ease-arco);
}
.type-filter-chip:hover {
  color: hsl(var(--foreground));
  border-color: hsl(var(--border));
}
.type-filter-chip.active {
  color: hsl(var(--primary));
  background: hsl(var(--primary) / 0.14);
  border-color: hsl(var(--primary) / 0.45);
  font-weight: 600;
}
.type-filter-chip small {
  font-size: 0.625rem;
  opacity: 0.85;
}
.connection-row.has-icon {
  grid-template-columns: 8px 22px minmax(0, 1fr);
  gap: 6px;
}
.connection-type-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 22px;
  height: 22px;
  border-radius: 5px;
  flex: 0 0 auto;
  background: hsl(var(--surface-inset));
  color: hsl(var(--muted-foreground));
  border: 1px solid hsl(var(--border-subtle));
}
.connection-type-icon.kind-ssh {
  color: hsl(var(--primary));
  background: hsl(var(--primary) / 0.12);
  border-color: hsl(var(--primary) / 0.28);
}
.connection-type-icon.kind-vnc {
  color: hsl(var(--file-document));
  background: hsl(var(--file-document) / 0.14);
  border-color: hsl(var(--file-document) / 0.3);
}
.connection-type-icon.kind-rdp {
  color: hsl(var(--file-config));
  background: hsl(var(--file-config) / 0.14);
  border-color: hsl(var(--file-config) / 0.3);
}
.connection-type-icon.kind-ftps {
  color: hsl(var(--success));
  background: hsl(var(--success) / 0.14);
  border-color: hsl(var(--success) / 0.3);
}
.connection-type-icon.kind-ftp {
  color: hsl(var(--warning));
  background: hsl(var(--warning) / 0.16);
  border-color: hsl(var(--warning) / 0.35);
}
.connection-type-icon.kind-telnet {
  color: hsl(var(--destructive));
  background: hsl(var(--destructive) / 0.14);
  border-color: hsl(var(--destructive) / 0.32);
}
.connection-type-icon.kind-serial {
  color: hsl(var(--file-symlink));
  background: hsl(var(--file-symlink) / 0.14);
  border-color: hsl(var(--file-symlink) / 0.3);
}
.connection-type-icon.kind-local {
  color: hsl(var(--file-spreadsheet));
  background: hsl(var(--file-spreadsheet) / 0.14);
  border-color: hsl(var(--file-spreadsheet) / 0.3);
}
.recent-list {
  min-height: 0;
  overflow: auto;
  padding: 6px 4px;
}
.recent-row {
  display: grid;
  grid-template-columns: 9px minmax(0, 1fr) 14px;
  align-items: center;
  gap: 8px;
  width: 100%;
  min-height: 46px;
  margin: 2px 0;
  padding: 6px 8px;
  color: inherit;
  text-align: start;
  border: 0;
  border-radius: var(--radius-control);
  background: transparent;
  cursor: pointer;
  transition: background var(--duration-micro) var(--ease-arco);
}
.recent-row:hover,
.recent-row:focus-visible {
  background: hsl(var(--fill-subtle));
}
.recent-row:disabled {
  opacity: .55;
  cursor: wait;
}
.recent-copy {
  display: grid;
  min-width: 0;
  gap: 2px;
}
.recent-copy strong,
.recent-copy small {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.recent-copy strong {
  font-size: 0.8571rem;
  font-weight: 600;
}
.recent-copy small {
  color: hsl(var(--muted-foreground));
  font-size: 0.75rem;
}
.connection-quick-icon {
  justify-self: center;
  color: hsl(var(--muted-foreground));
}
.connection-group-toggle {
  display: flex;
  align-items: center;
  gap: 4px;
  width: 100%;
  height: 100%;
  padding: 0;
  color: inherit;
  font: inherit;
  text-align: start;
  border: 0;
  background: transparent;
  cursor: pointer;
}
.connection-group-toggle:hover,
.connection-group-toggle:focus-visible {
  color: hsl(var(--foreground));
}
.connection-group-name {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.connection-group-chevron {
  flex: 0 0 auto;
  transition: transform var(--duration-micro) var(--ease-arco);
}
.connection-group-chevron.collapsed {
  transform: rotate(-90deg);
}
.connection-name-row {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}
.connection-name-row strong {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.connection-proto-badge {
  flex: 0 0 auto;
  padding: 0 4px;
  border-radius: 3px;
  font-size: 0.65rem;
  font-weight: 600;
  line-height: 1.45;
  background: hsl(var(--muted));
  color: hsl(var(--muted-foreground));
  border: 1px solid hsl(var(--border));
}
.connection-proto-badge.accent {
  background: hsl(var(--primary) / 0.14);
  color: hsl(var(--primary));
  border-color: hsl(var(--primary) / 0.35);
}
.connection-proto-badge.danger {
  background: hsl(var(--destructive) / 0.14);
  color: hsl(var(--destructive));
  border-color: hsl(var(--destructive) / 0.35);
}
.connection-proto-badge.success {
  background: hsl(var(--success) / 0.14);
  color: hsl(var(--success));
  border-color: hsl(var(--success) / 0.35);
}
</style>
