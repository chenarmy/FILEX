<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import {
  Check,
  Copy,
  CornerDownLeft,
  History,
  Search,
  Terminal,
  Trash2,
  X,
} from 'lucide-vue-next';
import { MAX_PROFILE_COMMAND_HISTORY_ENTRIES } from '@/domain/commandHistory';
import { t } from '@/i18n';
import { useSessionsStore } from '@/stores/sessions';
import { useUiStore } from '@/stores/ui';
import type { ProfileCommandHistoryEntry } from '@/types/contracts';

const emit = defineEmits<{
  close: [];
  'terminal-focus': [];
}>();

const sessions = useSessionsStore();
const ui = useUiStore();

const filterInput = ref<HTMLInputElement | null>(null);
const filterQuery = ref('');
const activeIndex = ref(0);
const sending = ref(false);
const copiedId = ref<string | null>(null);
const previousFocus = ref<HTMLElement | null>(null);
const restoreFocusOnClose = ref(true);
let copiedTimer: number | null = null;
const encoder = new TextEncoder();

const connected = computed(() => sessions.activeSession?.state === 'connected');
const allEntries = computed<ProfileCommandHistoryEntry[]>(() => (
  sessions.commandHistoryEntries.slice(0, MAX_PROFILE_COMMAND_HISTORY_ENTRIES)
));

const filteredEntries = computed<ProfileCommandHistoryEntry[]>(() => {
  const query = filterQuery.value.trim().toLowerCase();
  if (!query) return allEntries.value;
  return allEntries.value.filter((entry) => entry.command.toLowerCase().includes(query));
});

const activeEntry = computed<ProfileCommandHistoryEntry | null>(() => (
  filteredEntries.value[activeIndex.value] ?? filteredEntries.value[0] ?? null
));

watch(filteredEntries, (entries) => {
  if (entries.length === 0) {
    activeIndex.value = 0;
  } else if (activeIndex.value >= entries.length) {
    activeIndex.value = 0;
  }
});

function moveActive(direction: 1 | -1): void {
  const count = filteredEntries.value.length;
  if (count === 0) return;
  activeIndex.value = (activeIndex.value + direction + count) % count;
}

async function copyEntry(entry: ProfileCommandHistoryEntry): Promise<void> {
  try {
    if (!navigator.clipboard?.writeText) throw new Error('Clipboard unavailable');
    await navigator.clipboard.writeText(entry.command);
    copiedId.value = entry.id;
    if (copiedTimer !== null) window.clearTimeout(copiedTimer);
    copiedTimer = window.setTimeout(() => {
      copiedId.value = null;
      copiedTimer = null;
    }, 1_600);
    ui.notify(t('commandBar.copied'));
  } catch {
    ui.notify(t('commandBar.copyFailed'), 'error');
  }
}

async function insertEntry(entry: ProfileCommandHistoryEntry, execute: boolean): Promise<void> {
  const sessionId = sessions.activeSessionId;
  if (!sessionId || !connected.value || sending.value) return;
  sending.value = true;
  try {
    const payload = execute ? `${entry.command}\r` : entry.command;
    const sent = await sessions.writeToSession(sessionId, encoder.encode(payload));
    if (!sent) return;
    if (execute) {
      await sessions.recordCommandHistory(entry.command, sessionId);
    }
    restoreFocusOnClose.value = false;
    emit('close');
    emit('terminal-focus');
  } finally {
    sending.value = false;
  }
}

async function deleteEntry(entry: ProfileCommandHistoryEntry): Promise<void> {
  await sessions.removeCommandHistoryEntry(entry.id);
}

async function clearAll(): Promise<void> {
  if (allEntries.value.length === 0) return;
  const accepted = await ui.confirm({
    title: t('commandBar.clearHistoryTitle'),
    message: sessions.activeHistoryPersisted
      ? t('commandBar.clearHistoryPersistedMessage')
      : t('commandBar.clearHistoryMessage'),
    confirmLabel: t('commandBar.clearHistory'),
    danger: true,
  });
  if (!accepted) return;
  await sessions.clearCommandHistory();
}

function close(): void {
  emit('close');
}

function handleKeydown(event: KeyboardEvent): void {
  if (event.isComposing || ui.confirmation) return;
  if (event.key === 'Escape') {
    event.preventDefault();
    event.stopPropagation();
    close();
    return;
  }
  if (event.key === 'ArrowDown') {
    event.preventDefault();
    moveActive(1);
    return;
  }
  if (event.key === 'ArrowUp') {
    event.preventDefault();
    moveActive(-1);
    return;
  }
  if (event.key === 'Enter' && activeEntry.value && connected.value) {
    event.preventDefault();
    void insertEntry(activeEntry.value, event.ctrlKey || event.metaKey || event.shiftKey);
  }
}

onMounted(() => {
  previousFocus.value = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  void nextTick(() => filterInput.value?.focus());
});

onBeforeUnmount(() => {
  if (copiedTimer !== null) window.clearTimeout(copiedTimer);
  if (restoreFocusOnClose.value) previousFocus.value?.focus();
});
</script>

<template>
  <div class="dialog-layer command-history-dialog-layer" @mousedown.self="close">
    <section
      class="dialog command-history-dialog"
      role="dialog"
      aria-modal="true"
      aria-labelledby="command-history-dialog-title"
      @keydown="handleKeydown"
    >
      <header class="dialog-header command-history-dialog-header">
        <div class="command-history-dialog-title">
          <History :size="14" aria-hidden="true" />
          <strong id="command-history-dialog-title">{{ t('commandHistoryDialog.title') }}</strong>
          <span class="command-history-count mono">{{ allEntries.length }} / {{ MAX_PROFILE_COMMAND_HISTORY_ENTRIES }}</span>
        </div>
        <div class="command-history-header-actions">
          <button
            type="button"
            class="icon-button danger"
            :disabled="allEntries.length === 0"
            :aria-label="t('commandBar.clearHistory')"
            :title="t('commandBar.clearHistory')"
            @click="clearAll"
          >
            <Trash2 :size="13" />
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
          ref="filterInput"
          v-model="filterQuery"
          type="search"
          maxlength="160"
          :aria-label="t('commandBar.historyFilter')"
          :placeholder="t('commandHistoryDialog.filterPlaceholder')"
        >
      </div>

      <div class="command-history-dialog-body">
        <p v-if="filteredEntries.length === 0" class="command-history-dialog-empty">
          {{ allEntries.length === 0 ? t('commandHistoryDialog.empty') : t('commandHistoryDialog.noMatches') }}
        </p>
        <ul v-else class="command-history-dialog-list" role="listbox" :aria-label="t('commandHistoryDialog.title')">
          <li
            v-for="(entry, index) in filteredEntries"
            :key="entry.id"
            class="command-history-dialog-item"
            :class="{ active: index === activeIndex }"
            role="option"
            :aria-selected="index === activeIndex"
            @mouseenter="activeIndex = index"
          >
            <button
              type="button"
              class="command-history-dialog-command mono"
              :disabled="!connected || sending"
              :title="t('commandHistoryDialog.insertHint')"
              @click="insertEntry(entry, false)"
            >
              <span class="command-history-index">{{ index + 1 }}</span>
              <span class="command-history-text">{{ entry.command }}</span>
            </button>
            <div class="command-history-dialog-actions">
              <button
                type="button"
                class="command-history-action-btn"
                :disabled="!connected || sending"
                :aria-label="t('commandHistoryDialog.insertAction')"
                :title="t('commandHistoryDialog.insertHint')"
                @click="insertEntry(entry, false)"
              >
                <Terminal :size="12" />
                <span>{{ t('commandHistoryDialog.insertShort') }}</span>
              </button>
              <button
                type="button"
                class="command-history-action-btn primary"
                :disabled="!connected || sending"
                :aria-label="t('commandHistoryDialog.runAction')"
                :title="t('commandHistoryDialog.runHint')"
                @click="insertEntry(entry, true)"
              >
                <CornerDownLeft :size="12" />
                <span>{{ t('commandHistoryDialog.runShort') }}</span>
              </button>
              <button
                type="button"
                class="icon-button"
                :aria-label="t('commandBar.copyHistory')"
                :title="t('commandBar.copyHistory')"
                @click="copyEntry(entry)"
              >
                <Check v-if="copiedId === entry.id" :size="12" />
                <Copy v-else :size="12" />
              </button>
              <button
                type="button"
                class="icon-button danger"
                :aria-label="t('commandBar.deleteHistory')"
                :title="t('commandBar.deleteHistory')"
                @click="deleteEntry(entry)"
              >
                <Trash2 :size="12" />
              </button>
            </div>
          </li>
        </ul>
      </div>

      <footer class="dialog-footer command-history-dialog-footer">
        <span class="command-history-footer-hint">{{ t('commandHistoryDialog.footerHint') }}</span>
        <span class="command-history-footer-storage">
          {{ sessions.activeHistoryPersisted ? t('commandBar.historyPersistedNote') : t('commandBar.historyEphemeralNote') }}
        </span>
      </footer>
    </section>
  </div>
</template>
