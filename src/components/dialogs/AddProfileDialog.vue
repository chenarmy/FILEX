<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref } from 'vue';
import {
  Cable,
  ChevronDown,
  ChevronUp,
  FolderOpen,
  KeyRound,
  Monitor,
  Plus,
  RefreshCw,
  Server,
  ShieldAlert,
  ShieldCheck,
  SquareTerminal,
  Terminal,
  Trash2,
  X,
} from 'lucide-vue-next';
import { isTauriRuntime } from '@/api/common';
import { selectLocalDirectory } from '@/api/domain/filePickerApi';
import { t } from '@/i18n';
import { selectPrivateKeyFile } from '@/api/domain/connectionsApi';
import { useConnectionsStore } from '@/stores/connections';
import { useKeysStore } from '@/stores/keys';
import { useLocalTerminalsStore } from '@/stores/localTerminals';
import { useProtocolsStore } from '@/stores/protocols';
import { useProxiesStore } from '@/stores/proxies';
import { useRemoteDesktopStore } from '@/stores/remoteDesktop';
import { useSessionsStore } from '@/stores/sessions';
import { type ConnectionFormProtocol, useUiStore } from '@/stores/ui';
import type {
  AppError,
  AuthenticationMethod,
  CreateConnectionProfileInput,
  EnvironmentKind,
  FtpSecurityMode,
  LocalShellKind,
  SerialDataBits,
  SerialFlowControl,
  SerialParity,
  SerialStopBits,
} from '@/types/contracts';

const connections = useConnectionsStore();
const remoteDesktop = useRemoteDesktopStore();
const protocols = useProtocolsStore();
const localTerminals = useLocalTerminalsStore();
const sessions = useSessionsStore();
const keys = useKeysStore();
const proxies = useProxiesStore();
const ui = useUiStore();

const firstField = ref<HTMLInputElement | null>(null);
const filePickerError = ref<AppError | null>(null);
const privateKeyPathMissing = ref(false);

const isEditing = computed(() => Boolean(ui.editingProfileId));
const protocol = ref<ConnectionFormProtocol>(
  ui.editingProfileId ? ui.editingProfileProtocol : ui.defaultProfileProtocol,
);

const editingSshProfile = computed(() =>
  ui.editingProfileId && ui.editingProfileProtocol === 'ssh'
    ? connections.profiles.find((profile) => profile.id === ui.editingProfileId) ?? null
    : null,
);
const editingRdProfile = computed(() =>
  ui.editingProfileId && (ui.editingProfileProtocol === 'vnc' || ui.editingProfileProtocol === 'rdp')
    ? remoteDesktop.profiles.find((profile) => profile.id === ui.editingProfileId) ?? null
    : null,
);
const editingFtpProfile = computed(() =>
  ui.editingProfileId && ui.editingProfileProtocol === 'ftp'
    ? protocols.ftpProfiles.find((profile) => profile.id === ui.editingProfileId) ?? null
    : null,
);
const editingTelnetProfile = computed(() =>
  ui.editingProfileId && ui.editingProfileProtocol === 'telnet'
    ? protocols.telnetProfiles.find((profile) => profile.id === ui.editingProfileId) ?? null
    : null,
);
const editingSerialProfile = computed(() =>
  ui.editingProfileId && ui.editingProfileProtocol === 'serial'
    ? protocols.serialProfiles.find((profile) => profile.id === ui.editingProfileId) ?? null
    : null,
);
const editingLocalProfile = computed(() =>
  ui.editingProfileId && ui.editingProfileProtocol === 'local'
    ? localTerminals.profiles.find((profile) => profile.id === ui.editingProfileId) ?? null
    : null,
);

const privateKeyPathConfirmed = ref(editingSshProfile.value?.authenticationMethod === 'private_key');
const eligibleJumpProfiles = computed(() => connections.profiles.filter((profile) =>
  profile.id !== editingSshProfile.value?.id
  && profile.proxyJumpProfileIds.length === 0
  && !profile.proxyJump?.trim(),
));
const editingProfileUsedAsJump = computed(() => editingSshProfile.value
  ? connections.profiles.some((profile) => profile.proxyJumpProfileIds.includes(editingSshProfile.value!.id))
  : false);

const defaultPorts: Record<ConnectionFormProtocol, number> = {
  ssh: 22,
  vnc: 5900,
  rdp: 3389,
  ftp: 21,
  telnet: 23,
  serial: 22,
  local: 22,
};

function initialHost(): string {
  if (editingSshProfile.value) return editingSshProfile.value.host;
  if (editingRdProfile.value) return editingRdProfile.value.host;
  if (editingFtpProfile.value) return editingFtpProfile.value.host;
  if (editingTelnetProfile.value) return editingTelnetProfile.value.host;
  return protocol.value === 'vnc' ? '127.0.0.1' : '';
}

function initialPort(): number {
  if (editingSshProfile.value) return editingSshProfile.value.port;
  if (editingRdProfile.value) return editingRdProfile.value.port;
  if (editingFtpProfile.value) return editingFtpProfile.value.port;
  if (editingTelnetProfile.value) return editingTelnetProfile.value.port;
  return defaultPorts[protocol.value];
}

function initialName(): string {
  return editingSshProfile.value?.name
    ?? editingRdProfile.value?.name
    ?? editingFtpProfile.value?.name
    ?? editingTelnetProfile.value?.name
    ?? editingSerialProfile.value?.name
    ?? editingLocalProfile.value?.name
    ?? '';
}

function initialGroup(): string {
  return editingSshProfile.value?.group
    ?? editingRdProfile.value?.group
    ?? editingFtpProfile.value?.group
    ?? editingTelnetProfile.value?.group
    ?? editingSerialProfile.value?.group
    ?? editingLocalProfile.value?.group
    ?? ui.defaultProfileGroup
    ?? '未分组';
}

function initialTags(): string {
  const tags = editingSshProfile.value?.tags
    ?? editingRdProfile.value?.tags
    ?? editingFtpProfile.value?.tags
    ?? editingTelnetProfile.value?.tags
    ?? editingSerialProfile.value?.tags
    ?? editingLocalProfile.value?.tags
    ?? [];
  return tags.join(', ');
}

function initialUsername(): string {
  return editingSshProfile.value?.username
    ?? editingRdProfile.value?.username
    ?? editingFtpProfile.value?.username
    ?? '';
}

function initialProxyProfileId(): string {
  return editingSshProfile.value?.proxyProfileId
    ?? editingRdProfile.value?.proxyProfileId
    ?? editingFtpProfile.value?.proxyProfileId
    ?? editingTelnetProfile.value?.proxyProfileId
    ?? '';
}

const form = reactive<{
  name: string;
  group: string;
  host: string;
  port: number;
  username: string;
  environment: EnvironmentKind;
  tags: string;
  authenticationMethod: AuthenticationMethod;
  identityFile: string;
  keyId: string;
  proxyProfileId: string;
  proxyJump: string;
  proxyJumpProfileIds: string[];
  x11Enabled: boolean;
  x11Display: string;
  x11SingleConnection: boolean;
  // Remote Desktop (VNC / RDP)
  domain: string;
  sshRelayProfileId: string;
  allowInsecureDirect: boolean;
  clipboardSync: boolean;
  width: number;
  height: number;
  // FTPS / FTP
  ftpSecurityMode: FtpSecurityMode;
  ftpPassiveMode: boolean;
  // Telnet
  telnetTerminalType: string;
  telnetEncoding: string;
  // Serial
  serialPortName: string;
  serialBaudRate: number;
  serialDataBits: SerialDataBits;
  serialStopBits: SerialStopBits;
  serialParity: SerialParity;
  serialFlowControl: SerialFlowControl;
  serialEncoding: string;
  // Local Terminal
  localShellKind: LocalShellKind | '';
  localWorkingDirectory: string;
}>({
  name: initialName(),
  group: initialGroup(),
  host: initialHost(),
  port: initialPort(),
  username: initialUsername(),
  environment: editingSshProfile.value?.environment ?? 'development',
  tags: initialTags(),
  authenticationMethod: editingSshProfile.value?.authenticationMethod ?? 'password',
  identityFile: editingSshProfile.value?.identityFile ?? '',
  keyId: editingSshProfile.value?.keyId ?? '',
  proxyProfileId: initialProxyProfileId(),
  proxyJump: editingSshProfile.value?.proxyJump ?? '',
  proxyJumpProfileIds: [...(editingSshProfile.value?.proxyJumpProfileIds ?? [])],
  x11Enabled: editingSshProfile.value?.x11Forwarding?.enabled ?? false,
  x11Display: editingSshProfile.value?.x11Forwarding?.display ?? '',
  x11SingleConnection: editingSshProfile.value?.x11Forwarding?.singleConnection ?? false,
  domain: editingRdProfile.value?.domain ?? '',
  sshRelayProfileId: editingRdProfile.value?.sshRelayProfileId ?? '',
  allowInsecureDirect: editingRdProfile.value?.allowInsecureDirect ?? false,
  clipboardSync: editingRdProfile.value?.clipboardSync ?? false,
  width: editingRdProfile.value?.width ?? 1280,
  height: editingRdProfile.value?.height ?? 800,
  ftpSecurityMode: editingFtpProfile.value?.securityMode ?? 'explicit_tls',
  ftpPassiveMode: editingFtpProfile.value?.passiveMode ?? true,
  telnetTerminalType: editingTelnetProfile.value?.terminalType ?? 'xterm-256color',
  telnetEncoding: editingTelnetProfile.value?.encoding ?? 'utf-8',
  serialPortName: editingSerialProfile.value?.portName ?? '',
  serialBaudRate: editingSerialProfile.value?.baudRate ?? 115200,
  serialDataBits: editingSerialProfile.value?.dataBits ?? 'eight',
  serialStopBits: editingSerialProfile.value?.stopBits ?? 'one',
  serialParity: editingSerialProfile.value?.parity ?? 'none',
  serialFlowControl: editingSerialProfile.value?.flowControl ?? 'none',
  serialEncoding: editingSerialProfile.value?.encoding ?? 'utf-8',
  localShellKind: editingLocalProfile.value?.shellKind ?? '',
  localWorkingDirectory: editingLocalProfile.value?.workingDirectory ?? '',
});

const protocolTabs: Array<{ id: ConnectionFormProtocol; labelKey: Parameters<typeof t>[0] }> = [
  { id: 'ssh', labelKey: 'profile.protocolSsh' },
  { id: 'vnc', labelKey: 'profile.protocolVnc' },
  { id: 'rdp', labelKey: 'profile.protocolRdp' },
  { id: 'ftp', labelKey: 'profile.protocolFtp' },
  { id: 'telnet', labelKey: 'profile.protocolTelnet' },
  { id: 'serial', labelKey: 'profile.protocolSerial' },
  { id: 'local', labelKey: 'profile.protocolLocal' },
];
const desktopAvailable = computed(() => isTauriRuntime());
const fallbackLocalShells: Array<{ kind: LocalShellKind; label: string }> = [
  { kind: 'windows_power_shell', label: 'Windows PowerShell' },
  { kind: 'power_shell_core', label: 'PowerShell (pwsh)' },
  { kind: 'cmd', label: 'Command Prompt (cmd)' },
  { kind: 'bash', label: 'Bash' },
  { kind: 'zsh', label: 'Zsh' },
  { kind: 'fish', label: 'Fish' },
  { kind: 'sh', label: 'POSIX sh' },
];

const selectedCentralKey = computed(() =>
  keys.entries.find((entry) => entry.id === form.keyId) ?? null,
);
const hasJumpConfiguration = computed(() =>
  form.proxyJumpProfileIds.length > 0 || Boolean(form.proxyJump.trim()),
);
const hasOutboundProxy = computed(() => Boolean(form.proxyProfileId.trim()));

const isSaving = computed(() => connections.saving || remoteDesktop.loading || protocols.loading);
const fieldError = computed(() => (protocol.value === 'ssh' ? (connections.error?.field ?? null) : null));
const activeErrorMessage = computed(() => {
  if (protocol.value === 'ssh') {
    return connections.error ? t(connections.error.messageKey as Parameters<typeof t>[0]) : '';
  }
  if (protocol.value === 'vnc' || protocol.value === 'rdp') {
    return remoteDesktop.lastError ? t(remoteDesktop.lastError as Parameters<typeof t>[0]) : '';
  }
  if (protocol.value === 'local') {
    return localTerminals.lastError ? t(localTerminals.lastError as Parameters<typeof t>[0]) : '';
  }
  return protocols.lastError ? t(protocols.lastError as Parameters<typeof t>[0]) : '';
});
const filePickerErrorMessage = computed(() => filePickerError.value
  ? t(filePickerError.value.messageKey as Parameters<typeof t>[0])
  : '');

function selectProtocol(next: ConnectionFormProtocol): void {
  if (isEditing.value || protocol.value === next) return;
  const previousDefault = protocol.value === 'ftp' && form.ftpSecurityMode === 'implicit_tls'
    ? 990
    : defaultPorts[protocol.value];
  const wasDefaultHost = protocol.value === 'vnc' && form.host === '127.0.0.1';
  protocol.value = next;

  if (next === 'ftp') {
    if (form.port === previousDefault || Object.values(defaultPorts).includes(form.port)) {
      form.port = form.ftpSecurityMode === 'implicit_tls' ? 990 : 21;
    }
  } else if (next !== 'serial' && next !== 'local') {
    if (form.port === previousDefault || Object.values(defaultPorts).includes(form.port) || form.port === 990) {
      form.port = defaultPorts[next];
    }
  }

  if (next === 'vnc' && !form.host.trim()) {
    form.host = '127.0.0.1';
  } else if (wasDefaultHost && next !== 'vnc') {
    form.host = '';
  }

  if (next === 'serial') {
    void protocols.refreshSerialPorts();
  } else if (next === 'local' && desktopAvailable.value && sessions.localShellOptions.length === 0) {
    void sessions.loadLocalShellOptions();
  }
}

async function browseLocalDirectory(): Promise<void> {
  if (!desktopAvailable.value) return;
  const result = await selectLocalDirectory(t('localTerminal.chooseDirectory'));
  if (result.ok && result.data) {
    form.localWorkingDirectory = result.data;
  }
}

function onFtpSecurityChange(): void {
  if (!isEditing.value) {
    form.port = form.ftpSecurityMode === 'implicit_tls' ? 990 : 21;
  }
}

function onKeydown(event: KeyboardEvent): void {
  if (event.key === 'Escape') close();
}

onMounted(async () => {
  window.addEventListener('keydown', onKeydown);
  const loaders: Array<Promise<unknown>> = [keys.refresh(), proxies.refresh()];
  if (protocol.value === 'serial') {
    loaders.push(protocols.refreshSerialPorts());
  } else if (protocol.value === 'local' && desktopAvailable.value && sessions.localShellOptions.length === 0) {
    loaders.push(sessions.loadLocalShellOptions());
  }
  await Promise.all(loaders);
  await nextTick();
  firstField.value?.focus();
});

onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKeydown);
});

function close(): void {
  if (!isSaving.value) ui.closeAddProfile();
}

async function choosePrivateKeyFile(): Promise<void> {
  filePickerError.value = null;
  const selected = await selectPrivateKeyFile(t('profile.keyFilePickerTitle'));
  if (!selected.ok) {
    filePickerError.value = selected.error;
    return;
  }
  if (selected.data) {
    form.identityFile = selected.data;
    privateKeyPathConfirmed.value = true;
    privateKeyPathMissing.value = false;
  }
}

function addJumpProfile(): void {
  if (editingProfileUsedAsJump.value || hasOutboundProxy.value || form.proxyJumpProfileIds.length >= 4) return;
  const available = eligibleJumpProfiles.value.find((profile) => !form.proxyJumpProfileIds.includes(profile.id));
  if (available) form.proxyJumpProfileIds.push(available.id);
}

function removeJumpProfile(index: number): void {
  form.proxyJumpProfileIds.splice(index, 1);
}

function moveJumpProfile(index: number, offset: -1 | 1): void {
  const target = index + offset;
  if (target < 0 || target >= form.proxyJumpProfileIds.length) return;
  const [profileId] = form.proxyJumpProfileIds.splice(index, 1);
  if (profileId) form.proxyJumpProfileIds.splice(target, 0, profileId);
}

function parsedTags(): string[] {
  return form.tags.split(',').map((tag) => tag.trim()).filter(Boolean);
}

async function submit(): Promise<void> {
  if (protocol.value === 'ssh') {
    if (
      form.authenticationMethod === 'private_key'
      && !form.keyId.trim()
      && (!form.identityFile.trim() || !privateKeyPathConfirmed.value)
    ) {
      privateKeyPathMissing.value = true;
      return;
    }
    privateKeyPathMissing.value = false;
    const input: CreateConnectionProfileInput = {
      name: form.name,
      group: form.group,
      host: form.host,
      port: Number(form.port),
      username: form.username,
      environment: form.environment,
      tags: parsedTags(),
      authenticationMethod: form.authenticationMethod,
      identityFile: form.keyId.trim() ? null : form.identityFile.trim() || null,
      keyId: form.authenticationMethod === 'private_key' ? (form.keyId.trim() || null) : null,
      proxyProfileId: form.proxyProfileId.trim() || null,
      proxyJump: form.proxyJump.trim() || null,
      proxyJumpProfileIds: [...form.proxyJumpProfileIds],
      x11Forwarding: form.x11Enabled
        ? {
            enabled: true,
            display: form.x11Display.trim() || null,
            singleConnection: form.x11SingleConnection,
          }
        : null,
    };
    const saved = editingSshProfile.value
      ? await connections.update(editingSshProfile.value.id, { ...input, favorite: editingSshProfile.value.favorite })
      : await connections.create(input);
    if (saved) {
      ui.closeAddProfile();
      ui.notify(t('profile.saved'));
    }
    return;
  }

  if (protocol.value === 'vnc' || protocol.value === 'rdp') {
    const input = {
      name: form.name.trim(),
      group: form.group.trim() || '未分组',
      protocol: protocol.value,
      host: form.host.trim(),
      port: Number(form.port),
      username: form.username.trim(),
      domain: protocol.value === 'rdp' ? (form.domain.trim() || null) : null,
      sshRelayProfileId: form.sshRelayProfileId || null,
      proxyProfileId: form.proxyProfileId || null,
      allowInsecureDirect: form.allowInsecureDirect,
      clipboardSync: form.clipboardSync,
      width: Number(form.width),
      height: Number(form.height),
      tags: parsedTags(),
    };
    const saved = editingRdProfile.value
      ? await remoteDesktop.updateProfile(editingRdProfile.value.id, { ...input, favorite: editingRdProfile.value.favorite })
      : await remoteDesktop.createProfile(input);
    if (saved) {
      ui.closeAddProfile();
      ui.notify(t('profile.saved'));
    }
    return;
  }

  if (protocol.value === 'ftp') {
    const input = {
      name: form.name.trim(),
      group: form.group.trim() || '未分组',
      host: form.host.trim(),
      port: Number(form.port),
      username: form.username.trim(),
      securityMode: form.ftpSecurityMode,
      passiveMode: form.ftpPassiveMode,
      proxyProfileId: form.proxyProfileId || null,
      tags: parsedTags(),
    };
    const saved = await protocols.saveFtpProfile(
      editingFtpProfile.value ? { ...input, favorite: editingFtpProfile.value.favorite } : input,
      editingFtpProfile.value?.id,
    );
    if (saved) {
      ui.closeAddProfile();
      ui.notify(t('profile.saved'));
    }
    return;
  }

  if (protocol.value === 'telnet') {
    const input = {
      name: form.name.trim(),
      group: form.group.trim() || '未分组',
      host: form.host.trim(),
      port: Number(form.port),
      proxyProfileId: form.proxyProfileId || null,
      terminalType: form.telnetTerminalType.trim() || 'xterm-256color',
      encoding: form.telnetEncoding,
      tags: parsedTags(),
    };
    const saved = await protocols.saveTelnetProfile(
      editingTelnetProfile.value ? { ...input, favorite: editingTelnetProfile.value.favorite } : input,
      editingTelnetProfile.value?.id,
    );
    if (saved) {
      ui.closeAddProfile();
      ui.notify(t('profile.saved'));
    }
    return;
  }

  if (protocol.value === 'local') {
    const localInput = {
      name: form.name.trim(),
      group: form.group.trim() || '未分组',
      shellKind: form.localShellKind || null,
      workingDirectory: form.localWorkingDirectory.trim() || null,
      tags: parsedTags(),
    };
    const saved = editingLocalProfile.value
      ? localTerminals.updateProfile(editingLocalProfile.value.id, { ...localInput, favorite: editingLocalProfile.value.favorite })
      : localTerminals.createProfile(localInput);
    if (saved) {
      ui.closeAddProfile();
      ui.notify(t('profile.saved'));
    }
    return;
  }

  const serialInput = {
    name: form.name.trim(),
    group: form.group.trim() || '未分组',
    portName: form.serialPortName.trim(),
    baudRate: Number(form.serialBaudRate),
    dataBits: form.serialDataBits,
    stopBits: form.serialStopBits,
    parity: form.serialParity,
    flowControl: form.serialFlowControl,
    encoding: form.serialEncoding,
    tags: parsedTags(),
  };
  const saved = await protocols.saveSerialProfile(
    editingSerialProfile.value ? { ...serialInput, favorite: editingSerialProfile.value.favorite } : serialInput,
    editingSerialProfile.value?.id,
  );
  if (saved) {
    ui.closeAddProfile();
    ui.notify(t('profile.saved'));
  }
}
</script>

<template>
  <div class="dialog-layer" @mousedown.self="close" @keydown.esc="close">
    <form class="dialog profile-dialog" role="dialog" aria-modal="true" aria-labelledby="profile-dialog-title" @submit.prevent="submit">
      <header class="dialog-header">
        <div>
          <Monitor v-if="protocol === 'vnc' || protocol === 'rdp'" :size="15" />
          <FolderOpen v-else-if="protocol === 'ftp'" :size="15" />
          <Terminal v-else-if="protocol === 'telnet'" :size="15" />
          <Cable v-else-if="protocol === 'serial'" :size="15" />
          <SquareTerminal v-else-if="protocol === 'local'" :size="15" />
          <Server v-else :size="15" />
          <strong id="profile-dialog-title">{{ isEditing ? t('profile.editDialogTitle') : t('profile.dialogTitle') }}</strong>
        </div>
        <button type="button" class="icon-button" aria-label="Close" @click="close"><X :size="14" /></button>
      </header>

      <div class="protocol-selector-bar">
        <div class="protocol-selector" role="tablist" :aria-label="t('profile.protocol')">
          <button
            v-for="tab in protocolTabs"
            :key="tab.id"
            type="button"
            role="tab"
            class="protocol-pill"
            :class="{ active: protocol === tab.id }"
            :aria-selected="protocol === tab.id"
            :disabled="isEditing && protocol !== tab.id"
            @click="selectProtocol(tab.id)"
          >
            <Server v-if="tab.id === 'ssh'" :size="13" />
            <Monitor v-else-if="tab.id === 'vnc' || tab.id === 'rdp'" :size="13" />
            <FolderOpen v-else-if="tab.id === 'ftp'" :size="13" />
            <Terminal v-else-if="tab.id === 'telnet'" :size="13" />
            <Cable v-else-if="tab.id === 'serial'" :size="13" />
            <SquareTerminal v-else :size="13" />
            <span>{{ t(tab.labelKey) }}</span>
          </button>
        </div>
      </div>

      <div class="dialog-body">
        <div v-if="protocol === 'telnet'" class="dialog-note danger">
          <ShieldAlert :size="15" />
          <span>{{ t('protocols.telnetUnencryptedNote') }}</span>
        </div>
        <div v-else-if="protocol === 'local'" class="dialog-note">
          <ShieldCheck :size="15" />
          <span>{{ t('localTerminal.scopeNotice') }}</span>
        </div>
        <div v-else class="dialog-note">
          <ShieldCheck :size="15" />
          <span>{{ t('profile.dialogDescription') }}</span>
        </div>

        <div class="form-grid">
          <label class="field full">
            <span>{{ t('profile.name') }}</span>
            <input ref="firstField" v-model="form.name" :aria-invalid="fieldError === 'name'" :required="protocol !== 'ssh'" autocomplete="off">
          </label>

          <!-- SSH -->
          <template v-if="protocol === 'ssh'">
            <label class="field">
              <span>{{ t('profile.host') }}</span>
              <input v-model="form.host" :aria-invalid="fieldError === 'host'" autocomplete="off" spellcheck="false">
            </label>
            <label class="field">
              <span>{{ t('profile.authentication') }}</span>
              <select v-model="form.authenticationMethod">
                <option value="password">{{ t('profile.authPassword') }}</option>
                <option value="private_key">{{ t('profile.authPrivateKey') }}</option>
                <option value="agent">{{ t('profile.authAgent') }}</option>
              </select>
              <small class="field-hint">{{ t('profile.authMethodsHint') }}</small>
            </label>
            <div v-if="form.authenticationMethod === 'private_key'" class="field full">
              <label class="field-label" for="profile-central-key">{{ t('profile.centralKeyLabel') }}</label>
              <select
                id="profile-central-key"
                v-model="form.keyId"
                :disabled="isSaving"
                @change="privateKeyPathMissing = false"
              >
                <option value="">{{ t('profile.centralKeyPlaceholder') }}</option>
                <option v-for="entry in keys.entries" :key="entry.id" :value="entry.id">
                  {{ entry.label }} — {{ entry.algorithm }} ({{ entry.fingerprintSha256 }})
                </option>
              </select>
              <small v-if="selectedCentralKey" class="field-hint">
                {{
                  t('profile.centralKeySelectedHint', {
                    label: selectedCentralKey.label,
                    algorithm: selectedCentralKey.algorithm,
                    fingerprint: selectedCentralKey.fingerprintSha256,
                  })
                }}
              </small>
              <template v-else>
                <label class="field-label" for="profile-identity-file">{{ t('profile.identityFile') }}</label>
                <div class="field-with-action">
                  <input id="profile-identity-file" v-model="form.identityFile" :aria-invalid="fieldError === 'identityFile' || privateKeyPathMissing" readonly autocomplete="off" spellcheck="false">
                  <button type="button" class="button" :disabled="isSaving" @click="choosePrivateKeyFile">
                    <KeyRound :size="13" />{{ t('profile.chooseKeyFile') }}
                  </button>
                </div>
                <small class="field-hint">{{ t('profile.identityFileHint') }}</small>
                <small v-if="privateKeyPathMissing" class="form-error" role="alert">{{ t('profile.privateKeyPathRequired') }}</small>
              </template>
            </div>
            <label v-else-if="form.identityFile" class="field full">
              <span>{{ t('profile.identityFileIgnored') }}</span>
              <input v-model="form.identityFile" readonly autocomplete="off" spellcheck="false">
              <small class="warning-text">{{ t('profile.identityFileIgnoredHint') }}</small>
            </label>
            <label class="field full">
              <span>{{ t('profile.outboundProxyLabel') }}</span>
              <select
                v-model="form.proxyProfileId"
                :aria-invalid="fieldError === 'proxyProfileId'"
                :disabled="isSaving || hasJumpConfiguration"
              >
                <option value="">{{ t('profile.outboundProxyPlaceholder') }}</option>
                <option v-for="proxy in proxies.entries" :key="proxy.id" :value="proxy.id">
                  {{ proxy.label }} — {{ proxy.kind === 'socks5' ? 'SOCKS5' : 'HTTP CONNECT' }} ({{ proxy.host }}:{{ proxy.port }})
                </option>
              </select>
              <small v-if="hasJumpConfiguration" class="warning-text">{{ t('profile.outboundProxyConflictHint') }}</small>
            </label>
            <div class="field full jump-route-field">
              <label class="field-label" for="profile-proxy-jump-source">{{ t('profile.proxyJump') }}</label>
              <input id="profile-proxy-jump-source" v-model="form.proxyJump" :disabled="hasOutboundProxy" autocomplete="off" spellcheck="false" placeholder="bastion or user@host:22">
              <small v-if="hasOutboundProxy" class="warning-text">{{ t('profile.proxyJumpConflictWithOutboundHint') }}</small>
              <small v-else class="field-hint">{{ t('profile.proxyJumpSourceHint') }}</small>
              <small v-if="form.proxyJump.trim() && form.proxyJumpProfileIds.length === 0" class="warning-text">
                {{ t('profile.proxyJumpMapRequired') }}
              </small>
              <small v-if="editingProfileUsedAsJump" class="warning-text">{{ t('profile.proxyJumpUsedAsJumpHint') }}</small>
              <div v-if="form.proxyJumpProfileIds.length" class="jump-route-list">
                <div v-for="(profileId, index) in form.proxyJumpProfileIds" :key="`${profileId}-${index}`" class="jump-route-row">
                  <span class="jump-route-index">{{ index + 1 }}</span>
                  <select v-model="form.proxyJumpProfileIds[index]" :aria-label="t('profile.jumpHostNumber', { index: index + 1 })">
                    <option value="" disabled>{{ t('profile.selectJumpProfile') }}</option>
                    <option
                      v-for="item in eligibleJumpProfiles"
                      :key="item.id"
                      :value="item.id"
                      :disabled="item.id !== profileId && form.proxyJumpProfileIds.includes(item.id)"
                    >
                      {{ item.name }} — {{ item.username }}@{{ item.host }}:{{ item.port }}
                    </option>
                  </select>
                  <button type="button" class="icon-button" :aria-label="t('profile.moveJumpHostUp')" :disabled="index === 0" @click="moveJumpProfile(index, -1)">
                    <ChevronUp :size="13" />
                  </button>
                  <button type="button" class="icon-button" :aria-label="t('profile.moveJumpHostDown')" :disabled="index === form.proxyJumpProfileIds.length - 1" @click="moveJumpProfile(index, 1)">
                    <ChevronDown :size="13" />
                  </button>
                  <button type="button" class="icon-button danger" :aria-label="t('profile.removeJumpHost')" @click="removeJumpProfile(index)">
                    <Trash2 :size="13" />
                  </button>
                </div>
              </div>
              <button type="button" class="button jump-route-add" :disabled="editingProfileUsedAsJump || hasOutboundProxy || form.proxyJumpProfileIds.length >= 4 || eligibleJumpProfiles.length <= form.proxyJumpProfileIds.length" @click="addJumpProfile">
                <Plus :size="13" />{{ t('profile.addJumpHost') }}
              </button>
            </div>
            <label class="field port-field">
              <span>{{ t('profile.port') }}</span>
              <input v-model.number="form.port" type="number" min="1" max="65535" :aria-invalid="fieldError === 'port'">
            </label>
            <label class="field">
              <span>{{ t('profile.username') }}</span>
              <input v-model="form.username" :aria-invalid="fieldError === 'username'" autocomplete="username">
            </label>
            <label class="field">
              <span>{{ t('profile.group') }}</span>
              <input v-model="form.group" list="connection-group-suggestions" autocomplete="off">
            </label>
            <label class="field">
              <span>{{ t('profile.environment') }}</span>
              <select v-model="form.environment">
                <option value="production">{{ t('profile.production') }}</option>
                <option value="staging">{{ t('profile.staging') }}</option>
                <option value="development">{{ t('profile.development') }}</option>
              </select>
            </label>
            <label class="field full">
              <span>{{ t('profile.tags') }}</span>
              <input v-model="form.tags" placeholder="api, primary" autocomplete="off">
            </label>
            <div class="field full">
              <label class="profile-checkbox-row">
                <input v-model="form.x11Enabled" type="checkbox">
                <span>{{ t('profile.x11ForwardingEnable') }}</span>
              </label>
              <small class="field-hint">{{ t('profile.x11ForwardingHint') }}</small>
            </div>
            <template v-if="form.x11Enabled">
              <label class="field">
                <span>{{ t('profile.x11Display') }}</span>
                <input v-model="form.x11Display" placeholder=":0" autocomplete="off" spellcheck="false">
              </label>
              <div class="field profile-checkbox-end">
                <label class="profile-checkbox-row">
                  <input v-model="form.x11SingleConnection" type="checkbox">
                  <span>{{ t('profile.x11SingleConnection') }}</span>
                </label>
              </div>
            </template>
          </template>

          <!-- VNC / RDP -->
          <template v-else-if="protocol === 'vnc' || protocol === 'rdp'">
            <label class="field">
              <span>{{ t('profile.host') }}</span>
              <input v-model="form.host" required autocomplete="off" spellcheck="false">
            </label>
            <label class="field">
              <span>{{ t('profile.port') }}</span>
              <input v-model.number="form.port" type="number" min="1" max="65535" required>
            </label>
            <label class="field" :class="{ full: protocol !== 'rdp' }">
              <span>{{ t('profile.username') }}</span>
              <input v-model="form.username" autocomplete="off">
            </label>
            <label v-if="protocol === 'rdp'" class="field">
              <span>{{ t('remoteDesktop.domain') }}</span>
              <input v-model="form.domain" autocomplete="off">
            </label>
            <label class="field full">
              <span>{{ t('remoteDesktop.sshRelay') }}</span>
              <select v-model="form.sshRelayProfileId">
                <option value="">{{ t('remoteDesktop.directConnection') }}</option>
                <option v-for="ssh in connections.profiles" :key="ssh.id" :value="ssh.id">
                  {{ ssh.name }} ({{ ssh.username }}@{{ ssh.host }}:{{ ssh.port }})
                </option>
              </select>
              <small class="field-hint">{{ t('remoteDesktop.sshRelayHint') }}</small>
            </label>
            <label class="field">
              <span>{{ t('remoteDesktop.width') }}</span>
              <input v-model.number="form.width" type="number" min="320" max="4096">
            </label>
            <label class="field">
              <span>{{ t('remoteDesktop.height') }}</span>
              <input v-model.number="form.height" type="number" min="240" max="4096">
            </label>
            <label class="field">
              <span>{{ t('profile.group') }}</span>
              <input v-model="form.group" list="connection-group-suggestions" autocomplete="off">
            </label>
            <label class="field">
              <span>{{ t('profile.tags') }}</span>
              <input v-model="form.tags" placeholder="desktop, ops" autocomplete="off">
            </label>
            <div class="field full">
              <label class="profile-checkbox-row">
                <input v-model="form.clipboardSync" type="checkbox">
                <span>{{ t('remoteDesktop.enableClipboardSync') }}</span>
              </label>
            </div>
          </template>

          <!-- FTPS / FTP -->
          <template v-else-if="protocol === 'ftp'">
            <label class="field full">
              <span>{{ t('protocols.ftpSecurity') }}</span>
              <select v-model="form.ftpSecurityMode" @change="onFtpSecurityChange">
                <option value="explicit_tls">{{ t('protocols.ftpExplicitTls') }}</option>
                <option value="implicit_tls">{{ t('protocols.ftpImplicitTls') }}</option>
                <option value="plain_insecure">{{ t('protocols.ftpPlainInsecure') }}</option>
              </select>
            </label>
            <label class="field">
              <span>{{ t('profile.host') }}</span>
              <input v-model="form.host" required autocomplete="off" spellcheck="false">
            </label>
            <label class="field">
              <span>{{ t('profile.port') }}</span>
              <input v-model.number="form.port" type="number" min="1" max="65535" required>
            </label>
            <label class="field">
              <span>{{ t('profile.username') }}</span>
              <input v-model="form.username" required autocomplete="off">
            </label>
            <label class="field">
              <span>{{ t('profile.outboundProxyLabel') }}</span>
              <select v-model="form.proxyProfileId">
                <option value="">{{ t('profile.outboundProxyPlaceholder') }}</option>
                <option v-for="proxy in proxies.entries" :key="proxy.id" :value="proxy.id">
                  {{ proxy.label }}
                </option>
              </select>
            </label>
            <label class="field">
              <span>{{ t('profile.group') }}</span>
              <input v-model="form.group" list="connection-group-suggestions" autocomplete="off">
            </label>
            <label class="field">
              <span>{{ t('profile.tags') }}</span>
              <input v-model="form.tags" placeholder="files, release" autocomplete="off">
            </label>
            <div class="field full">
              <label class="profile-checkbox-row">
                <input v-model="form.ftpPassiveMode" type="checkbox">
                <span>{{ t('protocols.passiveMode') }}</span>
              </label>
            </div>
          </template>

          <!-- Telnet -->
          <template v-else-if="protocol === 'telnet'">
            <label class="field">
              <span>{{ t('profile.host') }}</span>
              <input v-model="form.host" required autocomplete="off" spellcheck="false">
            </label>
            <label class="field">
              <span>{{ t('profile.port') }}</span>
              <input v-model.number="form.port" type="number" min="1" max="65535" required>
            </label>
            <label class="field">
              <span>{{ t('protocols.terminalType') }}</span>
              <input v-model="form.telnetTerminalType" autocomplete="off">
            </label>
            <label class="field">
              <span>{{ t('profile.outboundProxyLabel') }}</span>
              <select v-model="form.proxyProfileId">
                <option value="">{{ t('profile.outboundProxyPlaceholder') }}</option>
                <option v-for="proxy in proxies.entries" :key="proxy.id" :value="proxy.id">
                  {{ proxy.label }}
                </option>
              </select>
            </label>
            <label class="field">
              <span>{{ t('profile.group') }}</span>
              <input v-model="form.group" list="connection-group-suggestions" autocomplete="off">
            </label>
            <label class="field">
              <span>{{ t('profile.tags') }}</span>
              <input v-model="form.tags" placeholder="switch, legacy" autocomplete="off">
            </label>
          </template>

          <!-- Local Terminal -->
          <template v-else-if="protocol === 'local'">
            <label class="field full">
              <span>{{ t('localTerminal.shellLabel') }}</span>
              <select v-model="form.localShellKind">
                <option value="">{{ t('localTerminal.defaultShellOption') }}</option>
                <template v-if="sessions.localShellOptions.length > 0">
                  <option
                    v-for="option in sessions.localShellOptions"
                    :key="option.kind"
                    :value="option.kind"
                  >
                    {{ option.label }} ({{ option.executablePath }})
                  </option>
                </template>
                <template v-else>
                  <option v-for="option in fallbackLocalShells" :key="option.kind" :value="option.kind">
                    {{ option.label }}
                  </option>
                </template>
              </select>
            </label>
            <div class="field full">
              <label class="field-label" for="profile-local-cwd">{{ t('localTerminal.directoryLabel') }}</label>
              <div class="field-with-action">
                <input
                  id="profile-local-cwd"
                  v-model="form.localWorkingDirectory"
                  type="text"
                  :placeholder="t('localTerminal.directoryPlaceholder')"
                  autocomplete="off"
                  spellcheck="false"
                >
                <button
                  type="button"
                  class="button"
                  :disabled="!desktopAvailable"
                  @click="browseLocalDirectory"
                >
                  <FolderOpen :size="13" />{{ t('localTerminal.browse') }}
                </button>
              </div>
            </div>
            <label class="field">
              <span>{{ t('profile.group') }}</span>
              <input v-model="form.group" list="connection-group-suggestions" autocomplete="off">
            </label>
            <label class="field">
              <span>{{ t('profile.tags') }}</span>
              <input v-model="form.tags" placeholder="local, dev" autocomplete="off">
            </label>
          </template>

          <!-- Serial -->
          <template v-else>
            <div class="field full">
              <label class="field-label" for="profile-serial-port">{{ t('protocols.serialPort') }}</label>
              <div class="field-with-action">
                <input
                  id="profile-serial-port"
                  v-model="form.serialPortName"
                  list="serial-port-options"
                  required
                  autocomplete="off"
                  spellcheck="false"
                  placeholder="COM3 / /dev/ttyUSB0"
                >
                <button type="button" class="button" :title="t('common.refresh')" @click="protocols.refreshSerialPorts()">
                  <RefreshCw :size="13" />{{ t('common.refresh') }}
                </button>
              </div>
              <datalist id="serial-port-options">
                <option v-for="item in protocols.serialPorts" :key="item.portName" :value="item.portName">
                  {{ item.description ?? item.portName }}
                </option>
              </datalist>
            </div>
            <label class="field">
              <span>{{ t('protocols.baudRate') }}</span>
              <select v-model.number="form.serialBaudRate">
                <option :value="9600">9600</option>
                <option :value="19200">19200</option>
                <option :value="38400">38400</option>
                <option :value="57600">57600</option>
                <option :value="115200">115200</option>
                <option :value="230400">230400</option>
              </select>
            </label>
            <label class="field">
              <span>{{ t('protocols.dataBits') }}</span>
              <select v-model="form.serialDataBits">
                <option value="eight">8</option>
                <option value="seven">7</option>
                <option value="six">6</option>
                <option value="five">5</option>
              </select>
            </label>
            <label class="field">
              <span>{{ t('protocols.stopBits') }}</span>
              <select v-model="form.serialStopBits">
                <option value="one">1</option>
                <option value="two">2</option>
              </select>
            </label>
            <label class="field">
              <span>{{ t('protocols.parity') }}</span>
              <select v-model="form.serialParity">
                <option value="none">None</option>
                <option value="odd">Odd</option>
                <option value="even">Even</option>
              </select>
            </label>
            <label class="field full">
              <span>{{ t('protocols.flowControl') }}</span>
              <select v-model="form.serialFlowControl">
                <option value="none">None</option>
                <option value="hardware">RTS/CTS</option>
                <option value="software">XON/XOFF</option>
              </select>
            </label>
            <label class="field">
              <span>{{ t('profile.group') }}</span>
              <input v-model="form.group" list="connection-group-suggestions" autocomplete="off">
            </label>
            <label class="field">
              <span>{{ t('profile.tags') }}</span>
              <input v-model="form.tags" placeholder="console, uart" autocomplete="off">
            </label>
          </template>
        </div>

        <datalist id="connection-group-suggestions">
          <option v-for="groupName in connections.allGroupNames" :key="groupName" :value="groupName" />
        </datalist>

        <p v-if="filePickerError" class="form-error" role="alert">{{ filePickerErrorMessage }}</p>
        <p v-if="activeErrorMessage" class="form-error" role="alert">{{ activeErrorMessage }}</p>
      </div>

      <footer class="dialog-footer">
        <button type="button" class="button" @click="close">{{ t('profile.cancel') }}</button>
        <button type="submit" class="button primary" :disabled="isSaving">
          {{ isSaving ? t('profile.saving') : t('profile.save') }}
        </button>
      </footer>
    </form>
  </div>
</template>

<style scoped>
.profile-dialog {
  grid-template-rows: 46px auto minmax(0, 1fr) 52px;
}
.protocol-selector-bar {
  padding: 10px 22px;
  border-bottom: 1px solid hsl(var(--border-subtle));
  background: hsl(var(--card));
}
.protocol-selector {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 6px;
  padding: 5px;
  border-radius: var(--radius-card);
  border: 1px solid hsl(var(--border));
  background: hsl(var(--surface-inset));
}
.protocol-pill {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  min-width: 0;
  height: 30px;
  padding: 0 10px;
  border-radius: var(--radius);
  border: 1px solid transparent;
  background: transparent;
  color: hsl(var(--text-secondary, var(--muted-foreground)));
  font-size: 0.8125rem;
  font-weight: 500;
  white-space: nowrap;
  cursor: pointer;
  transition:
    color var(--duration-micro) var(--ease-arco),
    background-color var(--duration-micro) var(--ease-arco),
    border-color var(--duration-micro) var(--ease-arco);
}
.protocol-pill:hover:not(:disabled):not(.active) {
  color: hsl(var(--foreground));
  background: hsl(var(--card));
  border-color: hsl(var(--border-subtle));
}
.protocol-pill.active {
  color: hsl(var(--primary));
  background: hsl(var(--primary) / 0.14);
  border-color: hsl(var(--primary) / 0.55);
  font-weight: 600;
}
.protocol-pill:disabled {
  opacity: 0.4;
  cursor: not-allowed;
}
@media (max-width: 540px) {
  .protocol-selector {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}
.profile-checkbox-row {
  display: inline-flex;
  flex-direction: row;
  align-items: center;
  gap: 8px;
  color: hsl(var(--foreground));
  font-size: 0.8571rem;
  font-weight: 500;
  cursor: pointer;
}
.profile-checkbox-row input[type='checkbox'] {
  width: 15px;
  height: 15px;
  min-height: 15px;
  flex: 0 0 auto;
  margin: 0;
}
.profile-checkbox-end {
  align-self: end;
  padding-bottom: 6px;
}
</style>
