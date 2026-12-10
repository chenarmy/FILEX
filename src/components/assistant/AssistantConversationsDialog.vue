<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import {
  Check,
  Eraser,
  MessageSquare,
  Pencil,
  Plus,
  Search,
  Trash2,
  X,
} from 'lucide-vue-next';
import type { AssistantConversationSummary } from '@/api/domain/assistantApi';
import {
  ASSISTANT_CONVERSATION_LIMIT,
  filterAssistantConversations,
  formatAssistantConversationTime,
  reconcileSelectedConversationIds,
} from '@/domain/assistantConversations';
import { t } from '@/i18n';
import { useAssistantStore } from '@/stores/assistant';
import { useUiStore } from '@/stores/ui';

const emit = defineEmits<{
  close: [];
  focusComposer: [];
}>();

const assistant = useAssistantStore();
const ui = useUiStore();

const searchInput = ref<HTMLInputElement | null>(null);
const renameInput = ref<HTMLInputElement | null>(null);
const selectAllCheckbox = ref<HTMLInputElement | null>(null);
const filterQuery = ref('');
const selectedIds = ref<string[]>([]);
const lastToggledId = ref<string | null>(null);
const renamingId = ref<string | null>(null);
const renameDraft = ref('');
const previousFocus = ref<HTMLElement | null>(null);
const restoreFocusOnClose = ref(true);

const actionsDisabled = computed(() => assistant.busy || assistant.execBusy || assistant.historySaving);
const filteredConversations = computed<AssistantConversationSummary[]>(() => (
  filterAssistantConversations(assistant.conversations, filterQuery.value, t('assistant.newConversation'))
));
const selectedIdSet = computed(() => new Set(selectedIds.value));
const visibleSelectedCount = computed(() => (
  filteredConversations.value.filter((conversation) => selectedIdSet.value.has(conversation.id)).length
));
const allVisibleSelected = computed(() => (
  filteredConversations.value.length > 0 && visibleSelectedCount.value === filteredConversations.value.length
));
const someVisibleSelected = computed(() => (
  visibleSelectedCount.value > 0 && visibleSelectedCount.value < filteredConversations.value.length
));
const selectedWithMessagesIds = computed(() => (
  assistant.conversations
    .filter((conversation) => selectedIdSet.value.has(conversation.id) && conversation.messageCount > 0)
    .map((conversation) => conversation.id)
));

watch(() => assistant.conversations, (conversations) => {
  selectedIds.value = reconcileSelectedConversationIds(selectedIds.value, conversations);
  if (renamingId.value && !conversations.some((conversation) => conversation.id === renamingId.value)) {
    renamingId.value = null;
    renameDraft.value = '';
  }
});

watch(someVisibleSelected, (indeterminate) => {
  if (selectAllCheckbox.value) {
    selectAllCheckbox.value.indeterminate = indeterminate;
  }
}, { immediate: true });

function displayTitle(conversation: AssistantConversationSummary): string {
  return conversation.title.trim() || t('assistant.newConversation');
}

function toggleSelection(conversationId: string, event: MouseEvent | Event): void {
  const shiftKey = event instanceof MouseEvent && event.shiftKey;
  if (shiftKey && lastToggledId.value) {
    const ids = filteredConversations.value.map((item) => item.id);
    const start = ids.indexOf(lastToggledId.value);
    const end = ids.indexOf(conversationId);
    if (start !== -1 && end !== -1) {
      const [from, to] = start <= end ? [start, end] : [end, start];
      const next = new Set(selectedIds.value);
      for (let index = from; index <= to; index += 1) {
        const id = ids[index];
        if (id) next.add(id);
      }
      selectedIds.value = [...next];
      lastToggledId.value = conversationId;
      return;
    }
  }
  const exists = selectedIdSet.value.has(conversationId);
  selectedIds.value = exists
    ? selectedIds.value.filter((id) => id !== conversationId)
    : [...selectedIds.value, conversationId];
  lastToggledId.value = conversationId;
}

function toggleSelectAllVisible(): void {
  const visibleIds = filteredConversations.value.map((conversation) => conversation.id);
  if (visibleIds.length === 0) return;
  if (allVisibleSelected.value) {
    const visibleSet = new Set(visibleIds);
    selectedIds.value = selectedIds.value.filter((id) => !visibleSet.has(id));
  } else {
    selectedIds.value = [...new Set([...selectedIds.value, ...visibleIds])];
  }
}

async function openConversation(conversationId: string): Promise<void> {
  if (actionsDisabled.value) return;
  if (conversationId !== assistant.activeConversationId) {
    const selected = await assistant.selectConversation(conversationId);
    if (!selected) return;
  }
  restoreFocusOnClose.value = false;
  emit('close');
  emit('focusComposer');
}

async function createAndOpenConversation(): Promise<void> {
  if (actionsDisabled.value) return;
  const created = await assistant.createConversation();
  if (!created) return;
  restoreFocusOnClose.value = false;
  emit('close');
  emit('focusComposer');
}

function startRename(conversation: AssistantConversationSummary): void {
  if (actionsDisabled.value) return;
  renamingId.value = conversation.id;
  renameDraft.value = conversation.title;
  void nextTick(() => {
    renameInput.value?.focus();
    renameInput.value?.select();
  });
}

function cancelRename(): void {
  renamingId.value = null;
  renameDraft.value = '';
}

async function commitRename(): Promise<void> {
  if (!renamingId.value || actionsDisabled.value) return;
  const saved = await assistant.renameConversation(renamingId.value, renameDraft.value);
  if (saved) {
    renamingId.value = null;
    renameDraft.value = '';
  }
}

async function clearSingle(conversation: AssistantConversationSummary): Promise<void> {
  if (actionsDisabled.value || conversation.messageCount === 0) return;
  const accepted = await ui.confirm({
    title: t('assistant.clearHistoryTitle'),
    message: t('assistant.clearConversationSingleMessage', { title: displayTitle(conversation) }),
    confirmLabel: t('assistant.clearConversationAction'),
    danger: true,
  });
  if (!accepted) return;
  await assistant.clearConversations([conversation.id]);
}

async function deleteSingle(conversation: AssistantConversationSummary): Promise<void> {
  if (actionsDisabled.value) return;
  const accepted = await ui.confirm({
    title: t('assistant.deleteConversationTitle'),
    message: t('assistant.deleteConversationMessage', { title: displayTitle(conversation) }),
    confirmLabel: t('assistant.deleteConversation'),
    danger: true,
  });
  if (!accepted) return;
  await assistant.deleteConversations([conversation.id]);
}

async function clearSelectedBatch(): Promise<void> {
  const targets = selectedWithMessagesIds.value;
  if (actionsDisabled.value || targets.length === 0) return;
  const accepted = await ui.confirm({
    title: t('assistant.batchClearTitle'),
    message: t('assistant.batchClearMessage', { count: targets.length }),
    confirmLabel: t('assistant.batchClearAction'),
    danger: true,
  });
  if (!accepted) return;
  const ok = await assistant.clearConversations(targets);
  if (ok) {
    selectedIds.value = [];
  }
}

async function deleteSelectedBatch(): Promise<void> {
  const targets = [...selectedIds.value];
  if (actionsDisabled.value || targets.length === 0) return;
  const accepted = await ui.confirm({
    title: t('assistant.batchDeleteTitle'),
    message: t('assistant.batchDeleteMessage', { count: targets.length }),
    confirmLabel: t('assistant.batchDeleteAction', { count: targets.length }),
    danger: true,
  });
  if (!accepted) return;
  const ok = await assistant.deleteConversations(targets);
  if (ok) {
    selectedIds.value = [];
  }
}

function close(): void {
  emit('close');
}

function handleKeydown(event: KeyboardEvent): void {
  if (event.isComposing || ui.confirmation) return;
  if (event.key === 'Escape') {
    event.preventDefault();
    event.stopPropagation();
    if (renamingId.value) {
      cancelRename();
      return;
    }
    close();
  }
}

onMounted(() => {
  previousFocus.value = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  if (selectAllCheckbox.value) {
    selectAllCheckbox.value.indeterminate = someVisibleSelected.value;
  }
  void nextTick(() => searchInput.value?.focus());
});

onBeforeUnmount(() => {
  if (restoreFocusOnClose.value) previousFocus.value?.focus();
});
</script>

<template>
  <div class="dialog-layer assistant-conversations-dialog-layer" @mousedown.self="close">
    <section
      class="dialog assistant-conversations-dialog"
      role="dialog"
      aria-modal="true"
      aria-labelledby="assistant-conversations-dialog-title"
      @keydown="handleKeydown"
    >
      <header class="dialog-header assistant-conversations-dialog-header">
        <div class="assistant-conversations-dialog-title">
          <MessageSquare :size="14" aria-hidden="true" />
          <strong id="assistant-conversations-dialog-title">{{ t('assistant.manageConversationsTitle') }}</strong>
          <span class="command-history-count mono">{{ assistant.conversations.length }} / {{ ASSISTANT_CONVERSATION_LIMIT }}</span>
        </div>
        <div class="assistant-conversations-header-actions">
          <button
            type="button"
            class="button primary"
            :disabled="actionsDisabled || assistant.conversations.length >= ASSISTANT_CONVERSATION_LIMIT"
            @click="createAndOpenConversation"
          >
            <Plus :size="12" aria-hidden="true" />{{ t('assistant.newChat') }}
          </button>
          <button
            type="button"
            class="icon-button"
            :aria-label="t('settings.close')"
            :title="t('settings.close')"
            @click="close"
          >
            <X :size="14" />
          </button>
        </div>
      </header>

      <div class="command-history-search-row">
        <Search :size="13" aria-hidden="true" />
        <input
          ref="searchInput"
          v-model="filterQuery"
          type="search"
          maxlength="120"
          :aria-label="t('assistant.searchConversations')"
          :placeholder="t('assistant.searchConversationsPlaceholder')"
        >
      </div>

      <div class="assistant-conversations-batch-bar">
        <label class="assistant-conversations-select-all">
          <input
            ref="selectAllCheckbox"
            type="checkbox"
            :checked="allVisibleSelected"
            :disabled="actionsDisabled || filteredConversations.length === 0"
            @change="toggleSelectAllVisible"
          >
          <span>{{ allVisibleSelected ? t('assistant.deselectAll') : t('assistant.selectAll') }}</span>
        </label>
        <span v-if="selectedIds.length > 0" class="assistant-conversations-selected-count">
          {{ t('assistant.selectedConversationsCount', { count: selectedIds.length }) }}
        </span>
        <div class="assistant-conversations-batch-actions">
          <button
            type="button"
            class="button"
            :disabled="actionsDisabled || selectedWithMessagesIds.length === 0"
            @click="clearSelectedBatch"
          >
            <Eraser :size="12" aria-hidden="true" />{{ t('assistant.batchClearAction') }}
          </button>
          <button
            type="button"
            class="button danger"
            :disabled="actionsDisabled || selectedIds.length === 0"
            @click="deleteSelectedBatch"
          >
            <Trash2 :size="12" aria-hidden="true" />{{
              selectedIds.length > 0
                ? t('assistant.batchDeleteAction', { count: selectedIds.length })
                : t('assistant.batchDeleteEmpty')
            }}
          </button>
        </div>
      </div>

      <div class="assistant-conversations-dialog-body">
        <p v-if="filteredConversations.length === 0" class="command-history-dialog-empty">
          {{ t('assistant.noMatchingConversations') }}
        </p>
        <ul v-else class="assistant-conversations-dialog-list" :aria-label="t('assistant.manageConversationsTitle')">
          <li
            v-for="conversation in filteredConversations"
            :key="conversation.id"
            class="assistant-conversations-dialog-row"
            :class="{
              active: conversation.id === assistant.activeConversationId,
              selected: selectedIdSet.has(conversation.id),
            }"
          >
            <label class="assistant-conversations-row-check">
              <input
                type="checkbox"
                :checked="selectedIdSet.has(conversation.id)"
                :disabled="actionsDisabled"
                :aria-label="t('assistant.selectConversationItem', { title: displayTitle(conversation) })"
                @click.stop="toggleSelection(conversation.id, $event)"
              >
            </label>

            <form
              v-if="renamingId === conversation.id"
              class="assistant-conversations-inline-rename"
              @submit.prevent="commitRename"
            >
              <input
                ref="renameInput"
                v-model="renameDraft"
                maxlength="120"
                :aria-label="t('assistant.conversationTitle')"
                :placeholder="t('assistant.conversationTitle')"
                @keydown.esc.stop.prevent="cancelRename"
              >
              <button
                type="submit"
                class="icon-button"
                :aria-label="t('assistant.saveConversationTitle')"
                :title="t('assistant.saveConversationTitle')"
                :disabled="actionsDisabled"
              >
                <Check :size="12" />
              </button>
              <button
                type="button"
                class="icon-button"
                :aria-label="t('assistant.cancel')"
                :title="t('assistant.cancel')"
                @click="cancelRename"
              >
                <X :size="12" />
              </button>
            </form>

            <template v-else>
              <button
                type="button"
                class="assistant-conversations-row-main"
                :disabled="actionsDisabled"
                @click="openConversation(conversation.id)"
              >
                <span class="assistant-conversations-row-title">
                  <strong>{{ displayTitle(conversation) }}</strong>
                  <span v-if="conversation.id === assistant.activeConversationId" class="assistant-conversations-active-badge">
                    {{ t('assistant.activeConversationBadge') }}
                  </span>
                </span>
                <small class="assistant-conversations-row-meta">
                  <span>{{ t('assistant.messageCount', { count: conversation.messageCount }) }}</span>
                  <span aria-hidden="true">·</span>
                  <span class="mono">{{ formatAssistantConversationTime(conversation.updatedAtMs) }}</span>
                </small>
              </button>

              <div class="assistant-conversations-row-actions">
                <button
                  type="button"
                  class="icon-button"
                  :aria-label="t('assistant.renameConversation')"
                  :title="t('assistant.renameConversation')"
                  :disabled="actionsDisabled"
                  @click="startRename(conversation)"
                >
                  <Pencil :size="12" />
                </button>
                <button
                  type="button"
                  class="icon-button"
                  :aria-label="t('assistant.clearConversationAction')"
                  :title="t('assistant.clearConversationAction')"
                  :disabled="actionsDisabled || conversation.messageCount === 0"
                  @click="clearSingle(conversation)"
                >
                  <Eraser :size="12" />
                </button>
                <button
                  type="button"
                  class="icon-button danger"
                  :aria-label="t('assistant.deleteConversation')"
                  :title="t('assistant.deleteConversation')"
                  :disabled="actionsDisabled"
                  @click="deleteSingle(conversation)"
                >
                  <Trash2 :size="12" />
                </button>
              </div>
            </template>
          </li>
        </ul>
      </div>

      <footer class="dialog-footer assistant-conversations-dialog-footer">
        <span class="assistant-conversations-footer-note">{{ t('assistant.manageConversationsFooterHint') }}</span>
        <button type="button" class="button" @click="close">{{ t('settings.close') }}</button>
      </footer>
    </section>
  </div>
</template>
