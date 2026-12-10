<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import {
  Activity,
  AlertTriangle,
  Bot,
  Check,
  ChevronDown,
  Compass,
  Copy,
  Cpu,
  Database,
  Eraser,
  ExternalLink,
  KeyRound,
  MessageSquare,
  Paperclip,
  Pencil,
  Play,
  Plug,
  Plus,
  Send,
  Server,
  Settings2,
  ShieldAlert,
  ShieldCheck,
  Sparkles,
  Square,
  Terminal,
  Trash2,
  WandSparkles,
  X,
} from 'lucide-vue-next';
import { t } from '@/i18n';
import {
  releaseAssistantContextFile,
  selectAssistantContextFile,
  type AssistantContextFileReference,
  type AssistantMode,
} from '@/api/domain/assistantApi';
import {
  ASSISTANT_RECENT_CONVERSATIONS_LIMIT,
  recentAssistantConversations,
} from '@/domain/assistantConversations';
import { assistantExecPolicyRank, stripAssistantExecFence } from '@/domain/assistantExec';
import {
  assistantSuggestedModels,
  matchAssistantProviderPreset,
} from '@/domain/assistantProviders';
import AssistantConversationsDialog from '@/components/assistant/AssistantConversationsDialog.vue';
import AssistantMarkdown from '@/components/assistant/AssistantMarkdown.vue';
import { useAssistantStore, type AssistantContinuationReason, type AssistantMessage } from '@/stores/assistant';
import { useConnectionsStore } from '@/stores/connections';
import { useEventsStore } from '@/stores/events';
import { useMonitorStore } from '@/stores/monitor';
import { useSessionsStore } from '@/stores/sessions';
import { useTransfersStore } from '@/stores/transfers';
import { useTunnelsStore } from '@/stores/tunnels';
import { useUiStore } from '@/stores/ui';
import type { AssistantDraftProposalV1, AssistantExecPolicy, AssistantProposalTargetSnapshot, ConnectionProfile, SessionSummary } from '@/types/contracts';

const assistant = useAssistantStore();
const connections = useConnectionsStore();
const events = useEventsStore();
const monitor = useMonitorStore();
const sessions = useSessionsStore();
const transfers = useTransfersStore();
const tunnels = useTunnelsStore();
const ui = useUiStore();

const mode = ref<AssistantMode>('explain');
const prompt = ref('');
const attachSession = ref(false);
const attachEvents = ref(false);
const attachMonitor = ref(false);
const attachTransfers = ref(false);
const attachTunnelFailure = ref(false);
const selectedTunnelFailureId = ref('');
const attachTerminalSelection = ref(false);
const contextFiles = ref<AssistantContextFileReference[]>([]);
const contextFileBusy = ref(false);
const contextFileError = ref<string | null>(null);
const assistantSendInProgress = ref(false);
const consentSaving = ref(false);
const contextOpen = ref(false);
const conversationMenuOpen = ref(false);
const conversationsDialogOpen = ref(false);
const modelMenuOpen = ref(false);
const targetMenuOpen = ref(false);
const customModel = ref('');
const editingConversationTitle = ref(false);
const conversationTitleDraft = ref('');
const transcriptRef = ref<HTMLElement | null>(null);
const composerRef = ref<HTMLTextAreaElement | null>(null);
const conversationMenuRef = ref<HTMLElement | null>(null);
const modelMenuRef = ref<HTMLElement | null>(null);
const targetMenuRef = ref<HTMLElement | null>(null);
const copiedCommands = ref<Record<string, boolean>>({});
let releaseContextOnCompletion = false;
let panelUnmounted = false;
const copyTimers = new Set<number>();

const selectedTargetSessions = computed(() => assistant.selectedTargetSessions);
const primaryTargetSession = computed(() => (
  selectedTargetSessions.value.find((item) => item.id === sessions.activeSessionId)
  ?? selectedTargetSessions.value[0]
  ?? null
));
const connectedSshSession = computed(() => primaryTargetSession.value);

function sessionTargetName(session: SessionSummary): string {
  return sessions.profileForSession(session)?.name?.trim() || `${session.username}@${session.host}`;
}

const targetPillLabel = computed(() => {
  const count = selectedTargetSessions.value.length;
  if (count === 0) {
    if (assistant.disconnectedRememberedProfiles.length > 0) {
      const firstRemembered = assistant.disconnectedRememberedProfiles[0];
      return firstRemembered
        ? t('assistant.targetRememberedOffline', { name: firstRemembered.name })
        : t('assistant.targetNone');
    }
    return t('assistant.targetNone');
  }
  if (count === 1) {
    const [only] = selectedTargetSessions.value;
    return only ? sessionTargetName(only) : t('assistant.targetNone');
  }
  return t('assistant.targetMultiCount', { count });
});

const targetPillTitle = computed(() => {
  if (selectedTargetSessions.value.length === 0) {
    if (assistant.disconnectedRememberedProfiles.length > 0) {
      return assistant.disconnectedRememberedProfiles.map((profile) => `${profile.name} (${profile.host}:${profile.port})`).join(', ');
    }
    return t('assistant.targetMenuLabel');
  }
  return selectedTargetSessions.value
    .map((session) => `${sessionTargetName(session)} (${session.username}@${session.host}:${session.port})`)
    .join(', ');
});
const assistantWorking = computed(() => assistant.busy || assistant.execBusy);
const latestPendingExecMessage = computed(() => [...assistant.messages]
  .reverse()
  .find((item) => item.execAction?.status === 'pending_approval' && !item.execAction.stale)
  ?? null);

const activeConversation = computed(() => assistant.conversations.find((conversation) => conversation.id === assistant.activeConversationId));
const activeConversationTitle = computed(() => activeConversation.value?.title || t('assistant.newConversation'));
const recentConversations = computed(() => recentAssistantConversations(assistant.conversations, ASSISTANT_RECENT_CONVERSATIONS_LIMIT));
const hasMoreConversations = computed(() => assistant.conversations.length > ASSISTANT_RECENT_CONVERSATIONS_LIMIT);
const providerPreset = computed(() => matchAssistantProviderPreset(assistant.provider.endpoint));
const providerLabel = computed(() => assistant.provider.endpoint ? providerPreset.value.name : t('settings.assistantNotConfigured'));
const modelSuggestions = computed(() => assistantSuggestedModels(providerPreset.value.id, assistant.provider.model));
const providerDestination = computed(() => {
  try {
    return new URL(assistant.provider.endpoint).origin;
  } catch {
    return assistant.provider.endpoint.slice(0, 160);
  }
});

watch(() => ui.assistantTerminalSelection, (selection) => {
  attachTerminalSelection.value = selection !== null;
  if (selection && connectedSshSession.value) {
    attachSession.value = true;
  }
}, { immediate: true });

watch(() => ui.assistantFocusToken, () => {
  void nextTick(() => composerRef.value?.focus());
});

const errorText = computed(() => assistant.error ? t(assistant.error as Parameters<typeof t>[0]) : '');
const contextFileErrorText = computed(() => contextFileError.value
  ? t(contextFileError.value as Parameters<typeof t>[0])
  : '');
const cancelErrorText = computed(() => assistant.cancelError ? t(assistant.cancelError as Parameters<typeof t>[0]) : '');
const historyErrorText = computed(() => assistant.historyError ? t(assistant.historyError as Parameters<typeof t>[0]) : '');

const recentEvents = computed(() => events.entries
  .filter((event) => event.severity === 'warning' || event.severity === 'error')
  .slice(0, 8));
const recentTransfers = computed(() => {
  const profileId = sessions.activeSession?.profileId ?? connections.activeProfile?.id;
  if (!profileId) return [];
  return transfers.tasks
    .filter((task) => task.profileId === profileId)
    .slice()
    .sort((left, right) => right.updatedAtMs - left.updatedAtMs)
    .slice(0, 5);
});
const failedTunnels = computed(() => tunnels.tunnels.filter((tunnel) => tunnel.state === 'failed' && tunnel.lastError !== null));
const selectedTunnelFailure = computed(() => failedTunnels.value.find((tunnel) => tunnel.id === selectedTunnelFailureId.value) ?? null);
const selectedTunnelTargetHost = computed(() => selectedTunnelFailure.value
  ? safeTunnelTargetHost(selectedTunnelFailure.value.targetHost)
  : null);

watch(failedTunnels, (failures) => {
  if (selectedTunnelFailureId.value && !failures.some((tunnel) => tunnel.id === selectedTunnelFailureId.value)) {
    selectedTunnelFailureId.value = '';
    attachTunnelFailure.value = false;
  }
});

const selectedContext = computed(() => {
  const items: Array<Record<string, unknown>> = [];
  const labels: string[] = [];
  const includeTargets = selectedTargetSessions.value.length > 0
    && (attachSession.value || mode.value === 'diagnose' || selectedTargetSessions.value.length > 1);
  if (includeTargets) {
    if (selectedTargetSessions.value.length === 1) {
      const [session] = selectedTargetSessions.value;
      if (session) {
        items.push({
          kind: 'active-session-summary',
          sessionId: session.id,
          state: session.state,
          host: session.host,
          port: session.port,
          username: session.username,
          profileName: sessions.profileForSession(session)?.name ?? null,
          environment: sessions.profileForSession(session)?.environment ?? null,
        });
        labels.push(t('assistant.disclosureSessionTarget', { name: sessionTargetName(session) }));
      }
    } else {
      items.push({
        kind: 'multi-session-collaboration-targets',
        targets: selectedTargetSessions.value.map((session) => ({
          sessionId: session.id,
          profileName: sessionTargetName(session),
          host: session.host,
          port: session.port,
          username: session.username,
          state: session.state,
          environment: sessions.profileForSession(session)?.environment ?? null,
          isActiveTab: session.id === sessions.activeSessionId,
        })),
      });
      labels.push(t('assistant.disclosureMultiSessions', { count: selectedTargetSessions.value.length }));
    }
  } else if (attachSession.value && sessions.activeSession) {
    const session = sessions.activeSession;
    items.push({
      kind: 'active-session-summary',
      sessionId: session.id,
      state: session.state,
      host: session.host,
      port: session.port,
      username: session.username,
      profileName: sessions.profileForId(session.profileId)?.name ?? null,
    });
    labels.push(t('assistant.disclosureSession'));
  }
  if (attachTerminalSelection.value && ui.assistantTerminalSelection) {
    const selection = ui.assistantTerminalSelection;
    items.push({
      kind: 'user-selected-terminal-output',
      host: selection.host,
      text: selection.text,
      truncated: selection.truncated,
    });
    labels.push(t('assistant.disclosureTerminalSelection', { host: selection.host }));
  }
  if (attachEvents.value && recentEvents.value.length > 0) {
    items.push({
      kind: 'recent-events',
      events: recentEvents.value.map(({ category, severity, code, occurredAt }) => ({ category, severity, code, occurredAt })),
    });
    labels.push(t('assistant.disclosureEvents', { count: recentEvents.value.length }));
  }
  if (attachMonitor.value && monitor.snapshot) {
    const {
      state,
      collectedAtMs,
      hostname,
      osName,
      uptimeSeconds,
      loadOne,
      cpuPercent,
      memoryTotalKib,
      memoryAvailableKib,
      swapTotalKib,
      swapUsedKib,
      rootTotalKib,
      rootAvailableKib,
      networkReceiveBytesPerSecond,
      networkTransmitBytesPerSecond,
    } = monitor.snapshot;
    items.push({
      kind: 'system-monitor-summary',
      state: monitor.displayState === 'stale' ? 'stale' : state,
      collectedAtMs,
      hostname,
      osName,
      uptimeSeconds,
      loadOne,
      cpuPercent,
      memoryTotalKib,
      memoryAvailableKib,
      swapTotalKib,
      swapUsedKib,
      rootTotalKib,
      rootAvailableKib,
      networkReceiveBytesPerSecond,
      networkTransmitBytesPerSecond,
    });
    labels.push(t('assistant.disclosureMonitor'));
  }
  if (attachTransfers.value && recentTransfers.value.length > 0) {
    items.push({
      kind: 'recent-transfers',
      transfers: recentTransfers.value.map(({ direction, state, bytesTransferred, totalBytes, error }) => ({
        direction,
        state,
        bytesTransferred,
        totalBytes,
        errorCode: error?.code ?? null,
      })),
    });
    labels.push(t('assistant.disclosureTransfers', { count: recentTransfers.value.length }));
  }
  if (attachTunnelFailure.value && selectedTunnelFailure.value) {
    const tunnel = selectedTunnelFailure.value;
    items.push({
      kind: 'tunnel-failure-summary',
      tunnelKind: tunnel.kind,
      state: tunnel.state,
      bindHost: tunnel.bindHost,
      bindPort: tunnel.bindPort,
      targetHost: safeTunnelTargetHost(tunnel.targetHost),
      targetPort: tunnel.targetPort,
      errorCode: tunnel.lastError?.code ?? null,
    });
    labels.push(t('assistant.disclosureTunnelFailure'));
  }
  return {
    value: items.length > 0 ? JSON.stringify({ kind: 'user-selected-filex-context', items }) : null,
    labels,
  };
});
const approvedContext = computed(() => selectedContext.value.value);
const historyForDisclosure = computed(() => assistant.messages
  .filter((item) => item.status === 'complete' && item.content.trim())
  .slice(-12));
const approximateOutgoingSize = computed(() => {
  const text = [prompt.value, approvedContext.value ?? '', ...historyForDisclosure.value.map((item) => item.content)].join('\n');
  const selectedFileBytes = contextFiles.value.reduce((total, file) => total + file.byteLength, 0);
  const bytes = new TextEncoder().encode(text).byteLength + selectedFileBytes;
  return formatByteLength(bytes);
});
const disclosure = computed(() => {
  const labels = [t('assistant.disclosurePrompt')];
  labels.push(...selectedContext.value.labels);
  if (contextFiles.value.length === 1) {
    const [selectedFile] = contextFiles.value;
    if (selectedFile) labels.push(t('assistant.disclosureLocalFile', { extension: selectedFile.extension }));
  } else if (contextFiles.value.length > 1) {
    labels.push(t('assistant.disclosureLocalFiles', { count: contextFiles.value.length }));
  }
  if (historyForDisclosure.value.length > 0) labels.push(t('assistant.disclosureHistory'));
  return `${labels.join('、')} · ${t('assistant.disclosureApproxSize', { size: approximateOutgoingSize.value })}`;
});
const contextCount = computed(() => selectedContext.value.labels.length + contextFiles.value.length);

watch(
  () => {
    const last = assistant.messages[assistant.messages.length - 1];
    return `${assistant.messages.length}:${last?.status ?? ''}:${last?.content.length ?? 0}:${last?.execAction?.status ?? ''}`;
  },
  () => void scrollToBottom(),
);

function formatByteLength(bytes: number): string {
  return bytes < 1_024 ? `${bytes} B` : `${(bytes / 1_024).toFixed(1)} KiB`;
}

async function scrollToBottom(): Promise<void> {
  await nextTick();
  const transcript = transcriptRef.value;
  if (transcript) transcript.scrollTop = transcript.scrollHeight;
}

function closeMenus(): void {
  conversationMenuOpen.value = false;
  modelMenuOpen.value = false;
  targetMenuOpen.value = false;
}

function openConversationsDialog(): void {
  closeMenus();
  editingConversationTitle.value = false;
  conversationsDialogOpen.value = true;
}

function focusComposer(): void {
  void nextTick(() => composerRef.value?.focus());
}

function handleDocumentPointerDown(event: PointerEvent): void {
  const target = event.target;
  if (!(target instanceof Node)) return;
  if (conversationMenuOpen.value && !conversationMenuRef.value?.contains(target)) {
    conversationMenuOpen.value = false;
  }
  if (modelMenuOpen.value && !modelMenuRef.value?.contains(target)) {
    modelMenuOpen.value = false;
  }
  if (targetMenuOpen.value && !targetMenuRef.value?.contains(target)) {
    targetMenuOpen.value = false;
  }
}

function toggleTargetMenu(): void {
  conversationMenuOpen.value = false;
  modelMenuOpen.value = false;
  editingConversationTitle.value = false;
  targetMenuOpen.value = !targetMenuOpen.value;
}

async function connectRememberedProfile(profile: ConnectionProfile): Promise<void> {
  targetMenuOpen.value = false;
  await sessions.begin(profile);
}

function openAssistantSettings(): void {
  closeMenus();
  ui.openSettings('assistant');
}

function closeAssistant(): void {
  closeMenus();
  ui.assistantOpen = false;
}

function toggleConversationMenu(): void {
  conversationMenuOpen.value = !conversationMenuOpen.value;
  modelMenuOpen.value = false;
  editingConversationTitle.value = false;
}

function toggleModelMenu(): void {
  if (!assistant.provider.configured) {
    openAssistantSettings();
    return;
  }
  if (assistant.busy || assistant.historySaving) return;
  conversationMenuOpen.value = false;
  editingConversationTitle.value = false;
  customModel.value = assistant.provider.model;
  modelMenuOpen.value = !modelMenuOpen.value;
}

function showCopied(key: string): void {
  copiedCommands.value = { ...copiedCommands.value, [key]: true };
  const timer = window.setTimeout(() => {
    const next = { ...copiedCommands.value };
    delete next[key];
    copiedCommands.value = next;
    copyTimers.delete(timer);
  }, 1_800);
  copyTimers.add(timer);
}

async function copyText(text: string, key: string): Promise<void> {
  try {
    if (!navigator.clipboard?.writeText) throw new Error('Clipboard unavailable');
    await navigator.clipboard.writeText(text);
    showCopied(key);
  } catch {
    ui.notify(t('assistant.copyFailed'));
  }
}

function notifyCopyFailure(): void {
  ui.notify(t('assistant.copyFailed'));
}

async function chooseContextFile(): Promise<void> {
  if (contextFiles.value.length >= 2 || contextFileBusy.value || assistant.busy || assistantSendInProgress.value) return;
  contextFileBusy.value = true;
  contextFileError.value = null;
  try {
    const result = await selectAssistantContextFile();
    if (!result.ok) {
      contextFileError.value = result.error.messageKey;
      return;
    }
    if (!result.data) return;
    if (panelUnmounted) {
      await releaseAssistantContextFile(result.data.id);
      return;
    }
    contextFiles.value = [...contextFiles.value, result.data];
    contextOpen.value = true;
  } finally {
    contextFileBusy.value = false;
  }
}

async function removeContextFile(id: string): Promise<void> {
  const selected = contextFiles.value.find((file) => file.id === id);
  contextFiles.value = contextFiles.value.filter((file) => file.id !== id);
  contextFileError.value = null;
  if (!selected) return;
  const result = await releaseAssistantContextFile(selected.id);
  if (!result.ok) contextFileError.value = result.error.messageKey;
}

async function updateProviderConsent(event: Event): Promise<void> {
  const input = event.currentTarget as HTMLInputElement;
  consentSaving.value = true;
  try {
    const saved = await assistant.setProviderConsent(input.checked);
    if (!saved) input.checked = assistant.provider.externalDataConsent;
  } finally {
    consentSaving.value = false;
  }
}

async function setModel(model: string): Promise<void> {
  if (!model.trim() || assistant.busy) return;
  if (model.trim() === assistant.provider.model) {
    modelMenuOpen.value = false;
    return;
  }
  if (await assistant.setModel(model.trim())) {
    modelMenuOpen.value = false;
    ui.notify(t('assistant.modelChanged'));
  }
}

function useQuickPrompt(kind: 'failure' | 'monitor' | 'plan' | 'diagnose'): void {
  mode.value = kind === 'plan' ? 'draft' : kind === 'diagnose' ? 'diagnose' : 'explain';
  if (kind === 'diagnose' && connectedSshSession.value) {
    attachSession.value = true;
  }
  const keys = {
    failure: 'assistant.quickExplainFailure',
    monitor: 'assistant.quickReviewMonitor',
    plan: 'assistant.quickDraftPlan',
    diagnose: 'assistant.quickDiagnoseServer',
  } as const;
  prompt.value = t(keys[kind]);
  void nextTick(() => composerRef.value?.focus());
}

function handleComposerKeydown(event: KeyboardEvent): void {
  if (event.isComposing || event.key !== 'Enter' || event.shiftKey || event.ctrlKey || event.metaKey || event.altKey) return;
  event.preventDefault();
  if (!assistantWorking.value) void send();
}

async function chooseExecPolicy(nextPolicy: AssistantExecPolicy): Promise<void> {
  if (assistant.execPolicy === nextPolicy || assistantWorking.value) return;
  if (assistantExecPolicyRank(nextPolicy) > assistantExecPolicyRank(assistant.execPolicy)) {
    const isFullAccess = nextPolicy === 'full_access';
    const accepted = await ui.confirm({
      title: t(isFullAccess ? 'assistant.execPolicyFullAccessConfirmTitle' : 'assistant.execPolicyNonDestructiveConfirmTitle'),
      message: t(isFullAccess ? 'assistant.execPolicyFullAccessConfirmMessage' : 'assistant.execPolicyNonDestructiveConfirmMessage'),
      confirmLabel: t(isFullAccess ? 'assistant.execPolicyFullAccessConfirmAction' : 'assistant.execPolicyNonDestructiveConfirmAction'),
      danger: isFullAccess,
    });
    if (!accepted) return;
  }
  await assistant.setExecPolicy(nextPolicy);
}

async function approvePendingExec(message: AssistantMessage, rememberForSession = false): Promise<void> {
  const action = message.execAction;
  if (!action || action.status !== 'pending_approval' || assistantWorking.value || action.stale) return;
  if (action.risk === 'destructive') {
    const targetLabel = action.targetLabel || (action.target ? `${action.target.host}:${action.target.port}` : '—');
    const accepted = await ui.confirm({
      title: t('assistant.execDestructiveConfirmTitle'),
      message: t('assistant.execDestructiveConfirmMessage', {
        target: targetLabel,
        command: action.command,
      }),
      confirmLabel: t('assistant.execApprove'),
      danger: true,
    });
    if (!accepted) return;
    await assistant.approveExecAction(message.id, false);
    return;
  }
  await assistant.approveExecAction(message.id, rememberForSession);
}

function handlePanelKeydown(event: KeyboardEvent): void {
  if (event.key === 'Escape') {
    closeMenus();
    return;
  }
  if (event.isComposing || !(event.ctrlKey || event.metaKey) || event.key !== 'Enter') return;
  const pending = latestPendingExecMessage.value;
  if (!pending || assistantWorking.value) return;
  const composerFocused = document.activeElement === composerRef.value;
  if (composerFocused && prompt.value.trim()) return;
  event.preventDefault();
  void approvePendingExec(pending, false);
}

async function send(): Promise<void> {
  if (consentSaving.value || assistantSendInProgress.value || assistantWorking.value) return;
  if (mode.value === 'diagnose' && !connectedSshSession.value) {
    ui.notify(t('assistant.diagnoseRequiresSsh'));
    return;
  }
  const sentContextFiles = [...contextFiles.value];
  const sentContextFileIds = sentContextFiles.map((file) => file.id);
  assistantSendInProgress.value = true;
  try {
    const active = (attachSession.value || mode.value === 'diagnose')
      ? (primaryTargetSession.value ?? sessions.activeSession)
      : null;
    const proposalTarget: AssistantProposalTargetSnapshot | null = mode.value === 'draft' && active
      ? {
        sessionId: active.id,
        generation: active.generation,
        host: active.host,
        port: active.port,
        state: active.state,
      }
      : null;
    const submitted = await assistant.send(
      prompt.value,
      mode.value,
      approvedContext.value,
      proposalTarget,
      sentContextFileIds,
    );
    if (submitted) prompt.value = '';
  } finally {
    assistantSendInProgress.value = false;
    if (releaseContextOnCompletion && sentContextFileIds.length > 0) {
      releaseContextOnCompletion = false;
      const sentIds = new Set(sentContextFileIds);
      contextFiles.value = contextFiles.value.filter((file) => !sentIds.has(file.id));
      sentContextFileIds.forEach((id) => void releaseAssistantContextFile(id));
    }
  }
}

async function stop(): Promise<void> {
  await assistant.cancel();
}

function proposalIsStale(proposal: AssistantDraftProposalV1): boolean {
  const target = proposal.target;
  if (!target) return false;
  if (proposal.stale) return true;
  const live = sessions.summaries.find((item) => item.id === target.sessionId);
  return !live
    || live.generation !== target.generation
    || live.host !== target.host
    || live.port !== target.port
    || live.state !== target.state;
}

function visibleAssistantText(message: AssistantMessage): string {
  let content = message.content;
  if (
    message.continuationReason !== 'malformed_exec'
    && (message.mode === 'diagnose' || message.execAction)
  ) {
    content = stripAssistantExecFence(content);
  }
  if (!message.proposal) return content;
  const proposalFence = message.proposal.kind === 'change-plan.draft'
    ? /\x60{3}filex-change-plan-v1[ \t]*\r?\n[\s\S]*?\x60{3}/i
    : /\x60{3}(?:bash|sh|zsh|shell|powershell|pwsh|cmd)[ \t]*\r?\n[\s\S]*?\x60{3}/gi;
  return content.replace(proposalFence, '').trim();
}

function continuationNoticeText(reason: AssistantContinuationReason): string {
  if (reason === 'truncated') return t('assistant.continueTruncated');
  if (reason === 'incomplete_stream') return t('assistant.continueIncompleteStream');
  if (reason === 'malformed_exec') return t('assistant.continueMalformedExec');
  return t('assistant.continueStepLimit');
}

function modeBadgeLabel(messageMode: AssistantMode): string {
  if (messageMode === 'diagnose') return t('assistant.diagnoseMode');
  if (messageMode === 'draft') return t('assistant.draftMode');
  return t('assistant.explainMode');
}

function execOutputLineCount(stdout: string, stderr: string): number {
  const combined = [stdout.trim(), stderr.trim()].filter(Boolean).join('\n');
  if (!combined) return 0;
  return combined.split('\n').length;
}

async function clearChat(): Promise<void> {
  const accepted = await ui.confirm({
    title: t('assistant.clearHistoryTitle'),
    message: t('assistant.clearHistoryMessage'),
    confirmLabel: t('assistant.clearChat'),
    danger: true,
  });
  if (accepted) await assistant.clearConversation();
}

async function createChat(): Promise<void> {
  editingConversationTitle.value = false;
  conversationMenuOpen.value = false;
  if (await assistant.createConversation()) void nextTick(() => composerRef.value?.focus());
}

async function selectChat(conversationId: string): Promise<boolean> {
  if (conversationId === assistant.activeConversationId) {
    conversationMenuOpen.value = false;
    return true;
  }
  editingConversationTitle.value = false;
  const selected = await assistant.selectConversation(conversationId);
  if (selected) conversationMenuOpen.value = false;
  return selected;
}

function beginRenameConversation(): void {
  conversationTitleDraft.value = activeConversation.value?.title ?? '';
  editingConversationTitle.value = true;
  conversationMenuOpen.value = true;
}

async function saveConversationTitle(): Promise<void> {
  const conversationId = assistant.activeConversationId;
  if (!conversationId) return;
  if (await assistant.renameConversation(conversationId, conversationTitleDraft.value)) {
    editingConversationTitle.value = false;
  }
}

async function selectAndRenameConversation(conversationId: string): Promise<void> {
  if (await selectChat(conversationId)) beginRenameConversation();
}

async function deleteChat(conversationId = assistant.activeConversationId): Promise<void> {
  if (!conversationId || assistant.conversations.length <= 1) return;
  const title = assistant.conversations.find((conversation) => conversation.id === conversationId)?.title
    || t('assistant.newConversation');
  const accepted = await ui.confirm({
    title: t('assistant.deleteConversationTitle'),
    message: t('assistant.deleteConversationMessage', { title }),
    confirmLabel: t('assistant.deleteConversation'),
    danger: true,
  });
  if (accepted && await assistant.deleteConversation(conversationId)) {
    editingConversationTitle.value = false;
    if (assistant.conversations.length === 0) conversationMenuOpen.value = false;
  }
}

function clearTerminalContext(): void {
  ui.clearTerminalSelection();
  attachTerminalSelection.value = false;
}

function toggleTunnelFailureContext(event: Event): void {
  const enabled = (event.currentTarget as HTMLInputElement).checked;
  if (!enabled) {
    attachTunnelFailure.value = false;
    return;
  }
  const selected = failedTunnels.value.find((tunnel) => tunnel.id === selectedTunnelFailureId.value)
    ?? failedTunnels.value[0];
  if (!selected) return;
  selectedTunnelFailureId.value = selected.id;
  attachTunnelFailure.value = true;
}

function safeTunnelTargetHost(host: string | null): string | null {
  if (!host || host.length > 253) return null;
  const urlHost = host.includes(':') && !host.startsWith('[') ? `[${host}]` : host;
  try {
    const parsed = new URL(`ssh://${urlHost}`);
    if (parsed.username || parsed.password || parsed.port || parsed.pathname !== '/' || parsed.search || parsed.hash) return null;
    return /^(?:[a-z0-9.-]+|\[[0-9a-f:.]+\])$/i.test(parsed.hostname) ? parsed.hostname : null;
  } catch {
    return null;
  }
}

onMounted(async () => {
  document.addEventListener('pointerdown', handleDocumentPointerDown);
  await assistant.initialize();
  void scrollToBottom();
});

onBeforeUnmount(() => {
  document.removeEventListener('pointerdown', handleDocumentPointerDown);
  copyTimers.forEach((timer) => window.clearTimeout(timer));
  copyTimers.clear();
  panelUnmounted = true;
  const selected = contextFiles.value;
  contextFiles.value = [];
  if (selected.length > 0 && assistantSendInProgress.value) {
    releaseContextOnCompletion = true;
    return;
  }
  selected.forEach((file) => void releaseAssistantContextFile(file.id));
});
</script>

<template>
  <aside class="assistant-panel" :aria-label="t('assistant.title')" @keydown="handlePanelKeydown">
    <header class="assistant-header">
      <div ref="conversationMenuRef" class="assistant-conversation-control">
        <button
          type="button"
          class="assistant-title-button"
          :aria-expanded="conversationMenuOpen"
          :title="t('assistant.conversationMenu')"
          @click="toggleConversationMenu"
        >
          <span class="assistant-brand-icon"><Bot :size="14" /></span>
          <strong>{{ activeConversationTitle }}</strong>
          <ChevronDown :size="12" />
        </button>
        <section v-if="conversationMenuOpen" class="assistant-popover assistant-conversation-menu" :aria-label="t('assistant.conversationMenu')">
          <header>
            <strong>{{ t('assistant.conversationMenu') }}</strong>
            <button type="button" :disabled="assistant.busy || assistant.historySaving" @click="createChat">
              <Plus :size="12" />{{ t('assistant.newChat') }}
            </button>
          </header>
          <div class="assistant-conversation-list">
            <article
              v-for="conversation in recentConversations"
              :key="conversation.id"
              class="assistant-conversation-row"
              :class="{ active: conversation.id === assistant.activeConversationId }"
            >
              <button type="button" class="assistant-conversation-select" @click="selectChat(conversation.id)">
                <MessageSquare :size="12" />
                <span>
                  <strong>{{ conversation.title || t('assistant.newConversation') }}</strong>
                  <small>{{ t('assistant.messageCount', { count: conversation.messageCount }) }}</small>
                </span>
              </button>
              <div class="assistant-conversation-actions">
                <button
                  type="button"
                  :aria-label="t('assistant.renameConversation')"
                  :title="t('assistant.renameConversation')"
                  :disabled="assistant.busy || assistant.historySaving"
                  @click="selectAndRenameConversation(conversation.id)"
                >
                  <Pencil :size="11" />
                </button>
                <button
                  type="button"
                  :aria-label="t('assistant.deleteConversation')"
                  :title="t('assistant.deleteConversation')"
                  :disabled="assistant.busy || assistant.historySaving || assistant.conversations.length <= 1"
                  @click="deleteChat(conversation.id)"
                >
                  <Trash2 :size="11" />
                </button>
              </div>
            </article>
          </div>
          <footer class="assistant-conversation-menu-footer">
            <button
              type="button"
              class="assistant-conversation-more-button"
              @click="openConversationsDialog"
            >
              <span>
                {{
                  hasMoreConversations
                    ? t('assistant.viewMoreConversations', { count: assistant.conversations.length })
                    : t('assistant.manageConversationsTrigger', { count: assistant.conversations.length })
                }}
              </span>
            </button>
          </footer>
          <form v-if="editingConversationTitle" class="assistant-conversation-rename" @submit.prevent="saveConversationTitle">
            <input
              v-model="conversationTitleDraft"
              maxlength="120"
              :aria-label="t('assistant.conversationTitle')"
              :placeholder="t('assistant.conversationTitle')"
              @keydown.esc.prevent="editingConversationTitle = false"
            >
            <button type="button" :aria-label="t('assistant.saveConversationTitle')" :disabled="assistant.historySaving" @click="saveConversationTitle">
              <Check :size="12" />
            </button>
            <button type="button" :aria-label="t('assistant.cancel')" @click="editingConversationTitle = false">
              <X :size="12" />
            </button>
          </form>
        </section>
      </div>
      <div class="assistant-header-actions">
        <button type="button" class="icon-button" :aria-label="t('assistant.newChat')" :title="t('assistant.newChat')" :disabled="assistant.busy || assistant.historySaving" @click="createChat">
          <Plus :size="13" />
        </button>
        <button type="button" class="icon-button" :aria-label="t('assistant.clearChat')" :title="t('assistant.clearChat')" :disabled="assistant.busy || assistant.historySaving || assistant.messages.length === 0" @click="clearChat">
          <Eraser :size="13" />
        </button>
        <button type="button" class="icon-button" :aria-label="t('assistant.openProviderSettings')" :title="t('assistant.openProviderSettings')" @click="openAssistantSettings">
          <Settings2 :size="13" />
        </button>
        <button type="button" class="icon-button" :aria-label="t('assistant.close')" :title="t('assistant.close')" @click="closeAssistant">
          <X :size="13" />
        </button>
      </div>
    </header>

    <div class="assistant-control-bar">
      <div ref="targetMenuRef" class="assistant-target-control">
        <button
          type="button"
          class="assistant-control-pill assistant-target-pill"
          :class="{
            active: targetMenuOpen,
            populated: selectedTargetSessions.length > 0,
            multi: selectedTargetSessions.length > 1,
          }"
          :aria-expanded="targetMenuOpen"
          :aria-label="t('assistant.targetMenuLabel')"
          :title="targetPillTitle"
          @click="toggleTargetMenu"
        >
          <Server :size="12" />
          <span>{{ targetPillLabel }}</span>
          <ChevronDown :size="11" />
        </button>
        <section v-if="targetMenuOpen" class="assistant-popover assistant-target-menu" :aria-label="t('assistant.targetMenuLabel')">
          <header>
            <strong>{{ t('assistant.targetMenuTitle') }}</strong>
            <button
              v-if="assistant.connectedSshSessions.length > 1"
              type="button"
              :disabled="assistantWorking || selectedTargetSessions.length === assistant.connectedSshSessions.length"
              @click="assistant.selectAllConnectedTargets()"
            >
              {{ t('assistant.targetSelectAll') }}
            </button>
          </header>
          <div v-if="assistant.connectedSshSessions.length > 0" class="assistant-target-list">
            <label
              v-for="session in assistant.connectedSshSessions"
              :key="session.id"
              class="assistant-target-row"
              :class="{ selected: assistant.selectedTargetSessionIds.includes(session.id) }"
            >
              <input
                type="checkbox"
                :checked="assistant.selectedTargetSessionIds.includes(session.id)"
                :disabled="assistantWorking"
                @change="assistant.toggleTargetSession(session.id)"
              >
              <span class="assistant-target-info">
                <strong>{{ sessionTargetName(session) }}</strong>
                <small class="mono">{{ session.username }}@{{ session.host }}:{{ session.port }}</small>
              </span>
              <span v-if="session.id === sessions.activeSessionId" class="assistant-target-badge">{{ t('assistant.targetActiveBadge') }}</span>
            </label>
          </div>
          <p v-else class="assistant-target-empty">{{ t('assistant.targetNoConnected') }}</p>
          <div v-if="assistant.disconnectedRememberedProfiles.length > 0" class="assistant-target-remembered">
            <small>{{ t('assistant.targetRememberedHeading') }}</small>
            <div v-for="profile in assistant.disconnectedRememberedProfiles" :key="profile.id" class="assistant-target-offline-row">
              <span class="assistant-target-info">
                <strong>{{ profile.name }}</strong>
                <small class="mono">{{ profile.username }}@{{ profile.host }}:{{ profile.port }}</small>
              </span>
              <button
                type="button"
                class="assistant-target-connect"
                :disabled="sessions.busy"
                @click="connectRememberedProfile(profile)"
              >
                <Plug :size="11" />{{ t('assistant.targetConnect') }}
              </button>
            </div>
          </div>
          <footer class="assistant-target-footer">{{ t('assistant.targetMultiHint') }}</footer>
        </section>
      </div>
      <button
        type="button"
        class="assistant-control-pill"
        :class="{ active: contextOpen, populated: contextCount > 0 }"
        :aria-expanded="contextOpen"
        @click="contextOpen = !contextOpen"
      >
        <Compass :size="12" />
        <span>{{ contextCount > 0 ? t('assistant.contextAttached', { count: contextCount }) : t('assistant.context') }}</span>
      </button>
      <div ref="modelMenuRef" class="assistant-model-control">
        <button
          type="button"
          class="assistant-control-pill assistant-model-pill"
          :class="{ active: modelMenuOpen, unconfigured: !assistant.provider.configured }"
          :aria-expanded="modelMenuOpen"
          @click="toggleModelMenu"
        >
          <Cpu :size="12" />
          <span>{{ assistant.provider.configured ? `${providerLabel} / ${assistant.provider.model}` : t('assistant.configure') }}</span>
          <ChevronDown :size="11" />
        </button>
        <section v-if="modelMenuOpen" class="assistant-popover assistant-model-menu" :aria-label="t('assistant.modelSelector')">
          <header>
            <div><span>{{ t('assistant.profile') }}</span><strong>{{ providerLabel }}</strong></div>
            <button type="button" @click="openAssistantSettings"><Settings2 :size="12" />{{ t('assistant.change') }}</button>
          </header>
          <div class="assistant-model-current">
            <span>{{ t('assistant.activeModel') }}</span>
            <code>{{ assistant.provider.model }}</code>
          </div>
          <div v-if="modelSuggestions.length > 0" class="assistant-model-suggestions">
            <small>{{ t('assistant.modelSuggestions') }}</small>
            <button
              v-for="suggestion in modelSuggestions"
              :key="suggestion"
              type="button"
              :class="{ selected: suggestion === assistant.provider.model }"
              :disabled="assistant.busy || assistant.historySaving"
              @click="setModel(suggestion)"
            >
              <span>{{ suggestion }}</span>
              <Check v-if="suggestion === assistant.provider.model" :size="12" />
            </button>
          </div>
          <form class="assistant-custom-model" @submit.prevent="setModel(customModel)">
            <label>
              <span>{{ t('assistant.customModel') }}</span>
              <input v-model="customModel" maxlength="120" autocomplete="off" spellcheck="false">
            </label>
            <button type="submit" :disabled="assistant.busy || assistant.historySaving || !customModel.trim()">{{ t('assistant.applyModel') }}</button>
          </form>
        </section>
      </div>
    </div>

    <section v-if="!assistant.provider.configured" class="assistant-setup-card">
      <KeyRound :size="17" />
      <div>
        <strong>{{ t('assistant.setupTitle') }}</strong>
        <p>{{ t('assistant.setupHelp') }}</p>
      </div>
      <button type="button" class="button primary" @click="openAssistantSettings">{{ t('assistant.openSettings') }}</button>
    </section>

    <section v-else-if="!assistant.provider.externalDataConsent" class="assistant-consent-card">
      <ShieldAlert :size="16" />
      <div>
        <strong>{{ t('assistant.consentRequiredTitle') }}</strong>
        <p>{{ t('assistant.consentRequiredHelp') }}</p>
        <p>{{ t('assistant.providerPrivacyNotice') }}</p>
        <small>{{ t('assistant.providerRecipient', { endpoint: providerDestination }) }}</small>
        <label class="assistant-consent-toggle">
          <input
            type="checkbox"
            :checked="assistant.provider.externalDataConsent"
            :disabled="assistant.busy || assistant.historySaving || consentSaving"
            @change="updateProviderConsent"
          >
          <span>{{ t('assistant.providerDataConsent', { endpoint: providerDestination }) }}</span>
        </label>
      </div>
    </section>

    <div v-if="assistant.provider.configured" class="assistant-disclosure-strip">
      <ExternalLink :size="12" />
      <span>{{ t('assistant.externalDisclosure') }} {{ disclosure }}</span>
    </div>

    <div ref="transcriptRef" class="assistant-transcript">
      <div v-if="assistant.messages.length === 0" class="assistant-empty">
        <span class="assistant-empty-icon"><WandSparkles :size="20" /></span>
        <div>
          <strong>{{ t('assistant.title') }}</strong>
          <p>{{ t('assistant.empty') }}</p>
        </div>
        <div class="assistant-quick-prompts">
          <span>{{ t('assistant.quickSuggestions') }}</span>
          <button v-if="connectedSshSession" type="button" @click="useQuickPrompt('diagnose')">{{ t('assistant.quickDiagnoseServer') }}</button>
          <button type="button" @click="useQuickPrompt('failure')">{{ t('assistant.quickExplainFailure') }}</button>
          <button type="button" @click="useQuickPrompt('monitor')">{{ t('assistant.quickReviewMonitor') }}</button>
          <button type="button" @click="useQuickPrompt('plan')">{{ t('assistant.quickDraftPlan') }}</button>
        </div>
      </div>

      <article v-for="message in assistant.messages" :key="message.id" class="assistant-message" :class="message.role">
        <header>
          <span v-if="message.role === 'assistant'" class="assistant-message-avatar"><Sparkles :size="11" /></span>
          <strong>{{ message.role === 'user' ? t('assistant.you') : t('assistant.assistantLabel') }}</strong>
          <small>{{ modeBadgeLabel(message.mode) }}</small>
          <span v-if="message.status === 'cancelled'">{{ t('assistant.cancel') }}</span>
        </header>
        <div class="assistant-message-body">
          <p v-if="message.role === 'user'" class="assistant-user-text">{{ message.content }}</p>
          <AssistantMarkdown
            v-else-if="visibleAssistantText(message)"
            :content="visibleAssistantText(message)"
            @copy-failed="notifyCopyFailure"
          />
          <p v-else-if="message.status === 'streaming'" class="assistant-thinking">
            <Sparkles :size="12" />{{ t('assistant.thinking') }}
          </p>
          <section v-if="message.execAction" class="assistant-exec-card" :class="`exec-${message.execAction.status}`" :aria-label="t('assistant.execCardTitle')">
            <div class="assistant-exec-head">
              <div class="assistant-exec-title">
                <Terminal :size="12" aria-hidden="true" />
                <strong>{{ t('assistant.execCardTitle') }}</strong>
                <span class="assistant-exec-step">{{ t('assistant.execStepLabel', { step: message.execAction.stepIndex + 1 }) }}</span>
              </div>
              <span class="assistant-exec-risk" :class="`risk-${message.execAction.risk}`">
                <ShieldCheck v-if="message.execAction.risk === 'read_only'" :size="11" aria-hidden="true" />
                <ShieldAlert v-else :size="11" aria-hidden="true" />
                {{
                  message.execAction.risk === 'read_only'
                    ? t('assistant.execRiskReadOnly')
                    : message.execAction.risk === 'destructive'
                      ? t('assistant.execRiskDestructive')
                      : message.execAction.risk === 'blocked'
                        ? t('assistant.execRiskBlocked')
                        : t('assistant.execRiskConfirm')
                }}
              </span>
            </div>
            <p v-if="message.execAction.reason" class="assistant-exec-reason">{{ message.execAction.reason }}</p>
            <div class="assistant-proposal-command">
              <header>
                <small class="mono">{{ message.execAction.targetLabel || (message.execAction.target ? `${message.execAction.target.host}:${message.execAction.target.port}` : '—') }}</small>
                <button type="button" :aria-label="t('assistant.copyCode')" :title="t('assistant.copyCode')" @click="copyText(message.execAction.command, `exec-${message.id}`)">
                  <Check v-if="copiedCommands[`exec-${message.id}`]" :size="11" />
                  <Copy v-else :size="11" />
                </button>
              </header>
              <pre>{{ message.execAction.command }}</pre>
            </div>
            <div class="assistant-exec-status-row">
              <span v-if="message.execAction.status === 'running'" class="assistant-exec-status">{{ t('assistant.execStatusRunning') }}</span>
              <span v-else-if="message.execAction.status === 'completed' && message.execAction.result" class="assistant-exec-status">
                {{ t('assistant.execStatusCompleted', { code: message.execAction.result.exitCode ?? '—', ms: message.execAction.result.durationMs }) }}
                <template v-if="message.execAction.autoApprovedInSession"> · {{ t('assistant.execStatusAutoSession') }}</template>
                <template v-else-if="message.execAction.autoApprovedByPolicy === 'full_access'"> · {{ t('assistant.execStatusAutoFullAccess') }}</template>
                <template v-else-if="message.execAction.autoApprovedByPolicy === 'non_destructive'"> · {{ t('assistant.execStatusAutoNonDestructive') }}</template>
              </span>
              <span v-else-if="message.execAction.status === 'denied'" class="assistant-exec-status">{{ t('assistant.execStatusDenied') }}</span>
              <span v-else-if="message.execAction.status === 'pending_approval'" class="assistant-exec-status">{{ t('assistant.execStatusPending') }}</span>
              <span v-else-if="message.execAction.errorKey" class="form-error">{{ t(message.execAction.errorKey as Parameters<typeof t>[0]) }}</span>
            </div>
            <div v-if="message.execAction.status === 'pending_approval'" class="assistant-exec-actions">
              <span v-if="message.execAction.target" class="assistant-exec-target-pill mono">
                {{ t('assistant.execTargetBadge', { target: message.execAction.targetLabel || `${message.execAction.target.host}:${message.execAction.target.port}` }) }}
              </span>
              <button
                type="button"
                class="button"
                :class="message.execAction.risk === 'destructive' ? 'danger' : 'primary'"
                :disabled="assistantWorking || message.execAction.stale"
                :title="t('assistant.execApproveShortcutHint')"
                @click="approvePendingExec(message, false)"
              >
                <Play :size="11" />{{ t('assistant.execApprove') }}
              </button>
              <button
                v-if="message.execAction.risk === 'requires_confirmation'"
                type="button"
                class="button"
                :disabled="assistantWorking || message.execAction.stale"
                @click="approvePendingExec(message, true)"
              >
                {{ t('assistant.execApproveSession') }}
              </button>
              <button
                type="button"
                class="button"
                :disabled="assistantWorking"
                @click="assistant.denyExecAction(message.id)"
              >
                {{ t('assistant.execDeny') }}
              </button>
            </div>
            <details v-if="message.execAction.status === 'completed' && message.execAction.result" class="assistant-exec-output">
              <summary>{{ t('assistant.execOutputToggle', { lines: execOutputLineCount(message.execAction.result.stdout, message.execAction.result.stderr) }) }}</summary>
              <p v-if="message.execAction.result.truncated" class="assistant-exec-truncated">{{ t('assistant.execOutputTruncated') }}</p>
              <pre class="mono">{{ [message.execAction.result.stdout.trim(), message.execAction.result.stderr.trim()].filter(Boolean).join('\n') || t('assistant.execOutputEmpty') }}</pre>
            </details>
          </section>
          <section v-if="message.proposal" class="assistant-command-proposal" :class="{ 'is-stale': proposalIsStale(message.proposal) }" :aria-label="t(message.proposal.kind === 'change-plan.draft' ? 'assistant.changePlanTitle' : 'assistant.proposalTitle')">
            <div class="assistant-proposal-heading"><strong>{{ t(message.proposal.kind === 'change-plan.draft' ? 'assistant.changePlanTitle' : 'assistant.proposalTitle') }}</strong><code>{{ message.proposal.kind }}@{{ message.proposal.version }}</code></div>
            <div class="assistant-proposal-meta">
              <span>{{ t('assistant.proposalRisk') }}</span>
              <span>{{ message.proposal.target ? t('assistant.proposalTarget', { host: message.proposal.target.host, port: message.proposal.target.port }) : t('assistant.proposalNoTarget') }}</span>
              <strong v-if="proposalIsStale(message.proposal)">{{ t('assistant.proposalStale') }}</strong>
            </div>
            <template v-if="message.proposal.kind === 'change-plan.draft'">
              <h4 class="assistant-proposal-plan-title">{{ message.proposal.title }}</h4>
              <p class="assistant-proposal-summary">{{ message.proposal.summary }}</p>
              <section v-for="(step, stepIndex) in message.proposal.steps" :key="`${message.id}-step-${stepIndex}`" class="assistant-proposal-step">
                <strong class="assistant-proposal-step-title">{{ t('assistant.planStep', { index: stepIndex + 1, title: step.title }) }}</strong>
                <div v-for="(command, commandIndex) in step.commands" :key="`${message.id}-step-${stepIndex}-command-${commandIndex}`" class="assistant-proposal-command">
                  <header>
                    <small>{{ t('assistant.planCommandLabel', { shell: command.shell, index: commandIndex + 1 }) }}</small>
                    <button type="button" :aria-label="t('assistant.copyCode')" :title="t('assistant.copyCode')" @click="copyText(command.command, `${message.id}-${stepIndex}-${commandIndex}`)">
                      <Check v-if="copiedCommands[`${message.id}-${stepIndex}-${commandIndex}`]" :size="11" />
                      <Copy v-else :size="11" />
                    </button>
                  </header>
                  <pre>{{ command.command }}</pre>
                </div>
                <p class="assistant-proposal-step-note"><strong>{{ t('assistant.planExpectedEffect') }}</strong> {{ step.expectedEffect }}</p>
                <p class="assistant-proposal-step-note"><strong>{{ t('assistant.planRollback') }}</strong> {{ step.rollback }}</p>
              </section>
            </template>
            <template v-else>
              <div v-for="(command, index) in message.proposal.commands" :key="`${message.id}-${index}`" class="assistant-proposal-command">
                <header>
                  <small>{{ t('assistant.proposalCommandLabel', { shell: command.shell, index: index + 1 }) }}</small>
                  <button type="button" :aria-label="t('assistant.copyCode')" :title="t('assistant.copyCode')" @click="copyText(command.command, `${message.id}-${index}`)">
                    <Check v-if="copiedCommands[`${message.id}-${index}`]" :size="11" />
                    <Copy v-else :size="11" />
                  </button>
                </header>
                <pre>{{ command.command }}</pre>
              </div>
            </template>
            <p>{{ t('assistant.proposalNeverExecuted') }}</p>
          </section>
          <p v-if="message.proposalNotice === 'too_many'" class="assistant-proposal-notice" role="status">{{ t('assistant.proposalTooMany') }}</p>
          <p v-else-if="message.proposalNotice === 'too_large'" class="assistant-proposal-notice" role="status">{{ t('assistant.proposalTooLarge') }}</p>
          <p v-else-if="message.proposalNotice === 'unsafe_control'" class="assistant-proposal-notice" role="status">{{ t('assistant.proposalUnsafeCharacters') }}</p>
          <p v-else-if="message.proposalNotice === 'plan_invalid'" class="assistant-proposal-notice" role="status">{{ t('assistant.planInvalid') }}</p>
          <p v-else-if="message.proposalNotice === 'plan_too_many'" class="assistant-proposal-notice" role="status">{{ t('assistant.planTooMany') }}</p>
          <p v-else-if="message.proposalNotice === 'plan_too_large'" class="assistant-proposal-notice" role="status">{{ t('assistant.planTooLarge') }}</p>
          <p v-else-if="message.proposalNotice === 'plan_unsafe_control'" class="assistant-proposal-notice" role="status">{{ t('assistant.planUnsafeCharacters') }}</p>
          <div
            v-if="message.continuationReason && message.status === 'complete'"
            class="assistant-continuation-notice"
            role="status"
          >
            <AlertTriangle :size="12" aria-hidden="true" />
            <span>{{ continuationNoticeText(message.continuationReason) }}</span>
            <button
              type="button"
              class="assistant-continuation-action"
              :disabled="assistantWorking || assistant.historySaving || (message.mode === 'diagnose' && !connectedSshSession)"
              @click="assistant.continueMessage(message.id)"
            >
              <Play :size="11" aria-hidden="true" />
              {{ message.mode === 'diagnose' ? t('assistant.continueDiagnoseAction') : t('assistant.continueOutputAction') }}
            </button>
          </div>
          <span v-if="message.status === 'failed'" class="form-error">{{ errorText }}</span>
        </div>
      </article>
    </div>

    <section v-if="contextOpen" class="assistant-context-drawer" :aria-label="t('assistant.contextDetails')">
      <header>
        <strong>{{ t('assistant.contextDetails') }}</strong>
        <button type="button" class="icon-button" :aria-label="t('assistant.collapseMenu')" @click="contextOpen = false"><X :size="12" /></button>
      </header>
      <div class="assistant-context-options">
        <label class="assistant-context-toggle"><input v-model="attachSession" type="checkbox" :disabled="!sessions.activeSession && selectedTargetSessions.length === 0"><span>{{ t('assistant.attachSession') }}</span></label>
        <label class="assistant-context-toggle"><input v-model="attachTerminalSelection" type="checkbox" :disabled="!ui.assistantTerminalSelection"><span>{{ t('assistant.attachTerminalSelection') }}</span></label>
        <label class="assistant-context-toggle"><input v-model="attachEvents" type="checkbox" :disabled="recentEvents.length === 0"><span>{{ t('assistant.attachEvents', { count: recentEvents.length }) }}</span></label>
        <label class="assistant-context-toggle"><input v-model="attachMonitor" type="checkbox" :disabled="!monitor.snapshot"><span>{{ t('assistant.attachMonitor') }}</span></label>
        <label class="assistant-context-toggle"><input v-model="attachTransfers" type="checkbox" :disabled="recentTransfers.length === 0"><span>{{ t('assistant.attachTransfers', { count: recentTransfers.length }) }}</span></label>
        <label class="assistant-context-toggle"><input type="checkbox" :checked="attachTunnelFailure" :disabled="failedTunnels.length === 0" @change="toggleTunnelFailureContext"><span>{{ t('assistant.attachTunnelFailure', { count: failedTunnels.length }) }}</span></label>
      </div>
      <div v-if="attachTerminalSelection && ui.assistantTerminalSelection" class="assistant-context-preview">
        {{ t('assistant.terminalSelectionPreview', { host: ui.assistantTerminalSelection.host, chars: Array.from(ui.assistantTerminalSelection.text).length, truncated: ui.assistantTerminalSelection.truncated ? t('assistant.yes') : t('assistant.no') }) }}
        <button type="button" class="button" @click="clearTerminalContext">{{ t('assistant.clearTerminalSelection') }}</button>
      </div>
      <div v-if="attachTunnelFailure && selectedTunnelFailure" class="assistant-context-preview">
        <select v-model="selectedTunnelFailureId" class="assistant-context-select" :aria-label="t('assistant.selectTunnelFailure')">
          <option v-for="tunnel in failedTunnels" :key="tunnel.id" :value="tunnel.id">{{ tunnel.name }} · {{ tunnel.bindHost }}:{{ tunnel.bindPort }} · {{ tunnel.lastError?.code }}</option>
        </select>
        <div>{{ t('assistant.tunnelFailurePreview', { kind: selectedTunnelFailure.kind, bindHost: selectedTunnelFailure.bindHost, bindPort: selectedTunnelFailure.bindPort, target: selectedTunnelFailure.kind === 'dynamic' ? t('assistant.dynamicTarget') : `${selectedTunnelTargetHost ?? t('assistant.targetHostOmitted')}:${selectedTunnelFailure.targetPort ?? '—'}`, errorCode: selectedTunnelFailure.lastError?.code ?? '—' }) }}</div>
      </div>
      <div v-if="(attachSession || selectedTargetSessions.length > 1) && selectedTargetSessions.length > 0" class="assistant-context-preview">{{ t('assistant.sessionContextPreview', { host: selectedTargetSessions.map((item) => sessionTargetName(item)).join(', ') }) }}</div>
      <div v-else-if="attachSession && sessions.activeSession" class="assistant-context-preview">{{ t('assistant.sessionContextPreview', { host: sessions.activeSession.host }) }}</div>
      <p class="assistant-history-note"><Database :size="12" /><span>{{ t('assistant.localHistoryNotice') }}</span></p>
    </section>

    <div
      v-if="assistant.execPolicy !== 'read_only'"
      class="assistant-policy-banner"
      :class="assistant.execPolicy === 'full_access' ? 'is-full-access' : 'is-non-destructive'"
      :role="assistant.execPolicy === 'full_access' ? 'alert' : 'status'"
    >
      <AlertTriangle v-if="assistant.execPolicy === 'full_access'" :size="13" aria-hidden="true" />
      <ShieldAlert v-else :size="13" aria-hidden="true" />
      <span>{{ t(assistant.execPolicy === 'full_access' ? 'assistant.execPolicyFullAccessWarning' : 'assistant.execPolicyNonDestructiveWarning') }}</span>
      <button
        type="button"
        class="assistant-policy-reset"
        :disabled="assistantWorking"
        @click="chooseExecPolicy('read_only')"
      >
        {{ t('assistant.execPolicyResetReadOnly') }}
      </button>
    </div>

    <div class="assistant-compose">
      <div class="assistant-compose-toolbar">
        <div class="assistant-mode" role="group" :aria-label="t('assistant.mode')">
          <button type="button" :aria-pressed="mode === 'explain'" :disabled="assistantWorking" @click="mode = 'explain'">
            <MessageSquare :size="11" />{{ t('assistant.explainMode') }}
          </button>
          <button type="button" :aria-pressed="mode === 'draft'" :disabled="assistantWorking" @click="mode = 'draft'">
            <WandSparkles :size="11" />{{ t('assistant.draftMode') }}
          </button>
          <button
            type="button"
            :aria-pressed="mode === 'diagnose'"
            :disabled="assistantWorking || !connectedSshSession"
            :title="connectedSshSession ? t('assistant.diagnoseMode') : t('assistant.diagnoseRequiresSsh')"
            @click="mode = 'diagnose'"
          >
            <Activity :size="11" />{{ t('assistant.diagnoseMode') }}
          </button>
        </div>
        <button
          type="button"
          class="assistant-attach-button"
          :disabled="assistantWorking || contextFileBusy || assistantSendInProgress || contextFiles.length >= 2"
          :aria-label="t('assistant.attachContextFile')"
          :title="t('assistant.attachContextFile')"
          @click="chooseContextFile"
        >
          <Paperclip :size="12" />
        </button>
      </div>
      <div v-if="mode === 'diagnose'" class="assistant-diagnose-bar">
        <div class="assistant-policy-switch" role="radiogroup" :aria-label="t('assistant.execPolicyLabel')">
          <button
            type="button"
            role="radio"
            class="assistant-policy-option read-only"
            :class="{ selected: assistant.execPolicy === 'read_only' }"
            :aria-checked="assistant.execPolicy === 'read_only'"
            :disabled="assistantWorking"
            :title="t('assistant.execPolicyReadOnlyHelp')"
            @click="chooseExecPolicy('read_only')"
          >
            <ShieldCheck :size="11" aria-hidden="true" />{{ t('assistant.execPolicyReadOnlyShort') }}
          </button>
          <button
            type="button"
            role="radio"
            class="assistant-policy-option non-destructive"
            :class="{ selected: assistant.execPolicy === 'non_destructive' }"
            :aria-checked="assistant.execPolicy === 'non_destructive'"
            :disabled="assistantWorking"
            :title="t('assistant.execPolicyNonDestructiveHelp')"
            @click="chooseExecPolicy('non_destructive')"
          >
            <ShieldAlert :size="11" aria-hidden="true" />{{ t('assistant.execPolicyNonDestructiveShort') }}
          </button>
          <button
            type="button"
            role="radio"
            class="assistant-policy-option full-access"
            :class="{ selected: assistant.execPolicy === 'full_access' }"
            :aria-checked="assistant.execPolicy === 'full_access'"
            :disabled="assistantWorking"
            :title="t('assistant.execPolicyFullAccessHelp')"
            @click="chooseExecPolicy('full_access')"
          >
            <AlertTriangle :size="11" aria-hidden="true" />{{ t('assistant.execPolicyFullAccessShort') }}
          </button>
        </div>
        <label v-if="assistant.execPolicy === 'read_only'" class="assistant-diagnose-toggle">
          <input v-model="assistant.autoRunReadOnly" type="checkbox" :disabled="assistantWorking">
          <span>{{ t('assistant.diagnoseAutoRunReadOnly') }}</span>
        </label>
        <button
          v-if="assistant.sessionApprovedCommands.length > 0"
          type="button"
          class="assistant-diagnose-clear"
          :disabled="assistantWorking"
          @click="assistant.clearSessionApprovals()"
        >
          {{ t('assistant.diagnoseClearSessionApprovals', { count: assistant.sessionApprovedCommands.length }) }}
        </button>
      </div>
      <div v-if="attachTerminalSelection && ui.assistantTerminalSelection" class="assistant-file-chips">
        <div class="assistant-file-chip assistant-terminal-chip">
          <Terminal :size="11" />
          <span :title="ui.assistantTerminalSelection.text">
            {{ t('assistant.terminalChipLabel', { host: ui.assistantTerminalSelection.host, chars: Array.from(ui.assistantTerminalSelection.text).length }) }}
          </span>
          <button type="button" class="icon-button" :aria-label="t('assistant.clearTerminalSelection')" :disabled="assistantWorking" @click="clearTerminalContext"><X :size="11" /></button>
        </div>
      </div>
      <div v-if="contextFiles.length > 0" class="assistant-file-chips">
        <div v-for="contextFile in contextFiles" :key="contextFile.id" class="assistant-file-chip">
          <Paperclip :size="11" />
          <span :title="contextFile.fileName">{{ contextFile.fileName }}</span>
          <small>{{ contextFile.extension.toUpperCase() }} · {{ formatByteLength(contextFile.byteLength) }}</small>
          <button type="button" class="icon-button" :aria-label="t('assistant.removeContextFile')" :disabled="assistantWorking || assistantSendInProgress" @click="removeContextFile(contextFile.id)"><X :size="11" /></button>
        </div>
      </div>
      <p v-if="contextFiles.length > 0" class="assistant-file-note">{{ t('assistant.localFileSelectionNotice') }}</p>
      <p v-if="contextFileError" class="assistant-error" role="alert">{{ contextFileErrorText }}</p>
      <textarea
        ref="composerRef"
        v-model="prompt"
        :placeholder="t('assistant.promptPlaceholder')"
        maxlength="20000"
        :disabled="consentSaving || assistantWorking"
        @keydown="handleComposerKeydown"
      />
      <div class="assistant-compose-footer">
        <small>
          {{
            mode === 'diagnose'
              ? t(
                assistant.execPolicy === 'full_access'
                  ? 'assistant.diagnoseFooterHintFullAccess'
                  : assistant.execPolicy === 'non_destructive'
                    ? 'assistant.diagnoseFooterHintNonDestructive'
                    : 'assistant.diagnoseFooterHint',
              )
              : `${t('assistant.neverExecutes')} ${t('assistant.sendHint')}`
          }}
        </small>
        <button v-if="assistantWorking" type="button" class="button" @click="stop"><Square :size="12" />{{ t('assistant.cancel') }}</button>
        <button
          v-else
          type="button"
          class="button primary"
          :disabled="assistant.historySaving || consentSaving || !assistant.provider.configured || !assistant.provider.externalDataConsent || !prompt.trim() || (mode === 'diagnose' && !connectedSshSession)"
          @click="send"
        >
          <Send :size="12" />{{ t('assistant.send') }}
        </button>
      </div>
    </div>

    <p v-if="assistant.cancelError" class="assistant-error" role="alert">{{ cancelErrorText }}</p>
    <p v-if="assistant.error && !assistant.messages.some((item) => item.status === 'failed')" class="assistant-error" role="alert">{{ errorText }}</p>
    <p v-if="assistant.historyError" class="assistant-error" role="alert">{{ historyErrorText }}</p>
    <div class="sr-only" role="status" aria-live="polite">
      {{ assistant.busy ? t('assistant.thinking') : assistant.provider.externalDataConsent ? '' : t('assistant.consentRequiredTitle') }}
    </div>

    <Teleport to="body">
      <AssistantConversationsDialog
        v-if="conversationsDialogOpen"
        @close="conversationsDialogOpen = false"
        @focus-composer="focusComposer"
      />
    </Teleport>
  </aside>
</template>
