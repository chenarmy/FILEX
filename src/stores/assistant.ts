import { computed, ref, watch } from 'vue';
import { defineStore } from 'pinia';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import {
  cancelAssistantResponse,
  classifyAssistantCommand,
  clearAssistantConversations,
  clearAssistantHistory,
  createAssistantConversation,
  deleteAssistantConversation,
  deleteAssistantConversations,
  executeAssistantCommand,
  getAssistantProvider,
  listAssistantConversations,
  loadAssistantHistory,
  renameAssistantConversation,
  saveAssistantHistory,
  saveAssistantProvider,
  selectAssistantConversation,
  setAssistantProviderConsent,
  streamAssistantResponse,
  updateAssistantModel,
  type AssistantChunk,
  type AssistantCommandExecutionResult,
  type AssistantCommandRisk,
  type AssistantConversationSummary,
  type AssistantHistoryMessage,
  type AssistantMode,
  type AssistantProviderStatus,
  type AssistantTurn,
} from '@/api/domain/assistantApi';
import { isTauriRuntime } from '@/api/common';
import { ASSISTANT_CONVERSATION_LIMIT } from '@/domain/assistantConversations';
import {
  assistantApprovalBindingKey,
  assistantDiagnoseMaxSteps,
  formatAssistantExecOutputForModel,
  isAssistantCommandRememberedInSession,
  looksLikeUnfulfilledDiagnosePromise,
  parseAssistantExecFence,
  rememberAssistantSessionCommand,
  resolveAssistantExecTarget,
  shouldAutoRunAssistantCommand,
  type AssistantExecTargetCandidate,
} from '@/domain/assistantExec';
import {
  MAX_ASSISTANT_SELECTED_TARGETS,
  profileMatchesRememberedTarget,
  readRememberedAssistantTargets,
  reconcileSelectedTargetSessionIds,
  sessionMatchesRememberedTarget,
  toRememberedTarget,
  writeRememberedAssistantTargets,
  type RememberedAssistantTarget,
} from '@/domain/assistantTargets';
import { parseAssistantDraftContent, type AssistantProposalNotice } from '@/domain/assistantProposalParser';
import { useConnectionsStore } from '@/stores/connections';
import { useEventsStore } from '@/stores/events';
import { useSessionsStore } from '@/stores/sessions';
import { useSettingsStore } from '@/stores/settings';
import type {
  AssistantDraftProposalV1,
  AssistantExecPolicy,
  AssistantProposalTargetSnapshot,
  ConnectionProfile,
  SessionSummary,
} from '@/types/contracts';

export interface AssistantExecAction {
  command: string;
  reason: string;
  risk: AssistantCommandRisk;
  status: 'pending_approval' | 'running' | 'completed' | 'denied' | 'failed' | 'blocked';
  target: AssistantProposalTargetSnapshot | null;
  targetLabel?: string;
  stale: boolean;
  stepIndex: number;
  autoApprovedInSession?: boolean;
  autoApprovedByPolicy?: AssistantExecPolicy;
  result?: AssistantCommandExecutionResult;
  errorKey?: string;
}

export type AssistantContinuationReason =
  | 'truncated'
  | 'incomplete_stream'
  | 'malformed_exec'
  | 'step_limit';

export interface AssistantMessage {
  id: string;
  role: 'user' | 'assistant';
  mode: AssistantMode;
  content: string;
  status: 'complete' | 'streaming' | 'failed' | 'cancelled';
  finishReason?: string | null;
  streamIncomplete?: boolean;
  continuationReason?: AssistantContinuationReason;
  proposal?: AssistantDraftProposalV1;
  proposalNotice?: AssistantProposalNotice;
  execAction?: AssistantExecAction;
}

interface PendingProposalTarget {
  target: AssistantProposalTargetSnapshot | null;
  stale: boolean;
}

export const useAssistantStore = defineStore('assistant', () => {
  const provider = ref<AssistantProviderStatus>({ endpoint: '', model: '', configured: false, externalDataConsent: false });
  const messages = ref<AssistantMessage[]>([]);
  const conversations = ref<AssistantConversationSummary[]>([]);
  const activeConversationId = ref('');
  const busy = ref(false);
  const execBusy = ref(false);
  const autoRunReadOnly = ref(true);
  const sessionApprovalsByBinding = ref<Record<string, string[]>>({});
  const sessionApprovedCommands = computed(() => Object.values(sessionApprovalsByBinding.value).flat());
  const selectedTargetSessionIds = ref<string[]>([]);
  const rememberedTargets = ref<RememberedAssistantTarget[]>(readRememberedAssistantTargets());
  const historySaving = ref(false);
  const error = ref<string | null>(null);
  const cancelError = ref<string | null>(null);
  const historyError = ref<string | null>(null);
  const activeRequestId = ref<string | null>(null);
  let unlisten: UnlistenFn | null = null;
  let activeCompletion: { requestId: string; resolve: () => void } | null = null;
  let initialization: Promise<void> | null = null;
  let diagnosticCancelled = false;
  let lastDiagnoseContext: string | null = null;
  let selectionExplicit = false;
  let previousConnectedSshIds = new Set<string>();
  const browserHistories = new Map<string, AssistantMessage[]>();
  const pendingProposalTargets = new Map<string, PendingProposalTarget>();
  const sessions = useSessionsStore();
  const connections = useConnectionsStore();
  const settings = useSettingsStore();
  const execPolicy = computed<AssistantExecPolicy>(() => settings.value.assistantExecPolicy);

  const connectedSshSessions = computed<SessionSummary[]>(() => sessions.summaries.filter(
    (session) => session.state === 'connected' && session.sessionKind === 'ssh',
  ));

  const selectedTargetSessions = computed<SessionSummary[]>(() => {
    const selectedSet = new Set(selectedTargetSessionIds.value);
    return connectedSshSessions.value.filter((session) => selectedSet.has(session.id));
  });

  const disconnectedRememberedProfiles = computed<ConnectionProfile[]>(() => {
    const connected = connectedSshSessions.value;
    const unmatchedTargets = rememberedTargets.value.filter((remembered) => !connected.some((session) => (
      sessionMatchesRememberedTarget(
        session,
        sessions.profileForSession(session)?.name ?? null,
        sessions.isQuickProfile(session.profileId),
        remembered,
      )
    )));
    const seenIds = new Set<string>();
    const results: ConnectionProfile[] = [];
    for (const remembered of unmatchedTargets) {
      const profile = connections.profiles.find((candidate) => profileMatchesRememberedTarget(candidate, remembered));
      if (!profile || seenIds.has(profile.id)) continue;
      seenIds.add(profile.id);
      results.push(profile);
    }
    return results;
  });

  function sessionDisplayName(session: SessionSummary): string {
    return sessions.profileForSession(session)?.name?.trim() || `${session.username}@${session.host}`;
  }

  function persistSelectedTargets(): void {
    const targets = selectedTargetSessions.value.map((session) => toRememberedTarget(
      session,
      sessions.profileForSession(session),
      sessions.isQuickProfile(session.profileId),
    ));
    if (targets.length === 0) return;
    rememberedTargets.value = targets;
    writeRememberedAssistantTargets(targets);
  }

  function setSelectedTargetSessions(sessionIds: readonly string[], persist = true): void {
    const validConnectedIds = new Set(connectedSshSessions.value.map((session) => session.id));
    const uniqueValid = [...new Set(sessionIds.filter((id) => validConnectedIds.has(id)))]
      .slice(0, MAX_ASSISTANT_SELECTED_TARGETS);
    selectedTargetSessionIds.value = uniqueValid;
    selectionExplicit = true;
    if (persist && uniqueValid.length > 0) {
      persistSelectedTargets();
    }
  }

  function toggleTargetSession(sessionId: string): void {
    const current = selectedTargetSessionIds.value;
    const exists = current.includes(sessionId);
    const next = exists
      ? current.filter((id) => id !== sessionId)
      : [...current, sessionId].slice(0, MAX_ASSISTANT_SELECTED_TARGETS);
    setSelectedTargetSessions(next, next.length > 0);
  }

  function selectAllConnectedTargets(): void {
    setSelectedTargetSessions(connectedSshSessions.value.map((session) => session.id), true);
  }

  function clearSessionApprovals(): void {
    sessionApprovalsByBinding.value = {};
  }

  async function setExecPolicy(nextPolicy: AssistantExecPolicy): Promise<boolean> {
    if (settings.value.assistantExecPolicy === nextPolicy) return true;
    const saved = await settings.save({
      ...settings.value,
      assistantExecPolicy: nextPolicy,
      shortcuts: { ...settings.value.shortcuts },
    });
    if (!saved) return false;
    useEventsStore().record(
      'system',
      'ASSISTANT_EXEC_POLICY_CHANGED',
      nextPolicy === 'full_access' ? 'warning' : 'info',
      { policy: nextPolicy },
    );
    return true;
  }

  function matchingLiveSession(target: AssistantProposalTargetSnapshot): SessionSummary | null {
    return sessions.summaries.find((session) => (
      session.id === target.sessionId
      && session.generation === target.generation
      && session.host === target.host
      && session.port === target.port
      && session.state === target.state
    )) ?? null;
  }

  function proposalTargetMatches(target: AssistantProposalTargetSnapshot, session?: SessionSummary | null): boolean {
    if (session !== undefined) {
      return Boolean(session
        && session.id === target.sessionId
        && session.generation === target.generation
        && session.host === target.host
        && session.port === target.port
        && session.state === target.state);
    }
    return matchingLiveSession(target) !== null;
  }

  function invalidateStaleProposals(): void {
    const liveBindingKeys = new Set(
      connectedSshSessions.value.map((session) => assistantApprovalBindingKey({
        sessionId: session.id,
        generation: session.generation,
        host: session.host,
        port: session.port,
      })),
    );
    const currentApprovals = sessionApprovalsByBinding.value;
    const approvalKeys = Object.keys(currentApprovals);
    if (approvalKeys.some((key) => !liveBindingKeys.has(key))) {
      const nextApprovals: Record<string, string[]> = {};
      for (const key of approvalKeys) {
        if (liveBindingKeys.has(key)) {
          nextApprovals[key] = currentApprovals[key] ?? [];
        }
      }
      sessionApprovalsByBinding.value = nextApprovals;
    }

    for (const pending of pendingProposalTargets.values()) {
      if (pending.target && !proposalTargetMatches(pending.target)) pending.stale = true;
    }

    const messageLists = [messages.value, ...browserHistories.values()];
    for (const list of messageLists) {
      for (const message of list) {
        if (message.proposal?.target && !proposalTargetMatches(message.proposal.target)) {
          message.proposal.stale = true;
        }
        if (message.execAction?.target && !proposalTargetMatches(message.execAction.target)) {
          message.execAction.stale = true;
        }
      }
    }
  }

  watch(
    () => [
      sessions.summaries.map((session) => `${session.id}:${session.generation}:${session.host}:${session.port}:${session.state}:${session.sessionKind}`).join('|'),
      sessions.activeSessionId,
    ] as const,
    () => {
      const connected = connectedSshSessions.value;
      selectedTargetSessionIds.value = reconcileSelectedTargetSessionIds({
        connectedSessions: connected,
        previousConnectedIds: previousConnectedSshIds,
        currentSelectedIds: selectedTargetSessionIds.value,
        rememberedTargets: rememberedTargets.value,
        activeSessionId: sessions.activeSessionId,
        profileNameFor: (session) => sessions.profileForSession(session)?.name ?? null,
        isQuickSession: (session) => sessions.isQuickProfile(session.profileId),
        selectionExplicit,
      });
      previousConnectedSshIds = new Set(connected.map((session) => session.id));
      invalidateStaleProposals();
    },
    { flush: 'sync', immediate: true },
  );

  function makeDraftProposal(
    content: string,
    target: AssistantProposalTargetSnapshot | null,
    alreadyStale = false,
  ): Pick<AssistantMessage, 'proposal' | 'proposalNotice'> {
    const parsed = parseAssistantDraftContent(content);
    if (parsed.content === null) return parsed.notice ? { proposalNotice: parsed.notice } : {};

    const targetSnapshot = target ? { ...target } : null;
    const stale = target ? alreadyStale || !proposalTargetMatches(target) : false;
    if (parsed.content.kind === 'change-plan.draft') {
      return {
        proposal: {
          version: 1,
          risk: 'draft',
          ...parsed.content,
          target: targetSnapshot,
          stale,
        },
      };
    }

    return {
      proposal: {
        version: 1,
        risk: 'draft',
        ...parsed.content,
        target: targetSnapshot,
        stale,
      },
    };
  }

  function hydrateHistoryMessage(message: AssistantHistoryMessage): AssistantMessage {
    const hydrated: AssistantMessage = { ...message, status: 'complete' };
    if (message.role === 'assistant' && message.mode === 'draft') {
      Object.assign(hydrated, makeDraftProposal(message.content, null));
    }
    return hydrated;
  }

  async function initializeOnce(): Promise<void> {
    const [providerResult, conversationsResult] = await Promise.all([
      getAssistantProvider(),
      listAssistantConversations(),
    ]);
    if (providerResult.ok) provider.value = providerResult.data;
    else error.value = providerResult.error.messageKey;
    if (!conversationsResult.ok) {
      historyError.value = conversationsResult.error.messageKey;
      return;
    }
    conversations.value = conversationsResult.data.conversations;
    activeConversationId.value = conversationsResult.data.activeConversationId;
    if (!activeConversationId.value) return;
    const historyResult = await loadAssistantHistory(activeConversationId.value);
    if (!historyResult.ok) {
      historyError.value = historyResult.error.messageKey;
      return;
    }
    messages.value = historyResult.data.map(hydrateHistoryMessage);
    browserHistories.set(activeConversationId.value, messages.value.map((message) => ({ ...message })));
    historyError.value = null;
  }

  async function initialize(): Promise<void> {
    initialization ??= initializeOnce();
    await initialization;
  }

  async function configure(input: { endpoint: string; model: string; apiKey: string }): Promise<boolean> {
    if (busy.value || historySaving.value) return false;
    const result = await saveAssistantProvider(input);
    if (!result.ok) {
      error.value = result.error.messageKey;
      return false;
    }
    provider.value = result.data;
    error.value = null;
    useEventsStore().record('system', 'ASSISTANT_PROVIDER_CONFIGURED', 'success');
    return true;
  }

  async function setProviderConsent(consent: boolean): Promise<boolean> {
    if (!provider.value.configured || busy.value || historySaving.value) return false;
    const result = await setAssistantProviderConsent(consent);
    if (!result.ok) {
      error.value = result.error.messageKey;
      return false;
    }
    provider.value = result.data;
    error.value = null;
    useEventsStore().record('system', consent ? 'ASSISTANT_PROVIDER_CONSENT_GRANTED' : 'ASSISTANT_PROVIDER_CONSENT_REVOKED', 'info');
    return true;
  }

  async function setModel(model: string): Promise<boolean> {
    const normalized = model.trim();
    if (!normalized || normalized.length > 120 || busy.value || historySaving.value || !provider.value.configured) return false;
    if (normalized === provider.value.model) return true;
    const result = await updateAssistantModel(normalized);
    if (!result.ok) {
      error.value = result.error.messageKey;
      return false;
    }
    provider.value = result.data;
    error.value = null;
    useEventsStore().record('system', 'ASSISTANT_PROVIDER_MODEL_CHANGED', 'info');
    return true;
  }

  async function listenForChunks(): Promise<void> {
    if (!isTauriRuntime() || unlisten) return;
    unlisten = await listen<AssistantChunk>('assistant-chunk', ({ payload }) => {
      if (payload.requestId !== activeRequestId.value) return;
      const message = messages.value.find((item) => item.id === payload.requestId && item.role === 'assistant');
      if (!message) return;
      if (payload.text) message.content += payload.text;
      if (payload.error) {
        error.value = payload.error.messageKey;
        message.status = payload.error.code === 'ASSISTANT_CANCELLED' ? 'cancelled' : 'failed';
        useEventsStore().record('system', payload.error.code, message.status === 'failed' ? 'error' : 'warning', { requestId: payload.requestId });
      } else if (payload.done) {
        message.status = 'complete';
        message.finishReason = payload.finishReason ?? null;
        message.streamIncomplete = Boolean(payload.streamIncomplete);
        if (message.finishReason === 'length') {
          message.continuationReason = 'truncated';
        } else if (message.streamIncomplete) {
          message.continuationReason = 'incomplete_stream';
        }
        if (message.mode === 'draft') {
          const pending = pendingProposalTargets.get(payload.requestId);
          Object.assign(
            message,
            makeDraftProposal(message.content, pending?.target ?? null, pending?.stale ?? false),
          );
        }
        useEventsStore().record('system', 'ASSISTANT_RESPONSE_COMPLETED', 'success', { requestId: payload.requestId });
      }
      if (payload.done) cancelError.value = null;
      if (payload.done && activeCompletion?.requestId === payload.requestId) {
        const completion = activeCompletion;
        activeCompletion = null;
        completion.resolve();
      }
    });
  }

  async function persistHistory(): Promise<void> {
    if (!activeConversationId.value) return;
    const history: AssistantHistoryMessage[] = messages.value
      .filter((item) => item.status === 'complete' && item.content.trim())
      .slice(-24)
      .map(({ id, role, mode, content }) => ({ id, role, mode, content }));
    historySaving.value = true;
    try {
      const result = await saveAssistantHistory(activeConversationId.value, history);
      if (!result.ok) {
        historyError.value = result.error.messageKey;
        return;
      }
      conversations.value = result.data.conversations;
      historyError.value = null;
    } finally {
      historySaving.value = false;
    }
  }

  function buildHistoryForProvider(excludeExecResultMessageId?: string): AssistantTurn[] {
    const turns: AssistantTurn[] = [];
    for (const item of messages.value) {
      if (item.status !== 'complete' || !item.content.trim()) continue;
      turns.push({ role: item.role, content: item.content.slice(0, 8_000) });
      if (item.id === excludeExecResultMessageId) continue;
      if (item.execAction?.status === 'completed' && item.execAction.result) {
        turns.push({
          role: 'user',
          content: formatAssistantExecOutputForModel(item.execAction.result, 6_000, item.execAction.targetLabel),
        });
      } else if (item.execAction?.status === 'denied') {
        const targetPrefix = item.execAction.targetLabel ? ` on ${item.execAction.targetLabel}` : '';
        turns.push({
          role: 'user',
          content: `[FILEX notice] User declined to run command${targetPrefix}: ${item.execAction.command}`,
        });
      }
    }
    return turns.slice(-12);
  }

  function currentSelectedSshTargets(): AssistantExecTargetCandidate[] {
    return selectedTargetSessions.value.map((session) => ({
      sessionId: session.id,
      generation: session.generation,
      host: session.host,
      port: session.port,
      name: sessionDisplayName(session),
      username: session.username,
    }));
  }

  async function streamAssistantTurn(options: {
    prompt: string;
    mode: AssistantMode;
    context: string | null;
    proposalTarget: AssistantProposalTargetSnapshot | null;
    contextFileIds: string[];
    appendUserMessage: boolean;
    excludeExecResultMessageId?: string;
  }): Promise<AssistantMessage | null> {
    const requestId = globalThis.crypto?.randomUUID?.() ?? `assistant-${Date.now()}`;
    const pendingTarget: PendingProposalTarget = {
      target: options.mode === 'draft' && options.proposalTarget ? { ...options.proposalTarget } : null,
      stale: false,
    };
    pendingProposalTargets.set(requestId, pendingTarget);
    try {
      await listenForChunks();
    } catch (cause: unknown) {
      pendingProposalTargets.delete(requestId);
      throw cause;
    }
    if (pendingTarget.target && !proposalTargetMatches(pendingTarget.target)) {
      pendingTarget.stale = true;
    }
    const completionPromise = new Promise<void>((resolve) => {
      activeCompletion = { requestId, resolve };
    });
    const history = buildHistoryForProvider(options.excludeExecResultMessageId);
    activeRequestId.value = requestId;
    cancelError.value = null;
    busy.value = true;
    error.value = null;
    if (options.appendUserMessage) {
      messages.value.push({
        id: `user-${requestId}`,
        role: 'user',
        mode: options.mode,
        content: options.prompt.trim(),
        status: 'complete',
      });
    }
    const assistantMessage: AssistantMessage = {
      id: requestId,
      role: 'assistant',
      mode: options.mode,
      content: '',
      status: 'streaming',
    };
    messages.value.push(assistantMessage);
    useEventsStore().record('system', 'ASSISTANT_REQUEST_STARTED', 'info', {
      requestId,
      mode: options.mode,
      contextAttached: options.context !== null || options.contextFileIds.length > 0,
    });
    try {
      const result = await streamAssistantResponse({
        requestId,
        prompt: options.prompt.trim(),
        mode: options.mode,
        context: options.context,
        contextFileIds: options.contextFileIds,
        history,
      });
      if (messages.value.length > 24) messages.value.splice(0, messages.value.length - 24);
      if (!result.ok) {
        error.value = result.error.messageKey;
        const answer = messages.value.find((item) => item.id === requestId);
        if (answer) answer.status = 'failed';
        return null;
      }
      await completionPromise;
      busy.value = false;
      await persistHistory();
      return messages.value.find((item) => item.id === requestId) ?? null;
    } finally {
      if (activeCompletion?.requestId === requestId) {
        const completion = activeCompletion;
        activeCompletion = null;
        completion.resolve();
      }
      busy.value = false;
      activeRequestId.value = null;
      pendingProposalTargets.delete(requestId);
    }
  }

  async function processDiagnosticExec(
    message: AssistantMessage,
    context: string | null,
    stepIndex: number,
    recoveryCount = 0,
  ): Promise<void> {
    if (diagnosticCancelled || message.status !== 'complete' || message.mode !== 'diagnose') return;
    const candidates = currentSelectedSshTargets();
    const maxSteps = assistantDiagnoseMaxSteps(candidates.length);
    const parsed = parseAssistantExecFence(message.content);

    if (parsed.kind === 'malformed') {
      if (recoveryCount < 1 && stepIndex < maxSteps) {
        delete message.continuationReason;
        useEventsStore().record('system', 'ASSISTANT_EXEC_PARSE_RETRY', 'warning', { reason: parsed.reason });
        const repairPrompt = 'Your previous filex-exec-v1 block could not be parsed as valid JSON (check backslash escaping such as \\\\s or quotes, keep the command under 2,000 characters, and close the ``` fence). Emit one valid filex-exec-v1 JSON block now if you still need to run a command, or provide your diagnosis without a filex-exec-v1 block.';
        const nextMessage = await streamAssistantTurn({
          prompt: repairPrompt,
          mode: 'diagnose',
          context,
          proposalTarget: null,
          contextFileIds: [],
          appendUserMessage: false,
        });
        if (nextMessage) {
          await processDiagnosticExec(nextMessage, context, stepIndex, recoveryCount + 1);
        }
        return;
      }
      message.continuationReason = 'malformed_exec';
      return;
    }

    if (parsed.kind === 'none') {
      if (message.finishReason === 'length' || message.streamIncomplete) {
        if (recoveryCount < 1 && stepIndex < maxSteps) {
          delete message.continuationReason;
          useEventsStore().record('system', 'ASSISTANT_STREAM_CONTINUE_RETRY', 'warning', {
            finishReason: message.finishReason ?? 'eof',
          });
          const continuePrompt = 'Your previous response was cut off before finishing. Continue directly from where you stopped: if you intended to run a diagnostic command, emit one valid filex-exec-v1 JSON block now; otherwise complete your root-cause analysis.';
          const nextMessage = await streamAssistantTurn({
            prompt: continuePrompt,
            mode: 'diagnose',
            context,
            proposalTarget: null,
            contextFileIds: [],
            appendUserMessage: false,
          });
          if (nextMessage) {
            await processDiagnosticExec(nextMessage, context, stepIndex, recoveryCount + 1);
          }
          return;
        }
        message.continuationReason = message.finishReason === 'length' ? 'truncated' : 'incomplete_stream';
        return;
      }
      if (recoveryCount < 1 && stepIndex < maxSteps && looksLikeUnfulfilledDiagnosePromise(message.content)) {
        useEventsStore().record('system', 'ASSISTANT_DIAGNOSE_PROMISE_RETRY', 'info');
        const nudgePrompt = 'You mentioned running another inspection step but did not include a filex-exec-v1 block. If you need to run a command on the server, emit EXACTLY ONE valid filex-exec-v1 JSON block now; otherwise provide your final root-cause diagnosis.';
        const nextMessage = await streamAssistantTurn({
          prompt: nudgePrompt,
          mode: 'diagnose',
          context,
          proposalTarget: null,
          contextFileIds: [],
          appendUserMessage: false,
        });
        if (nextMessage) {
          await processDiagnosticExec(nextMessage, context, stepIndex, recoveryCount + 1);
        }
      }
      return;
    }

    if (stepIndex >= maxSteps) {
      message.continuationReason = 'step_limit';
      return;
    }
    delete message.continuationReason;
    const proposal = parsed.proposal;
    const matched = resolveAssistantExecTarget(proposal, candidates, sessions.activeSessionId);
    if (!matched) {
      message.execAction = {
        command: proposal.command,
        reason: proposal.reason,
        risk: 'requires_confirmation',
        status: 'failed',
        target: null,
        stale: true,
        stepIndex,
        errorKey: 'errors.sessionNotConnected',
      };
      return;
    }
    const target: AssistantProposalTargetSnapshot = {
      sessionId: matched.sessionId,
      generation: matched.generation,
      host: matched.host,
      port: matched.port,
      state: 'connected',
    };
    const targetLabel = matched.name !== `${matched.username}@${matched.host}` && matched.name !== matched.host
      ? `${matched.name} (${matched.host}:${matched.port})`
      : `${matched.host}:${matched.port}`;
    const classification = await classifyAssistantCommand(proposal.command);
    if (diagnosticCancelled) return;
    const risk: AssistantCommandRisk = classification.ok ? classification.data : 'requires_confirmation';
    if (risk === 'blocked') {
      message.execAction = {
        command: proposal.command,
        reason: proposal.reason,
        risk,
        status: 'blocked',
        target,
        targetLabel,
        stale: false,
        stepIndex,
        errorKey: 'errors.assistantCommandBlocked',
      };
      return;
    }
    message.execAction = {
      command: proposal.command,
      reason: proposal.reason,
      risk,
      status: 'pending_approval',
      target,
      targetLabel,
      stale: false,
      stepIndex,
    };
    const bindingKey = assistantApprovalBindingKey(target);
    const approvedForTarget = sessionApprovalsByBinding.value[bindingKey] ?? [];
    const currentPolicy = execPolicy.value;
    if (shouldAutoRunAssistantCommand(risk, currentPolicy, autoRunReadOnly.value)) {
      if (risk !== 'read_only') {
        message.execAction.autoApprovedByPolicy = currentPolicy;
      }
      await executeActionAndContinue(message, false, context);
    } else if (
      isAssistantCommandRememberedInSession(
        bindingKey,
        target,
        approvedForTarget,
        risk,
        proposal.command,
      )
    ) {
      message.execAction.autoApprovedInSession = true;
      await executeActionAndContinue(message, true, context);
    }
  }

  async function executeActionAndContinue(
    message: AssistantMessage,
    approvedByUser: boolean,
    context: string | null,
  ): Promise<void> {
    const action = message.execAction;
    if (!action || execBusy.value || busy.value) return;
    if (!action.target || action.stale || !proposalTargetMatches(action.target)) {
      action.stale = true;
      action.status = 'failed';
      action.errorKey = 'errors.sessionNotConnected';
      return;
    }
    execBusy.value = true;
    action.status = 'running';
    delete action.errorKey;
    let execResult: AssistantCommandExecutionResult | null = null;
    try {
      const result = await executeAssistantCommand({
        sessionId: action.target.sessionId,
        generation: action.target.generation,
        command: action.command,
        approvedByUser,
      });
      if (!result.ok) {
        action.status = 'failed';
        action.errorKey = result.error.messageKey;
        useEventsStore().record('system', result.error.code, 'warning');
        return;
      }
      execResult = result.data;
      action.result = execResult;
      action.status = 'completed';
      useEventsStore().record('system', 'ASSISTANT_COMMAND_EXECUTED', 'info', {
        risk: execResult.risk,
        exitCode: execResult.exitCode,
      });
    } finally {
      execBusy.value = false;
    }
    if (!execResult || diagnosticCancelled) return;
    const followUpPrompt = `${formatAssistantExecOutputForModel(execResult, 10_000, action.targetLabel)}\n\nContinue analyzing the server issue based on this command output. If more inspection is needed on this host or another selected host, immediately emit one valid JSON filex-exec-v1 block in this reply (including "target" when multiple hosts are selected, and double-escape backslashes in JSON strings); do not announce a next check without the block. Otherwise give a clear root-cause diagnosis and recommended actions.`;
    const nextMessage = await streamAssistantTurn({
      prompt: followUpPrompt,
      mode: 'diagnose',
      context,
      proposalTarget: null,
      contextFileIds: [],
      appendUserMessage: false,
      excludeExecResultMessageId: message.id,
    });
    if (nextMessage) {
      await processDiagnosticExec(nextMessage, context, action.stepIndex + 1, 0);
    }
  }

  async function approveExecAction(messageId: string, rememberForSession = false): Promise<void> {
    if (busy.value || execBusy.value) return;
    const message = messages.value.find((item) => item.id === messageId);
    if (!message?.execAction || message.execAction.status !== 'pending_approval') return;
    const action = message.execAction;
    if (
      rememberForSession
      && action.risk === 'requires_confirmation'
      && action.target
      && !action.stale
      && proposalTargetMatches(action.target)
    ) {
      const bindingKey = assistantApprovalBindingKey(action.target);
      const nextApproved = rememberAssistantSessionCommand(
        sessionApprovalsByBinding.value[bindingKey] ?? [],
        action.command,
      );
      sessionApprovalsByBinding.value = {
        ...sessionApprovalsByBinding.value,
        [bindingKey]: nextApproved,
      };
    }
    diagnosticCancelled = false;
    await executeActionAndContinue(message, true, lastDiagnoseContext);
  }

  async function denyExecAction(messageId: string): Promise<void> {
    if (busy.value || execBusy.value) return;
    const message = messages.value.find((item) => item.id === messageId);
    if (!message?.execAction || message.execAction.status !== 'pending_approval') return;
    message.execAction.status = 'denied';
    useEventsStore().record('system', 'ASSISTANT_COMMAND_DENIED', 'info');
    diagnosticCancelled = false;
    const followUpPrompt = `The user declined to execute the command \`${message.execAction.command}\`. Continue analyzing with the information already available, or suggest a safer read-only alternative.`;
    const nextMessage = await streamAssistantTurn({
      prompt: followUpPrompt,
      mode: 'diagnose',
      context: lastDiagnoseContext,
      proposalTarget: null,
      contextFileIds: [],
      appendUserMessage: false,
      excludeExecResultMessageId: message.id,
    });
    if (nextMessage) {
      await processDiagnosticExec(nextMessage, lastDiagnoseContext, message.execAction.stepIndex + 1, 0);
    }
  }

  async function send(
    prompt: string,
    mode: AssistantMode,
    context: string | null,
    proposalTarget: AssistantProposalTargetSnapshot | null = null,
    contextFileIds: string[] = [],
  ): Promise<boolean> {
    if (!provider.value.configured) return false;
    if (!provider.value.externalDataConsent) {
      error.value = 'errors.assistantConsentRequired';
      return false;
    }
    if (busy.value || execBusy.value || historySaving.value || !activeConversationId.value || !prompt.trim()) return false;
    if (selectedTargetSessions.value.length > 0) {
      persistSelectedTargets();
    }
    for (const item of messages.value) {
      if (item.continuationReason) delete item.continuationReason;
    }
    diagnosticCancelled = false;
    if (mode === 'diagnose') {
      lastDiagnoseContext = context;
    }
    const completed = await streamAssistantTurn({
      prompt,
      mode,
      context,
      proposalTarget,
      contextFileIds,
      appendUserMessage: true,
    });
    if (!completed) return false;
    if (mode === 'diagnose') {
      await processDiagnosticExec(completed, context, 0, 0);
    }
    return true;
  }

  async function continueMessage(messageId: string): Promise<boolean> {
    if (!provider.value.configured || !provider.value.externalDataConsent) return false;
    if (busy.value || execBusy.value || historySaving.value || !activeConversationId.value) return false;
    const message = messages.value.find((item) => item.id === messageId && item.role === 'assistant');
    if (!message || message.status !== 'complete') return false;
    const previousReason = message.continuationReason;
    delete message.continuationReason;
    diagnosticCancelled = false;

    if (message.mode === 'diagnose') {
      if (connectedSshSessions.value.length === 0) {
        error.value = 'errors.sessionNotConnected';
        if (previousReason) message.continuationReason = previousReason;
        return false;
      }
      const parsed = parseAssistantExecFence(message.content);
      if (parsed.kind === 'valid' && !message.execAction) {
        await processDiagnosticExec(message, lastDiagnoseContext, 0, 0);
        return true;
      }
      const continuationPrompt = previousReason === 'malformed_exec'
        ? 'The previous filex-exec-v1 block had invalid JSON formatting. Emit one valid, properly JSON-escaped filex-exec-v1 block now if another command is needed, or provide your diagnosis.'
        : 'Continue the server diagnosis from where you paused. If more inspection is needed, immediately emit one valid filex-exec-v1 JSON block; otherwise provide your root-cause analysis and recommended actions.';
      const nextMessage = await streamAssistantTurn({
        prompt: continuationPrompt,
        mode: 'diagnose',
        context: lastDiagnoseContext,
        proposalTarget: null,
        contextFileIds: [],
        appendUserMessage: false,
      });
      if (!nextMessage) {
        if (previousReason) message.continuationReason = previousReason;
        return false;
      }
      await processDiagnosticExec(nextMessage, lastDiagnoseContext, 0, 0);
      return true;
    }

    const nextMessage = await streamAssistantTurn({
      prompt: 'Continue directly from where your previous response stopped without repeating already written content.',
      mode: message.mode,
      context: null,
      proposalTarget: null,
      contextFileIds: [],
      appendUserMessage: false,
    });
    if (!nextMessage) {
      if (previousReason) message.continuationReason = previousReason;
      return false;
    }
    return true;
  }

  async function cancel(): Promise<boolean> {
    diagnosticCancelled = true;
    const requestId = activeRequestId.value;
    if (!requestId) return true;

    cancelError.value = null;
    const result = await cancelAssistantResponse(requestId);
    if (!result.ok) {
      cancelError.value = result.error.messageKey;
      useEventsStore().record('system', result.error.code, 'warning', { requestId });
      return false;
    }
    return true;
  }

  async function clearConversation(): Promise<void> {
    if (busy.value || historySaving.value || !activeConversationId.value) return;
    historySaving.value = true;
    try {
      if (!isTauriRuntime()) {
        browserHistories.set(activeConversationId.value, []);
        conversations.value = conversations.value.map((conversation) => conversation.id === activeConversationId.value
          ? { ...conversation, messageCount: 0, updatedAtMs: Date.now() }
          : conversation);
      } else {
        const result = await clearAssistantHistory(activeConversationId.value);
        if (!result.ok) {
          historyError.value = result.error.messageKey;
          return;
        }
        conversations.value = result.data.conversations;
      }
      messages.value = [];
      clearSessionApprovals();
      error.value = null;
      historyError.value = null;
    } finally {
      historySaving.value = false;
    }
  }

  async function createConversation(): Promise<boolean> {
    if (busy.value || historySaving.value) return false;
    historySaving.value = true;
    try {
      if (!isTauriRuntime()) {
        if (conversations.value.length >= ASSISTANT_CONVERSATION_LIMIT) {
          historyError.value = 'errors.assistantConversationLimit';
          return false;
        }
        const id = globalThis.crypto?.randomUUID?.() ?? `browser-${Date.now()}`;
        const now = Date.now();
        conversations.value.unshift({ id, title: '', createdAtMs: now, updatedAtMs: now, messageCount: 0 });
        activeConversationId.value = id;
        browserHistories.set(id, []);
        messages.value = [];
        clearSessionApprovals();
        historyError.value = null;
        error.value = null;
        return true;
      }
      const result = await createAssistantConversation();
      if (!result.ok) {
        historyError.value = result.error.code === 'ASSISTANT_CONVERSATION_LIMIT'
          ? 'errors.assistantConversationLimit'
          : result.error.messageKey;
        return false;
      }
      conversations.value = result.data.conversations;
      activeConversationId.value = result.data.activeConversationId;
      messages.value = [];
      clearSessionApprovals();
      browserHistories.set(activeConversationId.value, []);
      historyError.value = null;
      error.value = null;
      return true;
    } finally {
      historySaving.value = false;
    }
  }

  async function selectConversation(conversationId: string): Promise<boolean> {
    if (busy.value || historySaving.value || !conversationId) return false;
    if (conversationId === activeConversationId.value) return true;
    historySaving.value = true;
    try {
      if (!isTauriRuntime()) {
        if (!conversations.value.some((conversation) => conversation.id === conversationId)) return false;
        browserHistories.set(activeConversationId.value, messages.value.map((message) => ({ ...message })));
        activeConversationId.value = conversationId;
        messages.value = (browserHistories.get(conversationId) ?? []).map((message) => ({ ...message }));
        clearSessionApprovals();
        historyError.value = null;
        error.value = null;
        return true;
      }
      const selected = await selectAssistantConversation(conversationId);
      if (!selected.ok) {
        historyError.value = selected.error.messageKey;
        return false;
      }
      conversations.value = selected.data.conversations;
      activeConversationId.value = selected.data.activeConversationId;
      messages.value = [];
      clearSessionApprovals();
      const history = await loadAssistantHistory(conversationId);
      if (!history.ok) {
        historyError.value = history.error.messageKey;
        return false;
      }
      messages.value = history.data.map(hydrateHistoryMessage);
      browserHistories.set(conversationId, messages.value.map((message) => ({ ...message })));
      historyError.value = null;
      error.value = null;
      return true;
    } finally {
      historySaving.value = false;
    }
  }

  async function renameConversation(conversationId: string, title: string): Promise<boolean> {
    if (busy.value || historySaving.value || !conversationId) return false;
    historySaving.value = true;
    try {
      if (!isTauriRuntime()) {
        conversations.value = conversations.value.map((conversation) => conversation.id === conversationId
          ? { ...conversation, title: title.trim().slice(0, 120), updatedAtMs: Date.now() }
          : conversation);
        return true;
      }
      const result = await renameAssistantConversation(conversationId, title);
      if (!result.ok) {
        historyError.value = result.error.messageKey;
        return false;
      }
      conversations.value = result.data.conversations;
      historyError.value = null;
      return true;
    } finally {
      historySaving.value = false;
    }
  }

  async function deleteConversation(conversationId: string): Promise<boolean> {
    if (busy.value || historySaving.value || !conversationId || conversations.value.length <= 1) return false;
    historySaving.value = true;
    try {
      const previousActiveId = activeConversationId.value;
      if (!isTauriRuntime()) {
        conversations.value = conversations.value.filter((conversation) => conversation.id !== conversationId);
        browserHistories.delete(conversationId);
        if (previousActiveId === conversationId) {
          const nextConversation = conversations.value[0];
          if (!nextConversation) return false;
          activeConversationId.value = nextConversation.id;
          messages.value = (browserHistories.get(activeConversationId.value) ?? []).map((message) => ({ ...message }));
          clearSessionApprovals();
        }
        historyError.value = null;
        error.value = null;
        return true;
      }
      const result = await deleteAssistantConversation(conversationId);
      if (!result.ok) {
        historyError.value = result.error.messageKey;
        return false;
      }
      conversations.value = result.data.conversations;
      activeConversationId.value = result.data.activeConversationId;
      if (previousActiveId !== activeConversationId.value) {
        messages.value = [];
        clearSessionApprovals();
        const history = await loadAssistantHistory(activeConversationId.value);
        if (!history.ok) {
          historyError.value = history.error.messageKey;
          return false;
        }
        messages.value = history.data.map(hydrateHistoryMessage);
      }
      historyError.value = null;
      error.value = null;
      return true;
    } finally {
      historySaving.value = false;
    }
  }

  async function deleteConversations(conversationIds: readonly string[]): Promise<boolean> {
    const uniqueIds = [...new Set(conversationIds.map((id) => id.trim()).filter(Boolean))];
    if (busy.value || execBusy.value || historySaving.value || uniqueIds.length === 0) return false;
    historySaving.value = true;
    try {
      const previousActiveId = activeConversationId.value;
      const deleteSet = new Set(uniqueIds);
      if (!isTauriRuntime()) {
        const remaining = conversations.value.filter((conversation) => !deleteSet.has(conversation.id));
        if (remaining.length === conversations.value.length) return false;
        uniqueIds.forEach((id) => browserHistories.delete(id));
        if (remaining.length === 0) {
          const freshId = globalThis.crypto?.randomUUID?.() ?? `browser-${Date.now()}`;
          const now = Date.now();
          conversations.value = [{ id: freshId, title: '', createdAtMs: now, updatedAtMs: now, messageCount: 0 }];
          activeConversationId.value = freshId;
          browserHistories.set(freshId, []);
          messages.value = [];
          clearSessionApprovals();
        } else {
          conversations.value = remaining;
          if (deleteSet.has(previousActiveId)) {
            const next = [...remaining].sort((left, right) => right.updatedAtMs - left.updatedAtMs)[0];
            if (!next) return false;
            activeConversationId.value = next.id;
            messages.value = (browserHistories.get(next.id) ?? []).map((message) => ({ ...message }));
            clearSessionApprovals();
          }
        }
        historyError.value = null;
        error.value = null;
        return true;
      }
      const result = await deleteAssistantConversations(uniqueIds);
      if (!result.ok) {
        historyError.value = result.error.messageKey;
        return false;
      }
      conversations.value = result.data.conversations;
      activeConversationId.value = result.data.activeConversationId;
      if (previousActiveId !== activeConversationId.value || deleteSet.has(previousActiveId)) {
        messages.value = [];
        clearSessionApprovals();
        const history = await loadAssistantHistory(activeConversationId.value);
        if (!history.ok) {
          historyError.value = history.error.messageKey;
          return false;
        }
        messages.value = history.data.map(hydrateHistoryMessage);
      }
      historyError.value = null;
      error.value = null;
      return true;
    } finally {
      historySaving.value = false;
    }
  }

  async function clearConversations(conversationIds: readonly string[]): Promise<boolean> {
    const uniqueIds = [...new Set(conversationIds.map((id) => id.trim()).filter(Boolean))];
    if (busy.value || execBusy.value || historySaving.value || uniqueIds.length === 0) return false;
    historySaving.value = true;
    try {
      const clearSet = new Set(uniqueIds);
      if (!isTauriRuntime()) {
        const now = Date.now();
        let matched = false;
        conversations.value = conversations.value.map((conversation) => {
          if (!clearSet.has(conversation.id)) return conversation;
          matched = true;
          browserHistories.set(conversation.id, []);
          return { ...conversation, messageCount: 0, updatedAtMs: now };
        });
        if (!matched) return false;
        if (clearSet.has(activeConversationId.value)) {
          messages.value = [];
          clearSessionApprovals();
        }
        historyError.value = null;
        error.value = null;
        return true;
      }
      const result = await clearAssistantConversations(uniqueIds);
      if (!result.ok) {
        historyError.value = result.error.messageKey;
        return false;
      }
      conversations.value = result.data.conversations;
      activeConversationId.value = result.data.activeConversationId;
      if (clearSet.has(activeConversationId.value)) {
        messages.value = [];
        clearSessionApprovals();
      }
      historyError.value = null;
      error.value = null;
      return true;
    } finally {
      historySaving.value = false;
    }
  }

  return {
    provider,
    messages,
    conversations,
    activeConversationId,
    busy,
    execBusy,
    execPolicy,
    autoRunReadOnly,
    sessionApprovedCommands,
    connectedSshSessions,
    selectedTargetSessionIds,
    selectedTargetSessions,
    rememberedTargets,
    disconnectedRememberedProfiles,
    historySaving,
    error,
    cancelError,
    historyError,
    activeRequestId,
    initialize,
    configure,
    setProviderConsent,
    setModel,
    setSelectedTargetSessions,
    toggleTargetSession,
    selectAllConnectedTargets,
    send,
    continueMessage,
    cancel,
    approveExecAction,
    denyExecAction,
    clearSessionApprovals,
    setExecPolicy,
    clearConversation,
    clearConversations,
    createConversation,
    selectConversation,
    renameConversation,
    deleteConversation,
    deleteConversations,
  };
});
