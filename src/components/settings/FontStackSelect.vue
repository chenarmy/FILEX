<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from 'vue';
import { ArrowDown, ArrowUp, Check, ChevronDown, X } from 'lucide-vue-next';
import { t } from '@/i18n';
import {
  canMoveFont,
  canRemoveFont,
  getFontOptionsForMode,
  moveFontSelection,
  parseFontStack,
  toggleFontSelection,
  type FontOption,
  type FontOptionGroup,
  type FontSelectMode,
} from '@/domain/fontOptions';

const props = defineProps<{
  modelValue: string;
  mode: FontSelectMode;
  label: string;
  disabled?: boolean;
}>();

const emit = defineEmits<{
  'update:modelValue': [value: string];
}>();

const rootRef = ref<HTMLElement | null>(null);
const triggerRef = ref<HTMLButtonElement | null>(null);
const dropdownRef = ref<HTMLElement | null>(null);
const open = ref(false);

const selectedFamilies = computed(() => parseFontStack(props.modelValue));
const selectedIndexMap = computed(() => {
  const map = new Map<string, number>();
  selectedFamilies.value.forEach((family, index) => {
    map.set(family.toLowerCase(), index + 1);
  });
  return map;
});

const allOptions = computed(() => getFontOptionsForMode(props.mode, selectedFamilies.value));

const groupedOptions = computed<Array<{ group: FontOptionGroup; title: string; items: FontOption[] }>>(() => {
  const order: FontOptionGroup[] = props.mode === 'terminal' ? ['mono', 'cjk'] : ['cjk', 'latin'];
  return order
    .map((group) => ({
      group,
      title: group === 'mono'
        ? t('settings.fontGroupMono')
        : group === 'cjk'
          ? (props.mode === 'terminal' ? t('settings.fontGroupCjkFallback') : t('settings.fontGroupCjk'))
          : t('settings.fontGroupLatin'),
      items: allOptions.value.filter((option) => option.group === group),
    }))
    .filter((section) => section.items.length > 0);
});

const previewSample = computed(() => (
  props.mode === 'terminal'
    ? t('settings.terminalFontPreviewSample')
    : t('settings.uiFontPreviewSample')
));

function selectedOrder(family: string): number | null {
  return selectedIndexMap.value.get(family.toLowerCase()) ?? null;
}

function isSelected(family: string): boolean {
  return selectedOrder(family) !== null;
}

function optionPreviewFamily(option: FontOption): string {
  const fallback = props.mode === 'terminal' ? 'monospace' : 'sans-serif';
  return `"${option.family.replace(/"/g, '')}", ${fallback}`;
}

function toggleOpen(): void {
  if (props.disabled) return;
  open.value = !open.value;
  if (open.value) {
    void nextTick(() => {
      dropdownRef.value?.scrollIntoView({ block: 'nearest' });
    });
  }
}

function close(restoreFocus = false): void {
  if (!open.value) return;
  open.value = false;
  if (restoreFocus) {
    triggerRef.value?.focus();
  }
}

function handleToggle(family: string): void {
  if (props.disabled) return;
  const next = toggleFontSelection(props.modelValue, family, props.mode);
  if (next !== props.modelValue) {
    emit('update:modelValue', next);
  }
}

function handleRemoveChip(family: string): void {
  if (props.disabled || !canRemoveFont(selectedFamilies.value, family, props.mode)) return;
  handleToggle(family);
}

function handleMove(family: string, direction: -1 | 1): void {
  if (props.disabled) return;
  const next = moveFontSelection(props.modelValue, family, direction, props.mode);
  if (next !== props.modelValue) {
    emit('update:modelValue', next);
  }
}

function handleKeydown(event: KeyboardEvent): void {
  if (event.key === 'Escape' && open.value) {
    event.preventDefault();
    event.stopPropagation();
    close(true);
  }
}

function handleDocumentPointerDown(event: PointerEvent): void {
  if (!open.value || !rootRef.value) return;
  if (event.target instanceof Node && !rootRef.value.contains(event.target)) {
    close(false);
  }
}

onMounted(() => {
  document.addEventListener('pointerdown', handleDocumentPointerDown, true);
});

onBeforeUnmount(() => {
  document.removeEventListener('pointerdown', handleDocumentPointerDown, true);
});
</script>

<template>
  <div ref="rootRef" class="font-select" :class="{ 'is-open': open, 'is-disabled': disabled }" @keydown="handleKeydown">
    <button
      ref="triggerRef"
      type="button"
      class="font-select-trigger"
      :aria-label="label"
      :aria-expanded="open"
      aria-haspopup="listbox"
      :disabled="disabled"
      @click="toggleOpen"
    >
      <span class="font-select-chips">
        <span
          v-for="(family, index) in selectedFamilies"
          :key="family"
          class="font-select-chip"
        >
          <span class="font-select-chip-order">{{ index + 1 }}</span>
          <span class="font-select-chip-name">{{ family }}</span>
          <span
            v-if="canRemoveFont(selectedFamilies, family, mode)"
            role="button"
            tabindex="-1"
            class="font-select-chip-remove"
            :aria-label="t('settings.fontRemove', { font: family })"
            @click.stop="handleRemoveChip(family)"
          >
            <X :size="11" />
          </span>
        </span>
      </span>
      <ChevronDown :size="14" class="font-select-chevron" />
    </button>

    <div
      v-if="open"
      ref="dropdownRef"
      class="font-select-dropdown"
      role="listbox"
      aria-multiselectable="true"
      :aria-label="label"
    >
      <div v-for="section in groupedOptions" :key="section.group" class="font-select-group">
        <div class="font-select-group-title">{{ section.title }}</div>
        <div
          v-for="option in section.items"
          :key="option.family"
          class="font-select-option-row"
          :class="{ selected: isSelected(option.family) }"
        >
          <button
            type="button"
            role="option"
            class="font-select-option"
            :aria-selected="isSelected(option.family)"
            :disabled="isSelected(option.family) && !canRemoveFont(selectedFamilies, option.family, mode)"
            @click="handleToggle(option.family)"
          >
            <span class="font-select-check" :class="{ checked: isSelected(option.family) }">
              <Check v-if="isSelected(option.family)" :size="11" />
            </span>
            <span class="font-select-option-label" :style="{ fontFamily: optionPreviewFamily(option) }">
              {{ option.label }}
            </span>
            <span v-if="option.bundled" class="font-select-badge">{{ t('settings.fontBundled') }}</span>
            <span v-else-if="option.custom" class="font-select-badge">{{ t('settings.fontCustom') }}</span>
          </button>

          <div v-if="isSelected(option.family)" class="font-select-option-actions">
            <span class="font-select-order-pill">#{{ selectedOrder(option.family) }}</span>
            <button
              type="button"
              class="font-select-move-btn"
              :aria-label="t('settings.fontMoveUp', { font: option.label })"
              :title="t('settings.fontMoveUp', { font: option.label })"
              :disabled="!canMoveFont(selectedFamilies, option.family, -1, mode)"
              @click.stop="handleMove(option.family, -1)"
            >
              <ArrowUp :size="11" />
            </button>
            <button
              type="button"
              class="font-select-move-btn"
              :aria-label="t('settings.fontMoveDown', { font: option.label })"
              :title="t('settings.fontMoveDown', { font: option.label })"
              :disabled="!canMoveFont(selectedFamilies, option.family, 1, mode)"
              @click.stop="handleMove(option.family, 1)"
            >
              <ArrowDown :size="11" />
            </button>
          </div>
        </div>
      </div>
    </div>

    <div class="font-select-preview" :class="{ 'is-terminal': mode === 'terminal' }" :style="{ fontFamily: modelValue }">
      {{ previewSample }}
    </div>
  </div>
</template>

<style scoped>
.font-select {
  display: grid;
  gap: 6px;
  min-width: 0;
}

.font-select-trigger {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  width: 100%;
  min-height: 34px;
  padding: 5px 10px;
  text-align: start;
  color: hsl(var(--foreground));
  background: var(--hig-input-fill, hsl(var(--surface-inset)));
  border: 1px solid var(--hig-hairline-strong, hsl(var(--input)));
  border-radius: var(--radius);
  transition: border-color var(--duration-micro) var(--ease-apple),
    background var(--duration-micro) var(--ease-apple),
    box-shadow var(--duration-micro) var(--ease-apple);
}

.font-select-trigger:hover:not(:disabled) {
  border-color: hsl(var(--input-hover));
}

.font-select.is-open .font-select-trigger,
.font-select-trigger:focus-visible {
  background: hsl(var(--card));
  border-color: hsl(var(--ring) / 0.8);
  box-shadow: 0 0 0 2.5px hsl(var(--ring) / 0.16);
  outline: none;
}

.font-select-chips {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 5px;
  min-width: 0;
  flex: 1;
}

.font-select-chip {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  max-width: 100%;
  padding: 2px 6px;
  border-radius: var(--radius-xs);
  background: hsl(var(--primary) / 0.13);
  border: 1px solid hsl(var(--primary) / 0.28);
  color: hsl(var(--foreground));
  font-size: 0.7857rem;
  line-height: 1.3;
}

.font-select-chip-order {
  color: hsl(var(--primary));
  font-size: 0.7143rem;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}

.font-select-chip-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.font-select-chip-remove {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 15px;
  height: 15px;
  border-radius: 3px;
  color: hsl(var(--muted-foreground));
  cursor: pointer;
}

.font-select-chip-remove:hover {
  background: hsl(var(--foreground) / 0.12);
  color: hsl(var(--foreground));
}

.font-select-chevron {
  flex-shrink: 0;
  color: hsl(var(--muted-foreground));
  transition: transform var(--duration-micro) var(--ease-apple);
}

.font-select.is-open .font-select-chevron {
  transform: rotate(180deg);
}

.font-select-dropdown {
  display: grid;
  gap: 6px;
  max-height: 248px;
  overflow-y: auto;
  padding: 6px;
  border: 1px solid var(--hig-hairline-strong, hsl(var(--border)));
  border-radius: var(--radius-popover);
  background: var(--hig-menu-bg, hsl(var(--popover)));
  box-shadow: var(--shadow-popover);
}

.font-select-group {
  display: grid;
  gap: 2px;
}

.font-select-group + .font-select-group {
  padding-top: 6px;
  border-top: 1px solid var(--hig-hairline, hsl(var(--border-subtle)));
}

.font-select-group-title {
  padding: 2px 8px 4px;
  color: hsl(var(--muted-foreground));
  font-size: 0.7143rem;
  font-weight: 600;
  letter-spacing: 0.04em;
}

.font-select-option-row {
  display: flex;
  align-items: center;
  gap: 6px;
  border-radius: var(--radius-control);
  transition: background var(--duration-micro) var(--ease-apple);
}

.font-select-option-row:hover {
  background: var(--hig-hover-fill, hsl(var(--fill-subtle)));
}

.font-select-option-row.selected {
  background: hsl(var(--primary) / 0.1);
}

.font-select-option {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: 1;
  min-width: 0;
  min-height: 28px;
  padding: 4px 8px;
  border: 0;
  background: transparent;
  text-align: start;
  color: hsl(var(--foreground));
  font-size: 0.8214rem;
}

.font-select-option:disabled {
  opacity: 0.82;
  cursor: default;
}

.font-select-check {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 15px;
  height: 15px;
  flex-shrink: 0;
  border-radius: 4px;
  border: 1px solid var(--hig-hairline-strong, hsl(var(--input)));
  background: transparent;
  color: hsl(var(--primary-foreground));
}

.font-select-check.checked {
  border-color: hsl(var(--primary));
  background: hsl(var(--primary));
}

.font-select-option-label {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.font-select-badge {
  flex-shrink: 0;
  padding: 1px 5px;
  border-radius: 999px;
  background: hsl(var(--primary) / 0.14);
  color: hsl(var(--primary));
  font-size: 0.6786rem;
  font-weight: 600;
}

.font-select-option-actions {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  padding-inline-end: 6px;
}

.font-select-order-pill {
  min-width: 22px;
  text-align: center;
  color: hsl(var(--muted-foreground));
  font-size: 0.7143rem;
  font-variant-numeric: tabular-nums;
}

.font-select-move-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 20px;
  height: 20px;
  padding: 0;
  border: 1px solid transparent;
  border-radius: 4px;
  background: transparent;
  color: hsl(var(--muted-foreground));
}

.font-select-move-btn:hover:not(:disabled) {
  background: var(--hig-active-fill, hsl(var(--accent)));
  color: hsl(var(--foreground));
}

.font-select-preview {
  padding: 6px 10px;
  border-radius: var(--radius-control);
  border: 1px solid var(--hig-hairline, hsl(var(--border-subtle)));
  background: hsl(var(--surface-inset));
  color: hsl(var(--text-secondary));
  font-size: 0.8214rem;
  line-height: 1.45;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.font-select-preview.is-terminal {
  background: hsl(var(--terminal-bg));
  color: hsl(220 20% 88%);
}
</style>
