import type { AssistantConversationSummary } from '@/api/domain/assistantApi';

export const ASSISTANT_CONVERSATION_LIMIT = 200;
export const ASSISTANT_RECENT_CONVERSATIONS_LIMIT = 10;

export function recentAssistantConversations(
  conversations: readonly AssistantConversationSummary[],
  limit = ASSISTANT_RECENT_CONVERSATIONS_LIMIT,
): AssistantConversationSummary[] {
  const normalizedLimit = Math.max(1, Math.floor(limit));
  return [...conversations]
    .sort((left, right) => right.updatedAtMs - left.updatedAtMs)
    .slice(0, normalizedLimit);
}

export function filterAssistantConversations(
  conversations: readonly AssistantConversationSummary[],
  query: string,
  untitledFallback: string,
): AssistantConversationSummary[] {
  const normalized = query.trim().toLowerCase();
  if (!normalized) return [...conversations];
  return conversations.filter((conversation) => {
    const title = (conversation.title.trim() || untitledFallback).toLowerCase();
    return title.includes(normalized);
  });
}

export function reconcileSelectedConversationIds(
  selectedIds: readonly string[],
  conversations: readonly AssistantConversationSummary[],
): string[] {
  const validIds = new Set(conversations.map((conversation) => conversation.id));
  const seen = new Set<string>();
  const next: string[] = [];
  for (const id of selectedIds) {
    if (!validIds.has(id) || seen.has(id)) continue;
    seen.add(id);
    next.push(id);
  }
  return next;
}

function pad2(value: number): string {
  return String(value).padStart(2, '0');
}

export function formatAssistantConversationTime(timestampMs: number, nowMs = Date.now()): string {
  if (!Number.isFinite(timestampMs) || timestampMs <= 0) return '—';
  const date = new Date(timestampMs);
  if (Number.isNaN(date.getTime())) return '—';
  const now = new Date(nowMs);
  const sameYear = date.getFullYear() === now.getFullYear();
  const sameDay = sameYear
    && date.getMonth() === now.getMonth()
    && date.getDate() === now.getDate();
  const hhmm = `${pad2(date.getHours())}:${pad2(date.getMinutes())}`;
  if (sameDay) return hhmm;
  const mmdd = `${pad2(date.getMonth() + 1)}-${pad2(date.getDate())}`;
  if (sameYear) return `${mmdd} ${hhmm}`;
  return `${date.getFullYear()}-${mmdd}`;
}
