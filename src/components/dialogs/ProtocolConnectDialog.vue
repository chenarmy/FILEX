<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import { LoaderCircle, ShieldAlert, ShieldCheck, X } from 'lucide-vue-next';
import { t } from '@/i18n';
import { useProtocolsStore } from '@/stores/protocols';
import { useRemoteDesktopStore } from '@/stores/remoteDesktop';
import { useSessionsStore } from '@/stores/sessions';
import { useUiStore } from '@/stores/ui';
import type { FtpProbeResult, RemoteDesktopProbeResult } from '@/types/contracts';

const ui = useUiStore();
const remoteDesktop = useRemoteDesktopStore();
const protocols = useProtocolsStore();
const sessions = useSessionsStore();

const probing = ref(false);
const connecting = ref(false);
const rdProbe = ref<RemoteDesktopProbeResult | null>(null);
const ftpProbe = ref<FtpProbeResult | null>(null);
const trustAccepted = ref(false);
const insecureAccepted = ref(false);
const password = ref('');
const savePassword = ref(false);

const target = computed(() => ui.protocolConnectTarget);

const rdProfile = computed(() => {
  if (!target.value || (target.value.kind !== 'vnc' && target.value.kind !== 'rdp')) return null;
  return remoteDesktop.profiles.find((item) => item.id === target.value?.profileId) ?? null;
});

const ftpProfile = computed(() => {
  if (!target.value || target.value.kind !== 'ftp') return null;
  return protocols.ftpProfiles.find((item) => item.id === target.value?.profileId) ?? null;
});

const endpointTitle = computed(() => {
  if (rdProfile.value) {
    return `${rdProfile.value.name} (${rdProfile.value.protocol.toUpperCase()} · ${rdProfile.value.host}:${rdProfile.value.port})`;
  }
  if (ftpProfile.value) {
    return `${ftpProfile.value.name} (${ftpProfile.value.host}:${ftpProfile.value.port})`;
  }
  return '';
});

const trustEvaluation = computed(() => rdProbe.value?.trustEvaluation ?? ftpProbe.value?.trustEvaluation ?? null);
const needsTrustDecision = computed(() => trustEvaluation.value === 'unknown' || trustEvaluation.value === 'changed');
const isChangedCert = computed(() => trustEvaluation.value === 'changed');
const presentedFingerprint = computed(() => rdProbe.value?.presentedFingerprintSha256 ?? ftpProbe.value?.presentedFingerprintSha256 ?? null);
const previousFingerprint = computed(() => rdProbe.value?.previousFingerprintSha256 ?? ftpProbe.value?.previousFingerprintSha256 ?? null);
const certSubject = computed(() => rdProbe.value?.certSubject ?? ftpProbe.value?.certSubject ?? null);
const certNotAfter = computed(() => rdProbe.value?.certNotAfter ?? ftpProbe.value?.certNotAfter ?? null);
const requiresInsecureConfirmation = computed(() =>
  Boolean(rdProbe.value?.requiresInsecureConfirmation || ftpProbe.value?.requiresInsecureConfirmation),
);
const requiresPassword = computed(() => Boolean(rdProbe.value?.requiresPassword || ftpProbe.value));
const lastError = computed(() => (target.value?.kind === 'ftp' ? protocols.lastError : remoteDesktop.lastError));

const canSubmit = computed(() => {
  if (probing.value || connecting.value) return false;
  if (!rdProbe.value && !ftpProbe.value) return false;
  if (needsTrustDecision.value && !trustAccepted.value) return false;
  if (requiresInsecureConfirmation.value && !insecureAccepted.value) return false;
  return true;
});

function onKeydown(event: KeyboardEvent): void {
  if (event.key === 'Escape') close();
}

function close(): void {
  if (!connecting.value) ui.closeProtocolConnect();
}

async function runProbe(): Promise<void> {
  if (!target.value) return;
  probing.value = true;
  rdProbe.value = null;
  ftpProbe.value = null;
  trustAccepted.value = false;
  insecureAccepted.value = false;
  try {
    if (target.value.kind === 'vnc' || target.value.kind === 'rdp') {
      const profile = rdProfile.value;
      const relaySession = profile?.sshRelayProfileId
        ? [...sessions.summaries].reverse().find((s) => s.profileId === profile.sshRelayProfileId && s.state === 'connected')
        : null;
      const result = await remoteDesktop.probe(target.value.profileId, relaySession?.id ?? null);
      if (result) {
        rdProbe.value = result;
        if (result.trustEvaluation === 'unknown') trustAccepted.value = true;
      }
    } else {
      const result = await protocols.probeFtp(target.value.profileId);
      if (result) {
        ftpProbe.value = result;
        if (result.trustEvaluation === 'unknown') trustAccepted.value = true;
      }
    }
  } finally {
    probing.value = false;
  }
}

async function submit(): Promise<void> {
  if (!canSubmit.value || !target.value) return;
  connecting.value = true;
  try {
    if (rdProbe.value && rdProfile.value) {
      const relaySession = rdProfile.value.sshRelayProfileId
        ? [...sessions.summaries].reverse().find((s) => s.profileId === rdProfile.value?.sshRelayProfileId && s.state === 'connected')
        : null;
      const summary = await remoteDesktop.connect(
        {
          profileId: rdProbe.value.profileId,
          sshSessionId: relaySession?.id ?? null,
          acceptTrust: needsTrustDecision.value && trustAccepted.value,
          allowInsecureDirect: insecureAccepted.value,
          expectedFingerprintSha256: rdProbe.value.presentedFingerprintSha256 ?? null,
          expectedAlgorithm: rdProbe.value.presentedAlgorithm ?? null,
          certSubject: rdProbe.value.certSubject ?? null,
          certNotAfter: rdProbe.value.certNotAfter ?? null,
          savePassword: savePassword.value,
          width: rdProfile.value.width,
          height: rdProfile.value.height,
        },
        password.value || null,
      );
      if (summary) {
        sessions.registerExternalSession(summary, rdProfile.value.name);
        ui.closeProtocolConnect();
      }
    } else if (ftpProbe.value && ftpProfile.value) {
      const summary = await protocols.connectFtp({
        profileId: ftpProbe.value.profileId,
        password: password.value || null,
        savePassword: savePassword.value,
        acceptTrust: needsTrustDecision.value && trustAccepted.value,
        allowInsecurePlain: insecureAccepted.value,
        expectedFingerprintSha256: ftpProbe.value.presentedFingerprintSha256 ?? null,
        expectedAlgorithm: ftpProbe.value.presentedAlgorithm ?? null,
        certSubject: ftpProbe.value.certSubject ?? null,
        certNotAfter: ftpProbe.value.certNotAfter ?? null,
      });
      if (summary) {
        sessions.registerExternalSession(summary, ftpProfile.value.name);
        ui.closeProtocolConnect();
      }
    }
  } finally {
    connecting.value = false;
  }
}

onMounted(() => {
  window.addEventListener('keydown', onKeydown);
  void runProbe();
});

onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKeydown);
});
</script>

<template>
  <div class="dialog-layer" @mousedown.self="close" @keydown.esc="close">
    <form class="dialog protocol-connect-dialog" role="dialog" aria-modal="true" aria-labelledby="protocol-connect-title" @submit.prevent="submit">
      <header class="dialog-header">
        <div>
          <ShieldAlert v-if="isChangedCert || requiresInsecureConfirmation" :size="15" />
          <ShieldCheck v-else :size="15" />
          <strong id="protocol-connect-title">{{ t('protocols.connectDialogTitle') }}</strong>
        </div>
        <button type="button" class="icon-button" aria-label="Close" @click="close"><X :size="14" /></button>
      </header>

      <div class="dialog-body protocol-connect-body">
        <p v-if="endpointTitle" class="protocol-connect-target">{{ endpointTitle }}</p>

        <div v-if="probing" class="protocol-connect-loading">
          <LoaderCircle :size="15" class="spin" />
          <span>{{ t('protocols.probing') }}</span>
        </div>

        <template v-else-if="rdProbe || ftpProbe">
          <div v-if="presentedFingerprint" class="protocol-cert-card">
            <div class="protocol-cert-row"><small>SHA-256</small><code>{{ presentedFingerprint }}</code></div>
            <div v-if="certSubject" class="protocol-cert-row"><small>{{ t('remoteDesktop.certSubject') }}</small><span>{{ certSubject }}</span></div>
            <div v-if="certNotAfter" class="protocol-cert-row"><small>{{ t('remoteDesktop.certNotAfter') }}</small><span>{{ certNotAfter }}</span></div>
            <p v-if="isChangedCert && previousFingerprint" class="dialog-note danger" role="alert">
              <ShieldAlert :size="14" />
              <span>{{ t('remoteDesktop.certChangedWarning', { previous: previousFingerprint }) }}</span>
            </p>
            <label v-if="needsTrustDecision" class="connect-checkbox">
              <input v-model="trustAccepted" type="checkbox">
              <span>{{ t(isChangedCert ? 'remoteDesktop.confirmChangedCert' : 'remoteDesktop.confirmFirstCert') }}</span>
            </label>
          </div>

          <label v-if="requiresInsecureConfirmation" class="dialog-note danger connect-checkbox">
            <input v-model="insecureAccepted" type="checkbox">
            <span>{{ target?.kind === 'ftp' ? t('protocols.ftpPlainConfirm') : t('remoteDesktop.confirmInsecureDirect') }}</span>
          </label>

          <div v-if="requiresPassword" class="protocol-password-block">
            <label class="field">
              <span>{{ t('profile.authPassword') }}</span>
              <input v-model="password" type="password" :placeholder="t('password.placeholder')" autocomplete="current-password">
            </label>
            <label class="connect-checkbox">
              <input v-model="savePassword" type="checkbox">
              <span>{{ t('password.save') }}</span>
            </label>
          </div>
        </template>

        <p v-if="lastError" class="form-error" role="alert">
          {{ t(lastError as Parameters<typeof t>[0]) }}
        </p>
      </div>

      <footer class="dialog-footer">
        <button type="button" class="button" :disabled="connecting" @click="close">{{ t('profile.cancel') }}</button>
        <button v-if="!probing && !rdProbe && !ftpProbe" type="button" class="button primary" @click="runProbe">
          {{ t('protocols.retryProbe') }}
        </button>
        <button v-else type="submit" class="button primary" :disabled="!canSubmit">
          {{ target?.kind === 'ftp' ? t('protocols.openFtpWorkspace') : t('remoteDesktop.openTab') }}
        </button>
      </footer>
    </form>
  </div>
</template>

<style scoped>
.protocol-connect-dialog {
  width: min(520px, calc(100vw - 32px));
  grid-template-rows: 46px minmax(0, 1fr) 52px;
}
.protocol-connect-body {
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 16px 20px;
}
.protocol-connect-target {
  margin: 0;
  font-size: 0.8571rem;
  font-weight: 600;
  color: hsl(var(--foreground));
}
.protocol-connect-loading {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 12px;
  border-radius: var(--radius-card);
  background: hsl(var(--surface-inset));
  color: hsl(var(--muted-foreground));
  font-size: 0.8571rem;
}
.protocol-cert-card {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 12px 14px;
  border-radius: var(--radius-card);
  border: 1px solid hsl(var(--border));
  background: hsl(var(--surface-inset));
}
.protocol-cert-row {
  display: flex;
  flex-direction: column;
  gap: 2px;
  font-size: 0.7857rem;
  color: hsl(var(--text-secondary, var(--muted-foreground)));
}
.protocol-cert-row code {
  font-family: var(--font-mono);
  font-size: 0.75rem;
  color: hsl(var(--foreground));
  word-break: break-all;
}
.protocol-password-block {
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.connect-checkbox {
  display: flex;
  flex-direction: row;
  align-items: center;
  gap: 8px;
  font-size: 0.8571rem;
  color: hsl(var(--foreground));
  cursor: pointer;
}
.connect-checkbox input[type='checkbox'] {
  width: 15px;
  height: 15px;
  min-height: 15px;
  flex: 0 0 auto;
  margin: 0;
}
</style>
