<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref } from 'vue';
import { Cable, FolderOpen, Play, Plus, RefreshCw, ShieldAlert, ShieldCheck, Terminal, Trash2, X } from 'lucide-vue-next';
import { t } from '@/i18n';
import { useProtocolsStore } from '@/stores/protocols';
import { useProxiesStore } from '@/stores/proxies';
import { useSessionsStore } from '@/stores/sessions';
import { useUiStore } from '@/stores/ui';
import type {
  FtpProbeResult,
  FtpProfile,
  FtpSecurityMode,
  SerialDataBits,
  SerialFlowControl,
  SerialParity,
  SerialProfile,
  SerialStopBits,
  TelnetProfile,
} from '@/types/contracts';

const ui = useUiStore();
const protocols = useProtocolsStore();
const proxies = useProxiesStore();
const sessions = useSessionsStore();

const activeTab = ref<'ftp' | 'telnet' | 'serial'>('ftp');

// FTP state
const ftpEditingId = ref<string | null>(null);
const ftpProbe = ref<FtpProbeResult | null>(null);
const ftpTrustAccepted = ref(false);
const ftpInsecureAccepted = ref(false);
const ftpPassword = ref('');
const ftpSavePassword = ref(false);
const ftpForm = reactive<{
  name: string;
  group: string;
  host: string;
  port: number;
  username: string;
  securityMode: FtpSecurityMode;
  passiveMode: boolean;
  proxyProfileId: string;
}>({
  name: '',
  group: '未分组',
  host: '',
  port: 21,
  username: '',
  securityMode: 'explicit_tls',
  passiveMode: true,
  proxyProfileId: '',
});

// Telnet state
const telnetEditingId = ref<string | null>(null);
const telnetForm = reactive({
  name: '',
  group: '未分组',
  host: '',
  port: 23,
  proxyProfileId: '',
  terminalType: 'xterm-256color',
  encoding: 'utf-8',
});

// Serial state
const serialEditingId = ref<string | null>(null);
const serialForm = reactive<{
  name: string;
  group: string;
  portName: string;
  baudRate: number;
  dataBits: SerialDataBits;
  stopBits: SerialStopBits;
  parity: SerialParity;
  flowControl: SerialFlowControl;
  encoding: string;
}>({
  name: '',
  group: '未分组',
  portName: '',
  baudRate: 115200,
  dataBits: 'eight',
  stopBits: 'one',
  parity: 'none',
  flowControl: 'none',
  encoding: 'utf-8',
});

const ftpNeedsTrust = computed(() =>
  ftpProbe.value?.trustEvaluation === 'unknown' || ftpProbe.value?.trustEvaluation === 'changed',
);

function onKeydown(event: KeyboardEvent): void {
  if (event.key === 'Escape') close();
}

onMounted(async () => {
  window.addEventListener('keydown', onKeydown);
  await Promise.all([protocols.loadAll(), proxies.refresh()]);
});

onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKeydown);
});

function selectFtp(item: FtpProfile): void {
  ftpEditingId.value = item.id;
  ftpProbe.value = null;
  ftpForm.name = item.name;
  ftpForm.group = item.group;
  ftpForm.host = item.host;
  ftpForm.port = item.port;
  ftpForm.username = item.username;
  ftpForm.securityMode = item.securityMode;
  ftpForm.passiveMode = item.passiveMode;
  ftpForm.proxyProfileId = item.proxyProfileId ?? '';
}

async function saveFtp(): Promise<void> {
  const input = {
    name: ftpForm.name.trim(),
    group: ftpForm.group.trim() || '未分组',
    host: ftpForm.host.trim(),
    port: Number(ftpForm.port),
    username: ftpForm.username.trim(),
    securityMode: ftpForm.securityMode,
    passiveMode: ftpForm.passiveMode,
    proxyProfileId: ftpForm.proxyProfileId || null,
    tags: [],
  };
  const saved = await protocols.saveFtpProfile(
    ftpEditingId.value ? { ...input, favorite: false } : input,
    ftpEditingId.value ?? undefined,
  );
  if (saved) {
    ftpEditingId.value = saved.id;
    ui.notify(t('profile.saved'));
  }
}

async function startFtpProbe(item: FtpProfile): Promise<void> {
  ftpProbe.value = null;
  ftpTrustAccepted.value = false;
  ftpInsecureAccepted.value = false;
  ftpPassword.value = '';
  const probe = await protocols.probeFtp(item.id);
  if (!probe) return;
  ftpProbe.value = probe;
  if (probe.trustEvaluation === 'unknown') ftpTrustAccepted.value = true;
}

async function connectFtp(): Promise<void> {
  if (!ftpProbe.value) return;
  if (ftpNeedsTrust.value && !ftpTrustAccepted.value) return;
  if (ftpProbe.value.requiresInsecureConfirmation && !ftpInsecureAccepted.value) return;
  const profile = protocols.ftpProfiles.find((p) => p.id === ftpProbe.value?.profileId);
  const summary = await protocols.connectFtp({
    profileId: ftpProbe.value.profileId,
    password: ftpPassword.value || null,
    savePassword: ftpSavePassword.value,
    acceptTrust: ftpNeedsTrust.value && ftpTrustAccepted.value,
    allowInsecurePlain: ftpInsecureAccepted.value,
    expectedFingerprintSha256: ftpProbe.value.presentedFingerprintSha256 ?? null,
    expectedAlgorithm: ftpProbe.value.presentedAlgorithm ?? null,
    certSubject: ftpProbe.value.certSubject ?? null,
    certNotAfter: ftpProbe.value.certNotAfter ?? null,
  });
  if (summary) {
    sessions.registerExternalSession(summary, profile?.name ?? summary.host);
    ui.closeProtocols();
  }
}

function selectTelnet(item: TelnetProfile): void {
  telnetEditingId.value = item.id;
  telnetForm.name = item.name;
  telnetForm.group = item.group;
  telnetForm.host = item.host;
  telnetForm.port = item.port;
  telnetForm.proxyProfileId = item.proxyProfileId ?? '';
  telnetForm.terminalType = item.terminalType;
  telnetForm.encoding = item.encoding;
}

async function saveTelnet(): Promise<void> {
  const input = {
    name: telnetForm.name.trim(),
    group: telnetForm.group.trim() || '未分组',
    host: telnetForm.host.trim(),
    port: Number(telnetForm.port),
    proxyProfileId: telnetForm.proxyProfileId || null,
    terminalType: telnetForm.terminalType.trim() || 'xterm-256color',
    encoding: telnetForm.encoding,
    tags: [],
  };
  const saved = await protocols.saveTelnetProfile(
    telnetEditingId.value ? { ...input, favorite: false } : input,
    telnetEditingId.value ?? undefined,
  );
  if (saved) {
    telnetEditingId.value = saved.id;
    ui.notify(t('profile.saved'));
  }
}

async function openTelnet(item: TelnetProfile): Promise<void> {
  const accepted = await ui.confirm({
    title: t('protocols.telnetWarningTitle'),
    message: t('protocols.telnetWarningMessage', { host: `${item.host}:${item.port}` }),
    confirmLabel: t('protocols.connectAnyway'),
    danger: true,
  });
  if (!accepted) return;
  const summary = await protocols.connectTelnet(item.id);
  if (summary) {
    sessions.registerExternalSession(summary, item.name);
    ui.closeProtocols();
  }
}

function selectSerial(item: SerialProfile): void {
  serialEditingId.value = item.id;
  serialForm.name = item.name;
  serialForm.group = item.group;
  serialForm.portName = item.portName;
  serialForm.baudRate = item.baudRate;
  serialForm.dataBits = item.dataBits;
  serialForm.stopBits = item.stopBits;
  serialForm.parity = item.parity;
  serialForm.flowControl = item.flowControl;
  serialForm.encoding = item.encoding;
}

async function saveSerial(): Promise<void> {
  const input = {
    name: serialForm.name.trim(),
    group: serialForm.group.trim() || '未分组',
    portName: serialForm.portName.trim(),
    baudRate: Number(serialForm.baudRate),
    dataBits: serialForm.dataBits,
    stopBits: serialForm.stopBits,
    parity: serialForm.parity,
    flowControl: serialForm.flowControl,
    encoding: serialForm.encoding,
    tags: [],
  };
  const saved = await protocols.saveSerialProfile(
    serialEditingId.value ? { ...input, favorite: false } : input,
    serialEditingId.value ?? undefined,
  );
  if (saved) {
    serialEditingId.value = saved.id;
    ui.notify(t('profile.saved'));
  }
}

async function openSerial(item: SerialProfile): Promise<void> {
  const summary = await protocols.connectSerial(item.id);
  if (summary) {
    sessions.registerExternalSession(summary, item.name);
    ui.closeProtocols();
  }
}

function close(): void {
  ui.closeProtocols();
}
</script>

<template>
  <div class="dialog-layer" @mousedown.self="close" @keydown.esc="close">
    <div class="dialog proto-dialog" role="dialog" aria-modal="true" aria-labelledby="proto-dialog-title">
      <header class="dialog-header">
        <div><Cable :size="15" /><strong id="proto-dialog-title">{{ t('protocols.dialogTitle') }}</strong></div>
        <button type="button" class="icon-button" aria-label="Close" @click="close"><X :size="14" /></button>
      </header>

      <div class="proto-tabs" role="tablist">
        <button type="button" role="tab" :aria-selected="activeTab === 'ftp'" :class="{ active: activeTab === 'ftp' }" @click="activeTab = 'ftp'">
          <FolderOpen :size="13" />FTPS / FTP
        </button>
        <button type="button" role="tab" :aria-selected="activeTab === 'telnet'" :class="{ active: activeTab === 'telnet' }" @click="activeTab = 'telnet'">
          <Terminal :size="13" />Telnet
        </button>
        <button type="button" role="tab" :aria-selected="activeTab === 'serial'" :class="{ active: activeTab === 'serial' }" @click="activeTab = 'serial'">
          <Cable :size="13" />{{ t('protocols.serialTab') }}
        </button>
      </div>

      <div class="dialog-body proto-body">
        <!-- FTPS / FTP -->
        <template v-if="activeTab === 'ftp'">
          <aside class="proto-list">
            <div class="proto-list-head">
              <strong>FTPS / FTP</strong>
              <button type="button" class="icon-button" @click="ftpEditingId = null; ftpProbe = null"><Plus :size="13" /></button>
            </div>
            <p v-if="protocols.ftpProfiles.length === 0" class="field-hint">{{ t('protocols.emptyList') }}</p>
            <div v-for="item in protocols.ftpProfiles" :key="item.id" class="proto-item" :class="{ active: ftpEditingId === item.id }" @click="selectFtp(item)">
              <div class="proto-item-info"><strong>{{ item.name }}</strong><small>{{ item.securityMode }} · {{ item.host }}:{{ item.port }}</small></div>
              <div class="proto-actions" @click.stop>
                <button type="button" class="icon-button" @click="startFtpProbe(item)"><Play :size="12" /></button>
                <button type="button" class="icon-button danger" @click="protocols.removeFtpProfile(item.id)"><Trash2 :size="12" /></button>
              </div>
            </div>
          </aside>
          <div class="proto-form-col">
            <form id="proto-active-form" class="form-grid proto-form-grid" @submit.prevent="saveFtp">
              <label class="field"><span>{{ t('profile.name') }}</span><input v-model="ftpForm.name" required></label>
              <label class="field">
                <span>{{ t('protocols.ftpSecurity') }}</span>
                <select v-model="ftpForm.securityMode" @change="ftpForm.port = ftpForm.securityMode === 'implicit_tls' ? 990 : 21">
                  <option value="explicit_tls">{{ t('protocols.ftpExplicitTls') }}</option>
                  <option value="implicit_tls">{{ t('protocols.ftpImplicitTls') }}</option>
                  <option value="plain_insecure">{{ t('protocols.ftpPlainInsecure') }}</option>
                </select>
              </label>
              <label class="field"><span>{{ t('profile.host') }}</span><input v-model="ftpForm.host" required spellcheck="false"></label>
              <label class="field"><span>{{ t('profile.port') }}</span><input v-model.number="ftpForm.port" type="number" min="1" max="65535" required></label>
              <label class="field"><span>{{ t('profile.username') }}</span><input v-model="ftpForm.username" required></label>
              <label class="field">
                <span>{{ t('profile.outboundProxyLabel') }}</span>
                <select v-model="ftpForm.proxyProfileId">
                  <option value="">{{ t('profile.outboundProxyPlaceholder') }}</option>
                  <option v-for="p in proxies.entries" :key="p.id" :value="p.id">{{ p.label }}</option>
                </select>
              </label>
            </form>

            <section v-if="ftpProbe" class="proto-verify">
              <div class="proto-verify-head">
                <ShieldAlert v-if="ftpProbe.requiresInsecureConfirmation || ftpProbe.trustEvaluation === 'changed'" :size="14" />
                <ShieldCheck v-else :size="14" />
                <strong>{{ t('remoteDesktop.verifyBeforeConnect') }}</strong>
              </div>
              <code v-if="ftpProbe.presentedFingerprintSha256">{{ ftpProbe.presentedFingerprintSha256 }}</code>
              <label v-if="ftpNeedsTrust" class="checkbox-field">
                <input v-model="ftpTrustAccepted" type="checkbox">
                <span>{{ t(ftpProbe.trustEvaluation === 'changed' ? 'remoteDesktop.confirmChangedCert' : 'remoteDesktop.confirmFirstCert') }}</span>
              </label>
              <label v-if="ftpProbe.requiresInsecureConfirmation" class="checkbox-field warning-text">
                <input v-model="ftpInsecureAccepted" type="checkbox">
                <span>{{ t('protocols.ftpPlainConfirm') }}</span>
              </label>
              <input v-model="ftpPassword" class="proto-input" type="password" :placeholder="t('password.placeholder')">
              <label class="checkbox-field"><input v-model="ftpSavePassword" type="checkbox"><span>{{ t('password.save') }}</span></label>
              <div class="proto-verify-actions">
                <button type="button" class="button primary" :disabled="(ftpNeedsTrust && !ftpTrustAccepted) || (ftpProbe.requiresInsecureConfirmation && !ftpInsecureAccepted)" @click="connectFtp">
                  {{ t('protocols.openFtpWorkspace') }}
                </button>
              </div>
            </section>

            <p v-if="protocols.lastError" class="form-error" role="alert">
              {{ t(protocols.lastError as Parameters<typeof t>[0]) }}
            </p>
          </div>
        </template>

        <!-- Telnet -->
        <template v-else-if="activeTab === 'telnet'">
          <aside class="proto-list">
            <div class="proto-list-head">
              <strong>Telnet</strong>
              <button type="button" class="icon-button" @click="telnetEditingId = null"><Plus :size="13" /></button>
            </div>
            <p v-if="protocols.telnetProfiles.length === 0" class="field-hint">{{ t('protocols.emptyList') }}</p>
            <div v-for="item in protocols.telnetProfiles" :key="item.id" class="proto-item" :class="{ active: telnetEditingId === item.id }" @click="selectTelnet(item)">
              <div class="proto-item-info"><strong>{{ item.name }}</strong><small>{{ item.host }}:{{ item.port }}</small></div>
              <div class="proto-actions" @click.stop>
                <button type="button" class="icon-button" @click="openTelnet(item)"><Play :size="12" /></button>
                <button type="button" class="icon-button danger" @click="protocols.removeTelnetProfile(item.id)"><Trash2 :size="12" /></button>
              </div>
            </div>
          </aside>
          <div class="proto-form-col">
            <p class="dialog-note danger proto-warning-note">
              <ShieldAlert :size="14" />
              <span>{{ t('protocols.telnetUnencryptedNote') }}</span>
            </p>
            <form id="proto-active-form" class="form-grid proto-form-grid" @submit.prevent="saveTelnet">
              <label class="field"><span>{{ t('profile.name') }}</span><input v-model="telnetForm.name" required></label>
              <label class="field"><span>{{ t('profile.host') }}</span><input v-model="telnetForm.host" required spellcheck="false"></label>
              <label class="field"><span>{{ t('profile.port') }}</span><input v-model.number="telnetForm.port" type="number" min="1" max="65535" required></label>
              <label class="field"><span>{{ t('protocols.terminalType') }}</span><input v-model="telnetForm.terminalType"></label>
              <label class="field full">
                <span>{{ t('profile.outboundProxyLabel') }}</span>
                <select v-model="telnetForm.proxyProfileId">
                  <option value="">{{ t('profile.outboundProxyPlaceholder') }}</option>
                  <option v-for="p in proxies.entries" :key="p.id" :value="p.id">{{ p.label }}</option>
                </select>
              </label>
            </form>
            <p v-if="protocols.lastError" class="form-error" role="alert">
              {{ t(protocols.lastError as Parameters<typeof t>[0]) }}
            </p>
          </div>
        </template>

        <!-- Serial -->
        <template v-else>
          <aside class="proto-list">
            <div class="proto-list-head">
              <strong>{{ t('protocols.serialTab') }}</strong>
              <div class="proto-actions">
                <button type="button" class="icon-button" :title="t('common.refresh')" @click="protocols.refreshSerialPorts()"><RefreshCw :size="12" /></button>
                <button type="button" class="icon-button" @click="serialEditingId = null"><Plus :size="13" /></button>
              </div>
            </div>
            <p v-if="protocols.serialProfiles.length === 0" class="field-hint">{{ t('protocols.emptyList') }}</p>
            <div v-for="item in protocols.serialProfiles" :key="item.id" class="proto-item" :class="{ active: serialEditingId === item.id }" @click="selectSerial(item)">
              <div class="proto-item-info"><strong>{{ item.name }}</strong><small>{{ item.portName }} · {{ item.baudRate }}</small></div>
              <div class="proto-actions" @click.stop>
                <button type="button" class="icon-button" @click="openSerial(item)"><Play :size="12" /></button>
                <button type="button" class="icon-button danger" @click="protocols.removeSerialProfile(item.id)"><Trash2 :size="12" /></button>
              </div>
            </div>
          </aside>
          <div class="proto-form-col">
            <form id="proto-active-form" class="form-grid proto-form-grid" @submit.prevent="saveSerial">
              <label class="field"><span>{{ t('profile.name') }}</span><input v-model="serialForm.name" required></label>
              <label class="field">
                <span>{{ t('protocols.serialPort') }}</span>
                <input v-model="serialForm.portName" list="serial-port-options" required spellcheck="false" placeholder="COM3 / /dev/ttyUSB0">
                <datalist id="serial-port-options">
                  <option v-for="p in protocols.serialPorts" :key="p.portName" :value="p.portName">{{ p.description ?? p.portName }}</option>
                </datalist>
              </label>
              <label class="field">
                <span>{{ t('protocols.baudRate') }}</span>
                <select v-model.number="serialForm.baudRate">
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
                <select v-model="serialForm.dataBits">
                  <option value="eight">8</option><option value="seven">7</option><option value="six">6</option><option value="five">5</option>
                </select>
              </label>
              <label class="field">
                <span>{{ t('protocols.stopBits') }}</span>
                <select v-model="serialForm.stopBits"><option value="one">1</option><option value="two">2</option></select>
              </label>
              <label class="field">
                <span>{{ t('protocols.parity') }}</span>
                <select v-model="serialForm.parity"><option value="none">None</option><option value="odd">Odd</option><option value="even">Even</option></select>
              </label>
              <label class="field full">
                <span>{{ t('protocols.flowControl') }}</span>
                <select v-model="serialForm.flowControl"><option value="none">None</option><option value="hardware">RTS/CTS</option><option value="software">XON/XOFF</option></select>
              </label>
            </form>
            <p v-if="protocols.lastError" class="form-error" role="alert">
              {{ t(protocols.lastError as Parameters<typeof t>[0]) }}
            </p>
          </div>
        </template>
      </div>

      <footer class="dialog-footer">
        <button type="button" class="button" @click="close">{{ t('profile.cancel') }}</button>
        <button type="submit" form="proto-active-form" class="button primary" :disabled="protocols.loading">
          {{ t('profile.save') }}
        </button>
      </footer>
    </div>
  </div>
</template>

<style scoped>
.proto-dialog {
  width: min(860px, calc(100vw - 32px));
  max-height: min(86vh, 720px);
  grid-template-rows: 46px auto minmax(0, 1fr) 52px;
}
.proto-tabs {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 20px;
  border-bottom: 1px solid hsl(var(--border-subtle));
}
.proto-tabs button {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 30px;
  padding: 0 12px;
  border-radius: var(--radius);
  border: 1px solid transparent;
  background: transparent;
  color: hsl(var(--muted-foreground));
  font-size: 0.8125rem;
  font-weight: 500;
  cursor: pointer;
  transition: color var(--duration-micro) var(--ease-arco), background-color var(--duration-micro) var(--ease-arco), border-color var(--duration-micro) var(--ease-arco);
}
.proto-tabs button:hover {
  color: hsl(var(--foreground));
  background: hsl(var(--surface-inset));
}
.proto-tabs button.active {
  color: hsl(var(--foreground));
  background: hsl(var(--surface-inset));
  border-color: hsl(var(--border));
}
.proto-body {
  display: grid;
  grid-template-columns: 236px minmax(0, 1fr);
  gap: 18px;
  padding: 16px 20px;
  min-height: min(300px, calc(100vh - 220px));
  overflow: hidden;
}
.proto-list {
  border-right: 1px solid hsl(var(--border));
  padding-right: 16px;
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-height: 0;
  overflow-y: auto;
}
.proto-form-col {
  display: flex;
  flex-direction: column;
  gap: 12px;
  min-width: 0;
  min-height: 0;
  overflow-y: auto;
  padding-right: 4px;
}
.proto-form-grid {
  margin-top: 0;
}
.proto-warning-note {
  margin: 0;
}
.checkbox-field {
  display: flex;
  flex-direction: row;
  align-items: center;
  gap: 8px;
  font-size: 0.8571rem;
  color: hsl(var(--foreground));
  cursor: pointer;
}
.checkbox-field input[type='checkbox'] {
  width: 15px;
  height: 15px;
  min-height: 15px;
  flex: 0 0 auto;
  margin: 0;
}
.proto-list-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding-bottom: 4px;
  font-size: 0.8125rem;
  color: hsl(var(--foreground));
}
.proto-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 8px 10px;
  border-radius: var(--radius-card);
  border: 1px solid hsl(var(--border-subtle));
  background: hsl(var(--surface-inset));
  cursor: pointer;
  transition: background-color var(--duration-micro) var(--ease-arco), border-color var(--duration-micro) var(--ease-arco);
}
.proto-item:hover {
  background: hsl(var(--accent));
}
.proto-item.active {
  background: hsl(var(--primary) / 0.14);
  border-color: hsl(var(--primary));
}
.proto-item-info {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}
.proto-item strong {
  display: block;
  font-size: 0.8571rem;
  color: hsl(var(--foreground));
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.proto-item small {
  font-size: 0.75rem;
  color: hsl(var(--muted-foreground));
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.proto-actions {
  display: flex;
  flex: 0 0 auto;
  gap: 2px;
}
.proto-verify {
  border: 1px solid hsl(var(--border));
  border-radius: var(--radius-card);
  padding: 12px 14px;
  background: hsl(var(--surface-inset));
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.proto-verify-head {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 0.8571rem;
  color: hsl(var(--foreground));
}
.proto-verify code {
  font-family: var(--font-mono);
  font-size: 0.75rem;
  color: hsl(var(--foreground));
  word-break: break-all;
}
.proto-input {
  box-sizing: border-box;
  width: 100%;
  height: 2.2857rem;
  min-height: 30px;
  padding: 0 10px;
  color: hsl(var(--foreground));
  background: hsl(var(--card));
  border: 1px solid hsl(var(--input));
  border-radius: var(--radius);
  font-size: 0.8571rem;
}
.proto-verify-actions {
  display: flex;
  justify-content: flex-end;
}
@media (max-width: 760px) {
  .proto-body {
    grid-template-columns: minmax(0, 1fr);
    overflow-y: auto;
  }
  .proto-list {
    border-right: 0;
    border-bottom: 1px solid hsl(var(--border));
    padding-right: 0;
    padding-bottom: 12px;
    max-height: 150px;
  }
  .proto-form-col {
    overflow: visible;
    padding-right: 0;
  }
}
</style>
