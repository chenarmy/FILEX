<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import {
  Check,
  ChevronRight,
  Clipboard,
  ClipboardPaste,
  Copy,
  CopyPlus,
  ArrowLeftRight,
  Download,
  Edit3,
  ExternalLink,
  FileCode2,
  FilePlus2,
  FolderInput,
  FolderOpen,
  FolderPlus,
  MoveUpRight,
  Package,
  RefreshCw,
  Scissors,
  ShieldCheck,
  Sparkles,
  Trash2,
  Upload,
} from 'lucide-vue-next';
import { clampMenuPosition, computeSubmenuPosition } from '@/domain/contextMenuPosition';
import { t } from '@/i18n';
import type {
  LocalFileEntry,
  RemoteFileEntry,
  TextEditorPreference,
} from '@/types/contracts';

type EditorSubmenu = 'openWith' | 'editor' | 'new';
type FileContextMenuAction =
  | 'refresh'
  | 'open'
  | 'openTextEditor'
  | 'openExternalEditor'
  | 'openSystem'
  | 'selectInternal'
  | 'selectExternal'
  | 'configureExternal'
  | 'copyPath'
  | 'copyForUpload'
  | 'clipboardCopy'
  | 'clipboardCut'
  | 'clipboardPaste'
  | 'duplicate'
  | 'move'
  | 'copyTo'
  | 'download'
  | 'downloadArchive'
  | 'remoteRelay'
  | 'uploadFiles'
  | 'uploadFolders'
  | 'pasteUpload'
  | 'createFile'
  | 'createFolder'
  | 'rename'
  | 'delete'
  | 'quickDelete'
  | 'permissions';

const props = defineProps<{
  entry: LocalFileEntry | RemoteFileEntry | null;
  pane: 'local' | 'remote';
  position: { x: number; y: number };
  editorPreference: TextEditorPreference;
  remoteReady: boolean;
  quickSession: boolean;
  canOpen: boolean;
  canEdit: boolean;
  canMove: boolean;
  canCopyEntry: boolean;
  canPasteEntry: boolean;
  pasteLabel?: string;
  canDownload: boolean;
  canDownloadArchive: boolean;
  canRemoteRelay: boolean;
  canPermissions: boolean;
  canQuickDelete: boolean;
  canCreate: boolean;
  canUpload: boolean;
  canRename: boolean;
  canDelete: boolean;
  selectedCount?: number;
}>();

const emit = defineEmits<{
  close: [];
  action: [action: FileContextMenuAction];
}>();

const menu = ref<HTMLElement | null>(null);
const submenuEl = ref<HTMLElement | null>(null);
const position = ref({ x: props.position.x, y: props.position.y });
const submenu = ref<EditorSubmenu | null>(null);
const submenuPosition = ref({ x: 0, y: 0 });
let submenuOpener: HTMLElement | null = null;

const isDirectory = () => props.entry?.isDirectory === true;
const isFile = () => Boolean(props.entry && !props.entry.isDirectory && !props.entry.isSymlink);

function positionSubmenu(): void {
  const menuElement = menu.value;
  const opener = submenuOpener;
  if (!menuElement || !opener) return;
  const menuRect = menuElement.getBoundingClientRect();
  const openerRect = opener.getBoundingClientRect();
  const submenuRect = submenuEl.value?.getBoundingClientRect();
  const rtl = getComputedStyle(menuElement).direction === 'rtl';
  submenuPosition.value = computeSubmenuPosition({
    menuRect,
    openerRect,
    submenuSize: {
      width: submenuRect?.width || 210,
      height: submenuRect?.height || 112,
    },
    viewport: { width: window.innerWidth, height: window.innerHeight },
    rtl,
  });
}

function clampPosition(): void {
  const element = menu.value;
  if (!element) return;
  const rect = element.getBoundingClientRect();
  position.value = clampMenuPosition(
    props.position,
    { width: rect.width, height: rect.height },
    { width: window.innerWidth, height: window.innerHeight },
  );
  if (submenu.value) positionSubmenu();
}

function closeSubmenu(): void {
  submenu.value = null;
  submenuOpener = null;
}

function openSubmenu(name: EditorSubmenu, opener: EventTarget | null, focusFirst = true): void {
  submenu.value = name;
  submenuOpener = opener instanceof HTMLElement ? opener : null;
  positionSubmenu();
  void nextTick(() => {
    positionSubmenu();
    if (!focusFirst) return;
    const items = submenuEl.value?.querySelectorAll<HTMLElement>(
      '[role="menuitem"]:not(:disabled), [role="menuitemradio"]:not(:disabled)',
    );
    items?.[0]?.focus();
  });
}

function handleMenuMouseOver(event: MouseEvent): void {
  if (!submenu.value) return;
  const target = event.target instanceof HTMLElement
    ? event.target.closest<HTMLElement>('[role="menuitem"]')
    : null;
  if (!target || target.getAttribute('aria-haspopup') === 'menu') return;
  closeSubmenu();
}

function handleMenuScroll(): void {
  if (!submenu.value || !submenuOpener || !menu.value) return;
  const menuRect = menu.value.getBoundingClientRect();
  const openerRect = submenuOpener.getBoundingClientRect();
  if (openerRect.bottom < menuRect.top || openerRect.top > menuRect.bottom) {
    closeSubmenu();
    return;
  }
  positionSubmenu();
}

function run(action: FileContextMenuAction): void {
  emit('action', action);
  emit('close');
}

function handleDocumentPointerDown(event: PointerEvent): void {
  const target = event.target as Node;
  if (menu.value?.contains(target) || submenuEl.value?.contains(target)) return;
  emit('close');
}

function handleKeydown(event: KeyboardEvent): void {
  if (event.key === 'Escape') {
    event.preventDefault();
    if (submenu.value) {
      const opener = submenuOpener;
      closeSubmenu();
      opener?.focus();
    } else {
      emit('close');
    }
    return;
  }
  const active = event.target instanceof Node ? event.target : null;
  const inSubmenu = Boolean(active && submenuEl.value?.contains(active));
  if (event.key === 'ArrowLeft' && inSubmenu) {
    event.preventDefault();
    const opener = submenuOpener;
    closeSubmenu();
    opener?.focus();
    return;
  }
  if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) return;
  const scope = inSubmenu ? submenuEl.value : menu.value;
  const selector = inSubmenu
    ? '[role="menuitem"]:not(:disabled), [role="menuitemradio"]:not(:disabled)'
    : ':scope > [role="menuitem"]:not(:disabled)';
  const items = [...(scope?.querySelectorAll<HTMLButtonElement>(selector) ?? [])];
  if (items.length === 0) return;
  event.preventDefault();
  const current = items.indexOf(document.activeElement as HTMLButtonElement);
  const target = event.key === 'Home'
    ? 0
    : event.key === 'End'
      ? items.length - 1
      : event.key === 'ArrowDown'
        ? (current + 1 + items.length) % items.length
        : (current - 1 + items.length) % items.length;
  items[target]?.focus();
}

watch(
  () => props.position,
  (next) => {
    closeSubmenu();
    position.value = { x: next.x, y: next.y };
    void nextTick(clampPosition);
  },
  { deep: true },
);

onMounted(() => {
  void nextTick(() => {
    clampPosition();
    menu.value?.querySelector<HTMLButtonElement>(
      ':scope > [role="menuitem"]:not(:disabled), :scope > [role="menuitemradio"]:not(:disabled)',
    )?.focus();
  });
  window.addEventListener('pointerdown', handleDocumentPointerDown, true);
  window.addEventListener('resize', clampPosition);
});

onBeforeUnmount(() => {
  window.removeEventListener('pointerdown', handleDocumentPointerDown, true);
  window.removeEventListener('resize', clampPosition);
});
</script>

<template>
  <Teleport to="body">
    <div
      ref="menu"
      class="file-context-menu"
      role="menu"
      :aria-label="t('fileMenu.label')"
      :style="{ left: `${position.x}px`, top: `${position.y}px` }"
      @contextmenu.prevent
      @keydown="handleKeydown"
      @mouseover="handleMenuMouseOver"
      @scroll="handleMenuScroll"
      @pointerdown.stop
    >
      <button type="button" role="menuitem" @click="run('refresh')">
        <RefreshCw :size="13" /><span class="file-context-label">{{ t('fileMenu.refresh') }}</span>
      </button>
      <button type="button" role="menuitem" :disabled="!entry || !canOpen" @click="run('open')">
        <FolderOpen :size="13" /><span class="file-context-label">{{ t('fileMenu.open') }}</span>
      </button>
      <button
        type="button"
        role="menuitem"
        aria-haspopup="menu"
        :aria-expanded="submenu === 'openWith'"
        :disabled="!isFile()"
        @mouseenter="isFile() && openSubmenu('openWith', $event.currentTarget, false)"
        @click="openSubmenu('openWith', $event.currentTarget)"
        @keydown.right.prevent="openSubmenu('openWith', $event.currentTarget)"
      >
        <ExternalLink :size="13" /><span class="file-context-label">{{ t('fileMenu.openWith') }}</span><ChevronRight :size="12" />
      </button>
      <button
        type="button"
        role="menuitem"
        aria-haspopup="menu"
        :aria-expanded="submenu === 'editor'"
        :disabled="!isFile()"
        @mouseenter="isFile() && openSubmenu('editor', $event.currentTarget, false)"
        @click="openSubmenu('editor', $event.currentTarget)"
        @keydown.right.prevent="openSubmenu('editor', $event.currentTarget)"
      >
        <Edit3 :size="13" /><span class="file-context-label">{{ t('fileMenu.chooseEditor') }}</span><ChevronRight :size="12" />
      </button>
      <button type="button" role="menuitem" :disabled="!entry" @click="run('copyPath')">
        <Clipboard :size="13" /><span class="file-context-label">{{ t('fileMenu.copyPath') }}</span>
      </button>
      <button
        v-if="pane === 'local'"
        type="button"
        role="menuitem"
        :disabled="!entry || entry.isSymlink"
        @click="run('copyForUpload')"
      >
        <Upload :size="13" /><span class="file-context-label">{{ t('fileMenu.copyForUpload') }}</span>
      </button>

      <div class="file-context-separator" />
      <button type="button" role="menuitem" :disabled="!canDownload" @click="run('download')">
        <Download :size="13" /><span class="file-context-label">{{ selectedCount && selectedCount > 1 ? t('fileMenu.downloadSelected', { count: selectedCount }) : t('fileMenu.download') }}</span>
      </button>
      <button v-if="pane === 'remote'" type="button" role="menuitem" :disabled="!canDownloadArchive" @click="run('downloadArchive')">
        <Package :size="13" /><span class="file-context-label">{{ selectedCount && selectedCount > 1 ? t('fileMenu.downloadArchiveSelected', { count: selectedCount }) : t('fileMenu.downloadArchive') }}</span>
      </button>
      <button type="button" role="menuitem" :disabled="!canRemoteRelay" @click="run('remoteRelay')">
        <ArrowLeftRight :size="13" /><span class="file-context-label">{{ t('fileMenu.remoteRelay') }}</span>
      </button>
      <button type="button" role="menuitem" :disabled="!canUpload" @click="run('uploadFiles')">
        <Upload :size="13" /><span class="file-context-label">{{ t('fileMenu.uploadFiles') }}</span>
      </button>
      <button type="button" role="menuitem" :disabled="!canUpload" @click="run('uploadFolders')">
        <MoveUpRight :size="13" /><span class="file-context-label">{{ t('fileMenu.uploadFolders') }}</span>
      </button>
      <button type="button" role="menuitem" :disabled="!canUpload" @click="run('pasteUpload')">
        <Clipboard :size="13" /><span class="file-context-label">{{ t('fileMenu.pasteUpload') }}</span>
      </button>

      <div class="file-context-separator" />
      <button
        type="button"
        role="menuitem"
        aria-haspopup="menu"
        :aria-expanded="submenu === 'new'"
        :disabled="!canCreate"
        @mouseenter="canCreate && openSubmenu('new', $event.currentTarget, false)"
        @click="openSubmenu('new', $event.currentTarget)"
        @keydown.right.prevent="openSubmenu('new', $event.currentTarget)"
      >
        <FolderPlus :size="13" /><span class="file-context-label">{{ t('fileMenu.new') }}</span><ChevronRight :size="12" />
      </button>
      <button type="button" role="menuitem" :disabled="!canCopyEntry" @click="run('clipboardCopy')">
        <Copy :size="13" /><span class="file-context-label">{{ t('fileMenu.copyEntry') }}</span>
      </button>
      <button type="button" role="menuitem" :disabled="!canMove" @click="run('clipboardCut')">
        <Scissors :size="13" /><span class="file-context-label">{{ t('fileMenu.cutEntry') }}</span>
      </button>
      <button type="button" role="menuitem" :disabled="!canPasteEntry" @click="run('clipboardPaste')">
        <ClipboardPaste :size="13" /><span class="file-context-label">{{ pasteLabel || t('fileMenu.pasteEntry') }}</span>
      </button>
      <button type="button" role="menuitem" :disabled="!canCopyEntry" @click="run('duplicate')">
        <CopyPlus :size="13" /><span class="file-context-label">{{ t('fileMenu.duplicate') }}</span>
      </button>
      <button type="button" role="menuitem" :disabled="!canMove" @click="run('move')">
        <FolderInput :size="13" /><span class="file-context-label">{{ t('fileMenu.moveTo') }}</span>
      </button>
      <button type="button" role="menuitem" :disabled="!canCopyEntry || (selectedCount !== undefined && selectedCount > 1)" @click="run('copyTo')">
        <Copy :size="13" /><span class="file-context-label">{{ t('fileMenu.copyTo') }}</span>
      </button>
      <div class="file-context-separator" />
      <button type="button" role="menuitem" :disabled="!canRename" @click="run('rename')">
        <Edit3 :size="13" /><span class="file-context-label">{{ t('fileMenu.rename') }}</span>
      </button>
      <button type="button" role="menuitem" class="danger" :disabled="!canDelete" @click="run('delete')">
        <Trash2 :size="13" /><span class="file-context-label">{{ t('fileMenu.delete') }}</span>
      </button>
      <button type="button" role="menuitem" class="danger" :disabled="!canQuickDelete" @click="run('quickDelete')">
        <Trash2 :size="13" /><span class="file-context-label">{{ t('fileMenu.quickDelete') }}</span>
      </button>
      <div class="file-context-separator" />
      <button type="button" role="menuitem" :disabled="!canPermissions" @click="run('permissions')">
        <ShieldCheck :size="13" /><span class="file-context-label">{{ t('fileMenu.permissions') }}</span>
      </button>
      <div v-if="isDirectory()" class="file-context-note">{{ t('fileMenu.folderActions') }}</div>
    </div>

    <div
      v-if="submenu === 'openWith'"
      ref="submenuEl"
      class="file-context-submenu"
      :style="{ left: `${submenuPosition.x}px`, top: `${submenuPosition.y}px` }"
      data-submenu="openWith"
      role="menu"
      @contextmenu.prevent
      @keydown="handleKeydown"
      @pointerdown.stop
    >
      <button type="button" role="menuitem" @click="run('openTextEditor')">
        <FileCode2 :size="13" /><span class="file-context-label">{{ t('fileMenu.internalEditor') }}</span>
      </button>
      <button type="button" role="menuitem" @click="run('openExternalEditor')">
        <ExternalLink :size="13" /><span class="file-context-label">{{ t('fileMenu.externalEditor') }}</span>
      </button>
      <button type="button" role="menuitem" @click="run('openSystem')">
        <Sparkles :size="13" /><span class="file-context-label">{{ t('fileMenu.systemAssociation') }}</span>
      </button>
    </div>

    <div
      v-else-if="submenu === 'editor'"
      ref="submenuEl"
      class="file-context-submenu"
      :style="{ left: `${submenuPosition.x}px`, top: `${submenuPosition.y}px` }"
      data-submenu="editor"
      role="menu"
      @contextmenu.prevent
      @keydown="handleKeydown"
      @pointerdown.stop
    >
      <button type="button" role="menuitemradio" :aria-checked="editorPreference === 'internal'" @click="run('selectInternal')">
        <FileCode2 :size="13" /><span class="file-context-label">{{ t('fileMenu.internalEditor') }}</span>
        <Check v-if="editorPreference === 'internal'" class="menu-check-icon" :size="12" />
      </button>
      <button type="button" role="menuitemradio" :aria-checked="editorPreference === 'external'" @click="run('selectExternal')">
        <ExternalLink :size="13" /><span class="file-context-label">{{ t('fileMenu.externalEditor') }}</span>
        <Check v-if="editorPreference === 'external'" class="menu-check-icon" :size="12" />
      </button>
      <div class="file-context-separator" />
      <button type="button" role="menuitem" @click="run('configureExternal')">
        <Edit3 :size="13" /><span class="file-context-label">{{ t('fileMenu.configureExternal') }}</span>
      </button>
    </div>

    <div
      v-else-if="submenu === 'new'"
      ref="submenuEl"
      class="file-context-submenu"
      :style="{ left: `${submenuPosition.x}px`, top: `${submenuPosition.y}px` }"
      data-submenu="new"
      role="menu"
      @contextmenu.prevent
      @keydown="handleKeydown"
      @pointerdown.stop
    >
      <button type="button" role="menuitem" @click="run('createFolder')">
        <FolderPlus :size="13" /><span class="file-context-label">{{ t('fileMenu.newFolder') }}</span>
      </button>
      <button type="button" role="menuitem" @click="run('createFile')">
        <FilePlus2 :size="13" /><span class="file-context-label">{{ t('fileMenu.newFile') }}</span>
      </button>
    </div>
  </Teleport>
</template>
