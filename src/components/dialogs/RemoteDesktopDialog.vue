<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref } from 'vue';
import { Monitor, Play, Plus, ShieldAlert, ShieldCheck, Trash2, X } from 'lucide-vue-next';
import { t } from '@/i18n';
import { useConnectionsStore } from '@/stores/connections';
import { useProxiesStore } from '@/stores/proxies';
import { useRemoteDesktopStore } from '@/stores/remoteDesktop';
import { useSessionsStore } from '@/stores/sessions';
import { useUiStore } from '@/stores/ui';
import type { RemoteDesktopProbeResult, RemoteDesktopProfile, RemoteDesktopProtocol } from '@/types/contracts';

const ui = useUiStore();
const remoteDesktop = useRemoteDesktopStore();
const connections = useConnectionsStore();
const proxies = useProxiesStore();
const sessions = useSessionsStore();

const editingId = ref<string | null>(null);
const probeResult = ref<RemoteDesktopProbeResult | null>(null);
const trustAccepted = ref(false);
const insecureAccepted = ref(false);
const connectPassword = ref('');
const savePassword = ref(false);
const connectingProfileId = ref<string | null>(null);

const form = reactive<{
  name: string;
  group: string;
  protocol: RemoteDesktopProtocol;
  host: string;
  port: number;
  username: string;
  domain: string;
  sshRelayProfileId: string;
  proxyProfileId: string;
  allowInsecureDirect: boolean;
  clipboardSync: boolean;
  width: number;
  height: number;
}>({
  name: '',
  group: '未分组',
  protocol: 'vnc',
  host: '127.0.0.1',
  port: 5900,
  username: '',
  domain: '',
  sshRelayProfileId: '',
  proxyProfileId: '',
  allowInsecureDirect: false,
  clipboardSync: false,
  width: 1280,
  height: 800,
});

const needsTrustDecision = computed(() =>
  probeResult.value?.trustEvaluation === 'unknown' || probeResult.value?.trustEvaluation === 'changed',
);
const isChangedCert = computed(() => probeResult.value?.trustEvaluation === 'changed');

function onKeydown(event: KeyboardEvent): void {
  if (event.key === 'Escape') close();
}

onMounted(async () => {
  window.addEventListener('keydown', onKeydown);
  await Promise.all([remoteDesktop.loadProfiles(), proxies.refresh()]);
});

onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKeydown);
});

function onProtocolChange(): void {
  if (!editingId.value) {
    form.port = form.protocol === 'rdp' ? 3389 : 5900;
  }
}

function startNew(): void {
  editingId.value = null;
  probeResult.value = null;
  form.name = '';
  form.group = '未分组';
  form.protocol = 'vnc';
  form.host = '127.0.0.1';
  form.port = 5900;
  form.username = '';
  form.domain = '';
  form.sshRelayProfileId = '';
  form.proxyProfileId = '';
  form.allowInsecureDirect = false;
  form.clipboardSync = false;
  form.width = 1280;
  form.height = 800;
}

function selectProfile(profile: RemoteDesktopProfile): void {
  editingId.value = profile.id;
  probeResult.value = null;
  form.name = profile.name;
  form.group = profile.group;
  form.protocol = profile.protocol;
  form.host = profile.host;
  form.port = profile.port;
  form.username = profile.username;
  form.domain = profile.domain ?? '';
  form.sshRelayProfileId = profile.sshRelayProfileId ?? '';
  form.proxyProfileId = profile.proxyProfileId ?? '';
  form.allowInsecureDirect = profile.allowInsecureDirect;
  form.clipboardSync = profile.clipboardSync;
  form.width = profile.width;
  form.height = profile.height;
}

async function saveProfile(): Promise<void> {
  const input = {
    name: form.name.trim(),
    group: form.group.trim() || '未分组',
    protocol: form.protocol,
    host: form.host.trim(),
    port: Number(form.port),
    username: form.username.trim(),
    domain: form.domain.trim() || null,
    sshRelayProfileId: form.sshRelayProfileId || null,
    proxyProfileId: form.proxyProfileId || null,
    allowInsecureDirect: form.allowInsecureDirect,
    clipboardSync: form.clipboardSync,
    width: Number(form.width),
    height: Number(form.height),
    tags: [],
  };
  const saved = editingId.value
    ? await remoteDesktop.updateProfile(editingId.value, { ...input, favorite: false })
    : await remoteDesktop.createProfile(input);
  if (saved) {
    editingId.value = saved.id;
    ui.notify(t('profile.saved'));
  }
}

async function removeProfile(profile: RemoteDesktopProfile): Promise<void> {
  const ok = await ui.confirm({
    title: t('common.delete'),
    message: t('remoteDesktop.deleteConfirm', { name: profile.name }),
    confirmLabel: t('common.delete'),
    danger: true,
  });
  if (!ok) return;
  if (await remoteDesktop.removeProfile(profile.id) && editingId.value === profile.id) {
    startNew();
  }
}

async function startProbe(profile: RemoteDesktopProfile): Promise<void> {
  connectingProfileId.value = profile.id;
  probeResult.value = null;
  trustAccepted.value = false;
  insecureAccepted.value = false;
  connectPassword.value = '';
  savePassword.value = false;

  const relaySession = profile.sshRelayProfileId
    ? [...sessions.summaries].reverse().find((s) => s.profileId === profile.sshRelayProfileId && s.state === 'connected')
    : null;
  const result = await remoteDesktop.probe(profile.id, relaySession?.id ?? null);
  if (!result) return;
  probeResult.value = result;
  if (result.trustEvaluation === 'unknown') {
    trustAccepted.value = true;
  }
}

async function confirmAndConnect(): Promise<void> {
  if (!probeResult.value || !connectingProfileId.value) return;
  if (needsTrustDecision.value && !trustAccepted.value) return;
  if (probeResult.value.requiresInsecureConfirmation && !insecureAccepted.value) return;

  const profile = remoteDesktop.profiles.find((p) => p.id === connectingProfileId.value);
  const relaySession = profile?.sshRelayProfileId
    ? [...sessions.summaries].reverse().find((s) => s.profileId === profile.sshRelayProfileId && s.state === 'connected')
    : null;

  const summary = await remoteDesktop.connect(
    {
      profileId: probeResult.value.profileId,
      sshSessionId: relaySession?.id ?? null,
      acceptTrust: needsTrustDecision.value && trustAccepted.value,
      allowInsecureDirect: insecureAccepted.value,
      expectedFingerprintSha256: probeResult.value.presentedFingerprintSha256 ?? null,
      expectedAlgorithm: probeResult.value.presentedAlgorithm ?? null,
      certSubject: probeResult.value.certSubject ?? null,
      certNotAfter: probeResult.value.certNotAfter ?? null,
      savePassword: savePassword.value,
      width: profile?.width ?? 1280,
      height: profile?.height ?? 800,
    },
    connectPassword.value || null,
  );
  if (summary) {
    sessions.registerExternalSession(summary, profile?.name ?? summary.host);
    ui.closeRemoteDesktop();
  }
}

function close(): void {
  ui.closeRemoteDesktop();
}
</script>

<template>
  <div class="dialog-layer" @mousedown.self="close" @keydown.esc="close">
    <div class="dialog rd-dialog" role="dialog" aria-modal="true" aria-labelledby="rd-dialog-title">
      <header class="dialog-header">
        <div><Monitor :size="15" /><strong id="rd-dialog-title">{{ t('remoteDesktop.dialogTitle') }}</strong></div>
        <button type="button" class="icon-button" aria-label="Close" @click="close"><X :size="14" /></button>
      </header>

      <div class="dialog-body rd-body">
        <aside class="rd-list">
          <div class="rd-list-head">
            <strong>{{ t('remoteDesktop.savedConnections') }}</strong>
            <button type="button" class="icon-button" :title="t('remoteDesktop.newConnection')" @click="startNew"><Plus :size="13" /></button>
          </div>
          <p v-if="remoteDesktop.profiles.length === 0" class="field-hint">{{ t('remoteDesktop.emptyList') }}</p>
          <div
            v-for="item in remoteDesktop.profiles"
            :key="item.id"
            class="rd-item"
            :class="{ active: editingId === item.id }"
            @click="selectProfile(item)"
          >
            <div class="rd-item-info">
              <strong>{{ item.name }}</strong>
              <small>{{ item.protocol.toUpperCase() }} · {{ item.host }}:{{ item.port }}<template v-if="item.sshRelayProfileId"> · SSH</template></small>
            </div>
            <div class="rd-item-actions" @click.stop>
              <button type="button" class="icon-button" :title="t('remoteDesktop.connect')" @click="startProbe(item)"><Play :size="12" /></button>
              <button type="button" class="icon-button danger" :title="t('common.delete')" @click="removeProfile(item)"><Trash2 :size="12" /></button>
            </div>
          </div>
        </aside>

        <div class="rd-form-col">
          <form class="form-grid" @submit.prevent="saveProfile">
            <label class="field">
              <span>{{ t('profile.name') }}</span>
              <input v-model="form.name" required autocomplete="off">
            </label>
            <label class="field">
              <span>{{ t('remoteDesktop.protocol') }}</span>
              <select v-model="form.protocol" @change="onProtocolChange">
                <option value="vnc">VNC (RFB / VeNCrypt TLS)</option>
                <option value="rdp">RDP (TLS / NLA)</option>
              </select>
            </label>
            <label class="field">
              <span>{{ t('profile.host') }}</span>
              <input v-model="form.host" required spellcheck="false">
            </label>
            <label class="field">
              <span>{{ t('profile.port') }}</span>
              <input v-model.number="form.port" type="number" min="1" max="65535" required>
            </label>
            <label class="field">
              <span>{{ t('profile.username') }}</span>
              <input v-model="form.username" autocomplete="off">
            </label>
            <label v-if="form.protocol === 'rdp'" class="field">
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
            <label class="field full rd-checkbox-row">
              <input v-model="form.clipboardSync" type="checkbox">
              <span>{{ t('remoteDesktop.enableClipboardSync') }}</span>
            </label>
            <div class="field full rd-form-actions">
              <button type="submit" class="button primary" :disabled="remoteDesktop.loading">{{ t('profile.save') }}</button>
            </div>
          </form>

          <section v-if="probeResult" class="rd-verify-card">
            <header class="rd-verify-head">
              <ShieldAlert v-if="isChangedCert || probeResult.requiresInsecureConfirmation" :size="15" />
              <ShieldCheck v-else :size="15" />
              <strong>{{ t('remoteDesktop.verifyBeforeConnect') }}</strong>
            </header>
            <div v-if="probeResult.presentedFingerprintSha256" class="rd-cert-meta">
              <div><small>SHA-256</small><code>{{ probeResult.presentedFingerprintSha256 }}</code></div>
              <div v-if="probeResult.certSubject"><small>{{ t('remoteDesktop.certSubject') }}</small><span>{{ probeResult.certSubject }}</span></div>
              <div v-if="probeResult.certNotAfter"><small>{{ t('remoteDesktop.certNotAfter') }}</small><span>{{ probeResult.certNotAfter }}</span></div>
              <div v-if="isChangedCert && probeResult.previousFingerprintSha256" class="warning-text" role="alert">
                {{ t('remoteDesktop.certChangedWarning', { previous: probeResult.previousFingerprintSha256 }) }}
              </div>
              <label v-if="needsTrustDecision" class="checkbox-field">
                <input v-model="trustAccepted" type="checkbox">
                <span>{{ t(isChangedCert ? 'remoteDesktop.confirmChangedCert' : 'remoteDesktop.confirmFirstCert') }}</span>
              </label>
            </div>
            <label v-if="probeResult.requiresInsecureConfirmation" class="checkbox-field warning-text">
              <input v-model="insecureAccepted" type="checkbox">
              <span>{{ t('remoteDesktop.confirmInsecureDirect') }}</span>
            </label>
            <div v-if="probeResult.requiresPassword" class="rd-password-box">
              <input v-model="connectPassword" type="password" :placeholder="t('password.placeholder')" autocomplete="current-password">
              <label class="checkbox-field">
                <input v-model="savePassword" type="checkbox">
                <span>{{ t('password.save') }}</span>
              </label>
            </div>
            <button
              type="button"
              class="button primary"
              :disabled="remoteDesktop.loading || (needsTrustDecision && !trustAccepted) || (probeResult.requiresInsecureConfirmation && !insecureAccepted)"
              @click="confirmAndConnect"
            >
              {{ t('remoteDesktop.openTab') }}
            </button>
          </section>

          <p v-if="remoteDesktop.lastError" class="form-error" role="alert">
            {{ t(remoteDesktop.lastError as Parameters<typeof t>[0]) }}
          </p>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.rd-dialog {
  width: min(820px, 92vw);
  max-height: 85vh;
}
.rd-body {
  display: grid;
  grid-template-columns: 240px 1fr;
  gap: 12px;
  min-height: 420px;
}
.rd-list {
  border-right: 1px solid var(--border);
  padding: 2px 12px 2px 4px;
  display: flex;
  flex-direction: column;
  gap: 6px;
  overflow: auto;
}
.rd-checkbox-row {
  display: flex;
  flex-direction: row;
  align-items: center;
  gap: 8px;
  cursor: pointer;
}
.rd-checkbox-row input[type='checkbox'] {
  width: auto;
  flex: 0 0 auto;
  margin: 0;
}
.rd-list-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 11px;
}
.rd-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  padding: 6px 8px;
  border-radius: 4px;
  border: 1px solid transparent;
  cursor: pointer;
}
.rd-item:hover {
  background: var(--accent);
}
.rd-item.active {
  background: color-mix(in srgb, var(--primary) 12%, transparent);
  border-color: var(--primary);
}
.rd-item-info {
  display: flex;
  flex-direction: column;
  min-width: 0;
}
.rd-item-info strong {
  font-size: 12px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.rd-item-info small {
  font-size: 10px;
  color: var(--muted-foreground);
}
.rd-item-actions {
  display: flex;
  gap: 2px;
}
.rd-form-col {
  display: flex;
  flex-direction: column;
  gap: 10px;
  overflow: auto;
}
.rd-form-actions {
  display: flex;
  justify-content: flex-end;
}
.rd-verify-card {
  border: 1px solid var(--border);
  border-radius: 4px;
  padding: 10px;
  background: var(--muted);
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.rd-verify-head {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
}
.rd-cert-meta {
  display: flex;
  flex-direction: column;
  gap: 4px;
  font-size: 11px;
}
.rd-cert-meta code {
  display: block;
  font-family: var(--font-mono);
  word-break: break-all;
}
.rd-password-box {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
</style>
