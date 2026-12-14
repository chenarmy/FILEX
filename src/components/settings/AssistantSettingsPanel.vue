<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import { AlertTriangle, Bot, ExternalLink, KeyRound, ShieldAlert, ShieldCheck } from 'lucide-vue-next';
import { t } from '@/i18n';
import { assistantExecPolicyRank } from '@/domain/assistantExec';
import {
  assistantEndpointAllowsKeyless,
  assistantProviderPresetById,
  assistantProviderPresets,
  assistantSuggestedModels,
  matchAssistantProviderPreset,
  normalizeAssistantEndpoint,
  type AssistantProviderPresetId,
} from '@/domain/assistantProviders';
import { useAssistantStore } from '@/stores/assistant';
import { useUiStore } from '@/stores/ui';
import type { AssistantExecPolicy } from '@/types/contracts';

const props = defineProps<{
  execPolicy: AssistantExecPolicy;
}>();

const emit = defineEmits<{
  'update:execPolicy': [value: AssistantExecPolicy];
}>();

const assistant = useAssistantStore();
const ui = useUiStore();
const providerPresetId = ref<AssistantProviderPresetId>('openai');
const endpoint = ref('');
const model = ref('');
const apiKey = ref('');
const saving = ref(false);
const consentSaving = ref(false);
const error = ref<Parameters<typeof t>[0] | null>(null);
const dirty = ref(false);

const selectedPreset = computed(() => assistantProviderPresetById(providerPresetId.value));
const suggestedModels = computed(() => assistantSuggestedModels(providerPresetId.value, model.value));
const keyOptional = computed(() => assistantEndpointAllowsKeyless(endpoint.value));
const endpointChanged = computed(() => normalizeAssistantEndpoint(endpoint.value) !== assistant.provider.endpoint);
const canKeepCredential = computed(() => assistant.provider.configured && !endpointChanged.value);
const providerLabel = computed(() => matchAssistantProviderPreset(assistant.provider.endpoint).name);
const providerDestination = computed(() => {
  try {
    return new URL(assistant.provider.endpoint).origin;
  } catch {
    return assistant.provider.endpoint.slice(0, 160);
  }
});

function reset(): void {
  const preset = assistant.provider.endpoint
    ? matchAssistantProviderPreset(assistant.provider.endpoint)
    : assistantProviderPresetById('openai');
  providerPresetId.value = preset.id;
  endpoint.value = assistant.provider.endpoint || preset.endpoint;
  model.value = assistant.provider.model || preset.defaultModel;
  apiKey.value = '';
  error.value = null;
  dirty.value = false;
}

function selectPreset(event: Event): void {
  const next = (event.currentTarget as HTMLSelectElement).value as AssistantProviderPresetId;
  providerPresetId.value = next;
  const preset = assistantProviderPresetById(next);
  endpoint.value = preset.endpoint;
  model.value = preset.defaultModel;
  apiKey.value = '';
  error.value = null;
  dirty.value = true;
}

async function save(): Promise<boolean> {
  if (saving.value) return false;
  if (!dirty.value) {
    error.value = null;
    return true;
  }
  const normalizedEndpoint = normalizeAssistantEndpoint(endpoint.value);
  const normalizedModel = model.value.trim();
  if (!normalizedEndpoint || !normalizedModel || normalizedModel.length > 120) {
    error.value = 'errors.assistantConfigInvalid';
    return false;
  }

  const endpointChangedNow = normalizedEndpoint !== assistant.provider.endpoint;
  const modelChangedNow = normalizedModel !== assistant.provider.model;
  const hasNewCredential = apiKey.value.trim().length > 0;
  if (!hasNewCredential && !keyOptional.value && (!assistant.provider.configured || endpointChangedNow)) {
    error.value = 'settings.assistantCredentialRequired';
    return false;
  }
  if (!endpointChangedNow && !modelChangedNow && !hasNewCredential) {
    error.value = null;
    return true;
  }

  saving.value = true;
  error.value = null;
  try {
    const saved = endpointChangedNow || hasNewCredential || !assistant.provider.configured
      ? await assistant.configure({
        endpoint: normalizedEndpoint,
        model: normalizedModel,
        apiKey: apiKey.value,
      })
      : await assistant.setModel(normalizedModel);
    if (!saved) {
      error.value = (assistant.error as Parameters<typeof t>[0] | null) ?? 'errors.assistantConfigSaveFailed';
      return false;
    }
    apiKey.value = '';
    reset();
    return true;
  } finally {
    saving.value = false;
  }
}

async function updateConsent(event: Event): Promise<void> {
  const input = event.currentTarget as HTMLInputElement;
  consentSaving.value = true;
  error.value = null;
  try {
    const saved = await assistant.setProviderConsent(input.checked);
    if (!saved) {
      input.checked = assistant.provider.externalDataConsent;
      error.value = (assistant.error as Parameters<typeof t>[0] | null) ?? 'errors.assistantConfigSaveFailed';
    }
  } finally {
    consentSaving.value = false;
  }
}

function markDirty(): void {
  dirty.value = true;
}

async function chooseExecPolicy(nextPolicy: AssistantExecPolicy): Promise<void> {
  if (props.execPolicy === nextPolicy || saving.value) return;
  if (assistantExecPolicyRank(nextPolicy) > assistantExecPolicyRank(props.execPolicy)) {
    const isFullAccess = nextPolicy === 'full_access';
    const accepted = await ui.confirm({
      title: t(isFullAccess ? 'assistant.execPolicyFullAccessConfirmTitle' : 'assistant.execPolicyNonDestructiveConfirmTitle'),
      message: t(isFullAccess ? 'assistant.execPolicyFullAccessConfirmMessage' : 'assistant.execPolicyNonDestructiveConfirmMessage'),
      confirmLabel: t(isFullAccess ? 'assistant.execPolicyFullAccessConfirmAction' : 'assistant.execPolicyNonDestructiveConfirmAction'),
      danger: isFullAccess,
    });
    if (!accepted) return;
  }
  emit('update:execPolicy', nextPolicy);
}

onMounted(async () => {
  await assistant.initialize();
  reset();
  if (assistant.error) error.value = assistant.error as Parameters<typeof t>[0];
});

defineExpose({ save, reset });
</script>

<template>
  <section class="assistant-settings-panel">
    <header class="assistant-settings-heading">
      <div>
        <span class="assistant-settings-icon"><Bot :size="15" /></span>
        <div>
          <h2>{{ t('settings.assistant') }}</h2>
          <p>{{ t('settings.assistantHelp') }}</p>
        </div>
      </div>
      <span class="status-pill" :class="{ available: assistant.provider.configured, pending: !assistant.provider.configured }">
        {{ assistant.provider.configured ? t('settings.assistantConfigured') : t('settings.assistantNotConfigured') }}
      </span>
    </header>

    <div v-if="assistant.provider.configured" class="assistant-settings-current">
      <div><span>{{ t('settings.assistantActiveProvider') }}</span><strong>{{ providerLabel }}</strong></div>
      <div><span>{{ t('settings.assistantActiveModel') }}</span><strong class="mono">{{ assistant.provider.model }}</strong></div>
      <div><span>{{ t('settings.assistantDestination') }}</span><strong class="mono">{{ providerDestination }}</strong></div>
    </div>

    <div class="assistant-settings-fields">
      <label class="field">
        <span>{{ t('settings.assistantProvider') }}</span>
        <select data-testid="assistant-provider-select" :value="providerPresetId" @change="selectPreset">
          <option v-for="preset in assistantProviderPresets" :key="preset.id" :value="preset.id">{{ preset.name }}</option>
        </select>
        <small>{{ t('settings.assistantProviderHelp') }}</small>
      </label>
      <label class="field">
        <span>{{ t('assistant.endpoint') }}</span>
        <input v-model="endpoint" type="url" spellcheck="false" placeholder="https://api.example.com/v1" @input="markDirty">
        <small>{{ t('settings.assistantEndpointHelp') }}</small>
      </label>
      <label class="field">
        <span>{{ t('assistant.model') }}</span>
        <input
          v-model="model"
          list="assistant-model-suggestions"
          autocomplete="off"
          spellcheck="false"
          maxlength="120"
          :placeholder="selectedPreset.defaultModel || 'model-id'"
          @input="markDirty"
        >
        <datalist id="assistant-model-suggestions">
          <option v-for="suggestion in suggestedModels" :key="suggestion" :value="suggestion" />
        </datalist>
        <small>{{ t('settings.assistantModelHelp') }}</small>
      </label>
      <label class="field">
        <span>{{ t('assistant.apiKey') }}</span>
        <input
          v-model="apiKey"
          type="password"
          autocomplete="new-password"
          :placeholder="keyOptional
            ? t('settings.assistantNoKeyNeeded')
            : canKeepCredential
              ? t('settings.assistantKeepCredential')
              : t('assistant.keyOnlyInKeyring')"
          @input="markDirty"
        >
        <small>{{ t('assistant.keyringNotice') }}</small>
      </label>
    </div>

    <div class="assistant-settings-notice">
      <KeyRound :size="14" />
      <div>
        <strong>{{ t('settings.assistantCredentialPolicy') }}</strong>
        <p>{{ keyOptional ? t('settings.assistantLoopbackPolicy') : t('settings.assistantRemotePolicy') }}</p>
      </div>
    </div>

    <div
      class="assistant-settings-consent"
      :class="{ granted: assistant.provider.configured && assistant.provider.externalDataConsent }"
    >
      <div class="assistant-consent-copy">
        <span class="assistant-consent-icon" aria-hidden="true">
          <ShieldCheck v-if="assistant.provider.configured && assistant.provider.externalDataConsent" :size="14" />
          <ShieldAlert v-else :size="14" />
        </span>
        <div class="assistant-consent-text">
          <strong>{{ t('settings.assistantConsent') }}</strong>
          <small class="assistant-consent-recipient mono">{{ t('assistant.providerRecipient', { endpoint: providerDestination || t('settings.assistantNotConfigured') }) }}</small>
          <small>{{ t('assistant.providerPrivacyNotice') }}</small>
        </div>
      </div>
      <label class="switch" :class="{ disabled: !assistant.provider.configured || consentSaving || saving }">
        <input
          type="checkbox"
          :checked="assistant.provider.externalDataConsent"
          :disabled="!assistant.provider.configured || consentSaving || saving"
          @change="updateConsent"
        >
        <span />
      </label>
    </div>

    <div
      class="setting-row mcp-access-row"
      :class="{
        'mcp-non-destructive-row': props.execPolicy === 'non_destructive',
        'mcp-full-access-row': props.execPolicy === 'full_access',
      }"
    >
      <div class="mcp-access-header">
        <strong>{{ t('settings.assistantExecPolicy') }}</strong>
        <small>{{ t('settings.assistantExecPolicyHelp') }}</small>
      </div>
      <div class="mcp-access-options" role="radiogroup" :aria-label="t('settings.assistantExecPolicy')">
        <button
          type="button"
          role="radio"
          class="mcp-access-option read-only"
          :class="{ selected: props.execPolicy === 'read_only' }"
          :aria-checked="props.execPolicy === 'read_only'"
          @click="chooseExecPolicy('read_only')"
        >
          <span class="mcp-access-option-head">
            <span class="mcp-access-option-icon" aria-hidden="true"><ShieldCheck :size="13" /></span>
            <strong>{{ t('assistant.execPolicyReadOnly') }}</strong>
            <span class="mcp-access-radio" aria-hidden="true" />
          </span>
          <small>{{ t('assistant.execPolicyReadOnlyHelp') }}</small>
        </button>
        <button
          type="button"
          role="radio"
          class="mcp-access-option non-destructive"
          :class="{ selected: props.execPolicy === 'non_destructive' }"
          :aria-checked="props.execPolicy === 'non_destructive'"
          @click="chooseExecPolicy('non_destructive')"
        >
          <span class="mcp-access-option-head">
            <span class="mcp-access-option-icon" aria-hidden="true"><ShieldAlert :size="13" /></span>
            <strong>{{ t('assistant.execPolicyNonDestructive') }}</strong>
            <span class="mcp-access-radio" aria-hidden="true" />
          </span>
          <small>{{ t('assistant.execPolicyNonDestructiveHelp') }}</small>
        </button>
        <button
          type="button"
          role="radio"
          class="mcp-access-option full-access"
          :class="{ selected: props.execPolicy === 'full_access' }"
          :aria-checked="props.execPolicy === 'full_access'"
          @click="chooseExecPolicy('full_access')"
        >
          <span class="mcp-access-option-head">
            <span class="mcp-access-option-icon" aria-hidden="true"><AlertTriangle :size="13" /></span>
            <strong>{{ t('assistant.execPolicyFullAccess') }}</strong>
            <span class="mcp-access-radio" aria-hidden="true" />
          </span>
          <small>{{ t('assistant.execPolicyFullAccessHelp') }}</small>
        </button>
      </div>
    </div>

    <p v-if="props.execPolicy === 'full_access'" class="mcp-full-access-warning" role="alert">
      <AlertTriangle :size="14" aria-hidden="true" />
      <span>{{ t('assistant.execPolicyFullAccessWarning') }}</span>
    </p>
    <p v-else-if="props.execPolicy === 'non_destructive'" class="mcp-non-destructive-warning" role="status">
      <ShieldAlert :size="14" aria-hidden="true" />
      <span>{{ t('assistant.execPolicyNonDestructiveWarning') }}</span>
    </p>
    <p v-else class="settings-license-note">{{ t('settings.assistantExecPolicyReadOnlyNotice') }}</p>

    <p class="assistant-settings-disclosure">
      <ExternalLink :size="13" />
      <span>{{ assistant.provider.configured && assistant.provider.externalDataConsent
        ? t('settings.assistantConsentGranted')
        : t('settings.assistantConsentRequired') }}</span>
    </p>
    <p v-if="error" class="form-error assistant-settings-error" role="alert">{{ t(error) }}</p>
    <p class="assistant-settings-footnote"><ShieldCheck :size="13" />{{ t('settings.assistantHistoryBackupNote') }}</p>
  </section>
</template>
