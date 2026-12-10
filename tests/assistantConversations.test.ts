import { createPinia, setActivePinia } from 'pinia';
import { beforeEach, describe, expect, it } from 'vitest';
import type { AssistantConversationSummary } from '@/api/domain/assistantApi';
import {
  ASSISTANT_CONVERSATION_LIMIT,
  ASSISTANT_RECENT_CONVERSATIONS_LIMIT,
  filterAssistantConversations,
  formatAssistantConversationTime,
  recentAssistantConversations,
  reconcileSelectedConversationIds,
} from '@/domain/assistantConversations';
import { useAssistantStore } from '@/stores/assistant';

function makeSummary(index: number, overrides: Partial<AssistantConversationSummary> = {}): AssistantConversationSummary {
  return {
    id: `conv-${index}`,
    title: `Conversation ${index}`,
    createdAtMs: 1_700_000_000_000 + index * 1_000,
    updatedAtMs: 1_700_000_000_000 + index * 1_000,
    messageCount: index % 5,
    ...overrides,
  };
}

describe('assistant multi-conversation helpers and store batch actions', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    localStorage.clear();
  });

  it('caps quick dropdown view to the 10 most recently updated conversations while supporting >10 total', () => {
    expect(ASSISTANT_CONVERSATION_LIMIT).toBeGreaterThanOrEqual(200);
    expect(ASSISTANT_RECENT_CONVERSATIONS_LIMIT).toBe(10);

    const all = Array.from({ length: 15 }, (_, index) => makeSummary(index + 1));
    const recent = recentAssistantConversations(all);
    expect(recent).toHaveLength(10);
    expect(recent[0]?.id).toBe('conv-15');
    expect(recent[9]?.id).toBe('conv-6');
  });

  it('filters conversations by custom title or untitled fallback and reconciles batch selections', () => {
    const items = [
      makeSummary(1, { title: 'EMQX outage investigation' }),
      makeSummary(2, { title: '' }),
      makeSummary(3, { title: 'Nginx 502 error' }),
    ];

    expect(filterAssistantConversations(items, 'emqx', 'New conversation').map((item) => item.id)).toEqual(['conv-1']);
    expect(filterAssistantConversations(items, 'new conv', 'New conversation').map((item) => item.id)).toEqual(['conv-2']);
    expect(filterAssistantConversations(items, '', 'New conversation')).toHaveLength(3);

    expect(reconcileSelectedConversationIds(['conv-1', 'missing', 'conv-1', 'conv-3'], items)).toEqual([
      'conv-1',
      'conv-3',
    ]);
  });

  it('formats conversation timestamps concisely by recency', () => {
    const now = new Date(2026, 11, 10, 14, 30).getTime();
    const earlierToday = new Date(2026, 11, 10, 9, 5).getTime();
    const earlierYear = new Date(2026, 4, 3, 8, 15).getTime();
    const previousYear = new Date(2025, 1, 20, 18, 0).getTime();

    expect(formatAssistantConversationTime(earlierToday, now)).toBe('09:05');
    expect(formatAssistantConversationTime(earlierYear, now)).toBe('05-03 08:15');
    expect(formatAssistantConversationTime(previousYear, now)).toBe('2025-02-20');
    expect(formatAssistantConversationTime(0, now)).toBe('—');
  });

  it('creates more than 10 conversations and supports batch clear and batch delete (including deleting all)', async () => {
    const assistant = useAssistantStore();
    await assistant.initialize();

    for (let index = 0; index < 12; index += 1) {
      expect(await assistant.createConversation()).toBe(true);
    }
    expect(assistant.conversations.length).toBe(13);

    // Populate a synthetic message in the active conversation and batch-clear two conversations.
    const activeId = assistant.activeConversationId;
    const secondId = assistant.conversations[1]!.id;
    assistant.messages = [{
      id: 'm-1',
      role: 'user',
      mode: 'explain',
      content: 'hello',
      status: 'complete',
    }];
    expect(await assistant.clearConversations([activeId, secondId])).toBe(true);
    expect(assistant.messages).toHaveLength(0);

    // Batch-delete 5 conversations including the active one.
    const toDelete = assistant.conversations.slice(0, 5).map((item) => item.id);
    expect(await assistant.deleteConversations(toDelete)).toBe(true);
    expect(assistant.conversations).toHaveLength(8);
    expect(toDelete).not.toContain(assistant.activeConversationId);

    // Batch-delete all remaining conversations: automatically creates one fresh blank conversation.
    const allRemaining = assistant.conversations.map((item) => item.id);
    expect(await assistant.deleteConversations(allRemaining)).toBe(true);
    expect(assistant.conversations).toHaveLength(1);
    expect(assistant.activeConversationId).toBe(assistant.conversations[0]?.id);
    expect(assistant.messages).toHaveLength(0);
  });
});
