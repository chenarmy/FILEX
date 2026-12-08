<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { Terminal as XTerm } from '@xterm/xterm';
import { FitAddon } from '@xterm/addon-fit';
import { SearchAddon } from '@xterm/addon-search';
import { ArrowDown, ArrowUp, Bot, CheckSquare, ClipboardPaste, Copy, Search, Trash2, X } from 'lucide-vue-next';
import '@xterm/xterm/css/xterm.css';
import {
  getTerminalCompatibilityOptions,
  pulseTerminalFontMetrics,
  registerTerminalBufferRenderRecovery,
  registerTerminalForegroundAdapter,
  registerTerminalSelectionRenderer,
} from '@/domain/terminalAdapters';
import { getTerminalLogColorPalette, TerminalLogColorizer } from '@/domain/terminalLogColorizer';
import { resolveTerminalPalette, resolveTerminalThemeAppearance } from '@/domain/terminalThemes';
import {
  clampTerminalMenuPosition,
  classifyTerminalClipboardShortcut,
  isCellInsideSelection,
  isPointerClickWithinThreshold,
  resolveTerminalFontFamily,
} from '@/domain/terminalInteractions';
import { createTerminalCwdTracker } from '@/domain/terminalCwd';
import { createTerminalCommandTracker } from '@/domain/terminalCommandTracker';
import { hasCapability, isLocalSession } from '@/domain/sessionCapabilities';
import TerminalQuickOpsBar from '@/components/terminal/TerminalQuickOpsBar.vue';
import { formatRemainingTtl, usePrivilegeStore } from '@/stores/privilege';
import { useSessionsStore } from '@/stores/sessions';
import { useSettingsStore } from '@/stores/settings';
import { useUiStore } from '@/stores/ui';
import { t } from '@/i18n';
import { TEXT_ENCODING_LABELS } from '@/domain/encodings';

const props = withDefaults(defineProps<{
  sessionId: string | null;
  visible?: boolean;
  focused: boolean;
  searchOpen: boolean;
  focusSearchToken: number;
  canClose: boolean;
}>(), {
  visible: true,
});

const emit = defineEmits<{
  focus: [];
  'search-open': [];
  'search-close': [];
  close: [];
}>();

const sessions = useSessionsStore();
const privilege = usePrivilegeStore();
const settings = useSettingsStore();
const ui = useUiStore();
const session = computed(() => sessions.summaries.find((item) => item.id === props.sessionId) ?? null);
const localSession = computed(() => isLocalSession(session.value));
const localMetadata = computed(() => sessions.localMetadataForSession(session.value?.id));
const profile = computed(() => sessions.profileForSession(session.value));
const elevatedLease = computed(() => (session.value && !localSession.value ? privilege.getLease(session.value.id) : null));
const elevatedRemaining = computed(() => (elevatedLease.value
  ? formatRemainingTtl(privilege.remainingSeconds(elevatedLease.value.sessionId))
  : ''));

async function revokeElevation(): Promise<void> {
  if (!elevatedLease.value) return;
  if (await privilege.revoke(elevatedLease.value.sessionId)) {
    ui.notify(t('elevated.revokedNotice'));
  }
}
const sessionName = computed(() => {
  if (localSession.value) return localMetadata.value?.shellLabel ?? t('localTerminal.defaultTitle');
  return profile.value?.name ?? t('terminal.noSession');
});
const terminalHost = ref<HTMLElement | null>(null);
const terminalSurface = ref<HTMLElement | null>(null);
const terminalMenu = ref<HTMLElement | null>(null);
const searchInput = ref<HTMLInputElement | null>(null);
const searchQuery = ref('');
const matchCount = ref(0);
const currentMatch = ref<number | null>(null);
const selectionAvailable = ref(false);
const selectedChars = ref(0);
const columns = ref(120);
const rows = ref(32);
const activeFontFamily = ref(settings.value.terminalFontFamily);
const clickedCell = ref<{
  col: number;
  row: number;
  left: number;
  top: number;
  width: number;
  height: number;
} | null>(null);
const reticleVisible = ref(false);
const contextMenu = ref<{
  x: number;
  y: number;
  selection: string;
  includeClear: boolean;
} | null>(null);
const systemColorScheme = ref<'dark' | 'light'>(
  window.matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark',
);
const terminalAppearance = computed(() => resolveTerminalThemeAppearance(
  settings.value.terminalTheme,
  settings.value.theme,
  systemColorScheme.value,
));
const minimumContrastRatio = computed(() => (terminalAppearance.value === 'light' ? 4.5 : 4.5));
const connected = computed(() => session.value?.state === 'connected');
const remoteOpsConnected = computed(() => connected.value && hasCapability(session.value, 'host_monitoring'));
const terminalPalette = computed(() => {
  return resolveTerminalPalette(
    settings.value.terminalTheme,
    settings.value.theme,
    systemColorScheme.value,
  );
});
const terminalEncodingLabel = computed(() => TEXT_ENCODING_LABELS[settings.value.terminalEncoding]);
const environmentTone = computed<'production' | 'staging' | 'development' | 'local'>(() => {
  if (localSession.value) return 'local';
  return profile.value?.environment ?? 'local';
});
const environmentLabel = computed(() => {
  if (localSession.value) return t('localTerminal.badge');
  const env = profile.value?.environment;
  if (env === 'production') return t('profile.production');
  if (env === 'staging') return t('profile.staging');
  if (env === 'development') return t('profile.development');
  return t('localTerminal.badge');
});
const sessionStateLabel = computed(() => {
  switch (session.value?.state) {
    case 'connected': return t('terminal.stateConnected');
    case 'resolving':
    case 'connecting': return t('terminal.stateConnecting');
    case 'verifying_host': return t('terminal.stateVerifyingHost');
    case 'trust_required': return t('terminal.stateTrustRequired');
    case 'ready_to_authenticate':
    case 'authenticating': return t('terminal.stateAuthenticating');
    case 'reconnecting': return t('terminal.stateReconnecting');
    case 'disconnecting': return t('terminal.stateDisconnecting');
    case 'disconnected': return t('terminal.stateDisconnected');
    case 'failed': return t('terminal.stateFailed');
    case 'idle': return t('terminal.stateIdle');
    default: return t('terminal.noSession');
  }
});

let terminal: XTerm | null = null;
let fitAddon: FitAddon | null = null;
let searchAddon: SearchAddon | null = null;
let resizeObserver: ResizeObserver | null = null;
let resizeTimer: number | null = null;
let searchRefreshTimer: number | null = null;
let pasteHandler: ((event: ClipboardEvent) => void) | null = null;
let copyHandler: ((event: ClipboardEvent) => void) | null = null;
let lastShortcutCopyAt = 0;
let pointerDownHandler: ((event: PointerEvent) => void) | null = null;
let pointerUpHandler: ((event: PointerEvent) => void) | null = null;
let contextMenuHandler: ((event: MouseEvent) => void) | null = null;
let disposeSelectionListener: (() => void) | null = null;
let disposeSearchResults: (() => void) | null = null;
let disposeOscCwd: { dispose(): void } | null = null;
let disposeResizeListener: (() => void) | null = null;
let disposeSelectionRenderer: { dispose(): void } | null = null;
let disposeForegroundAdapter: { dispose(): void } | null = null;
let disposeBufferRecovery: { dispose(): void } | null = null;
let logColorizer: TerminalLogColorizer | null = null;
let systemThemeMedia: MediaQueryList | null = null;
let reticleTimer: number | null = null;
let outputOffset = 0;
let outputDecoder = new TextDecoder(settings.value.terminalEncoding);
let lastResizeSignature: string | null = null;
let fontFallbackNotified = false;
let pendingFontRefit = false;
const terminalCwdTracker = createTerminalCwdTracker();
const terminalCommandTracker = createTerminalCommandTracker();
let bannerStage: 'none' | 'connecting' | 'connected' = 'none';

const searchOptions = {
  caseSensitive: false,
  regex: false,
  wholeWord: false,
  decorations: {
    matchBackground: '#234a7b',
    matchBorder: '#3b82f6',
    matchOverviewRuler: '#60a5fa',
    activeMatchBackground: '#8a6115',
    activeMatchBorder: '#f59e0b',
    activeMatchColorOverviewRuler: '#fbbf24',
  },
};

const searchPosition = computed(() => {
  if (matchCount.value === 0) return '';
  return (currentMatch.value === null ? '—' : String(currentMatch.value)) + ' / ' + String(matchCount.value);
});

function refreshMatch(term: string, direction: 'next' | 'previous', incremental = false): void {
  if (!searchAddon || !term.trim()) {
    searchAddon?.clearDecorations();
    matchCount.value = 0;
    currentMatch.value = null;
    return;
  }
  const found = direction === 'next'
    ? searchAddon.findNext(term, { ...searchOptions, incremental })
    : searchAddon.findPrevious(term, searchOptions);
  if (!found) {
    matchCount.value = 0;
    currentMatch.value = null;
  }
}

function handleSearchInput(): void {
  const term = searchQuery.value.slice(0, 256);
  if (term !== searchQuery.value) searchQuery.value = term;
  if (!term.trim()) {
    searchAddon?.clearDecorations();
    terminal?.clearSelection();
    matchCount.value = 0;
    currentMatch.value = null;
    return;
  }
  refreshMatch(term, 'next', true);
}

function searchNext(): void {
  refreshMatch(searchQuery.value, 'next');
}

function searchPrevious(): void {
  refreshMatch(searchQuery.value, 'previous');
}

function clearSearch(): void {
  searchQuery.value = '';
  matchCount.value = 0;
  currentMatch.value = null;
  selectionAvailable.value = false;
  searchAddon?.clearDecorations();
  terminal?.clearSelection();
}

function closeSearch(): void {
  clearSearch();
  emit('search-close');
  terminal?.focus();
}

function handleSearchKeydown(event: KeyboardEvent): void {
  if (event.key === 'Enter') {
    event.preventDefault();
    if (event.shiftKey) searchPrevious();
    else searchNext();
  } else if (event.key === 'Escape') {
    event.preventDefault();
    closeSearch();
  }
}

function openSearch(): void {
  emit('search-open');
}

function attachSelectionToAssistant(): void {
  const selection = terminal?.getSelection().trim();
  if (!selection || !session.value) return;
  ui.attachTerminalSelection(session.value.host, selection);
}

async function confirmTerminalInput(text: string): Promise<boolean> {
  if (!settings.value.pasteProtection || !text.includes('\n')) return true;
  return ui.confirm({
    title: t('terminal.pasteTitle'),
    message: t('terminal.pasteConfirm').replace('{lines}', String(text.split(/\r?\n/).length)),
    confirmLabel: t('terminal.paste'),
    danger: false,
  });
}

async function copyText(text: string): Promise<boolean> {
  try {
    if (!navigator.clipboard?.writeText) throw new Error('Clipboard unavailable');
    await navigator.clipboard.writeText(text);
    ui.notify(t('terminal.copied'));
    return true;
  } catch {
    ui.notify(t('terminal.copyFailed'));
    return false;
  }
}

function closeContextMenu(): void {
  contextMenu.value = null;
}

function openContextMenuAt(event: MouseEvent | PointerEvent, includeClear: boolean): void {
  const surface = terminalSurface.value;
  if (!surface) return;
  const selection = terminal?.getSelection().trim() ?? '';
  if (!selection && !includeClear) {
    closeContextMenu();
    return;
  }
  const rect = surface.getBoundingClientRect();
  const position = clampTerminalMenuPosition(
    { x: event.clientX, y: event.clientY },
    { left: rect.left, top: rect.top, width: rect.width, height: rect.height },
    { width: 196, height: includeClear ? 142 : 108 },
  );
  contextMenu.value = { ...position, selection, includeClear };
  void nextTick(() => {
    const menuRect = terminalMenu.value?.getBoundingClientRect();
    if (!menuRect || !contextMenu.value) return;
    const refined = clampTerminalMenuPosition(
      { x: event.clientX, y: event.clientY },
      { left: rect.left, top: rect.top, width: rect.width, height: rect.height },
      { width: menuRect.width, height: menuRect.height },
    );
    contextMenu.value = { ...contextMenu.value, ...refined };
    if (includeClear) terminalMenu.value?.querySelector<HTMLButtonElement>('button')?.focus();
  });
}

async function copySelection(): Promise<void> {
  const selection = contextMenu.value?.selection ?? '';
  if (!selection) return;
  await copyText(selection);
  closeContextMenu();
  terminal?.focus();
}

async function copyAndInputSelection(): Promise<void> {
  const selection = contextMenu.value?.selection ?? '';
  if (!selection) return;
  await copyText(selection);
  if (await confirmTerminalInput(selection)) terminal?.paste(selection);
  closeContextMenu();
  terminal?.focus();
}

function searchSelection(): void {
  const selection = contextMenu.value?.selection.trim() ?? '';
  if (!selection) return;
  searchQuery.value = selection.slice(0, 256);
  closeContextMenu();
  emit('search-open');
  void nextTick(() => refreshMatch(searchQuery.value, 'next', true));
}

function readRecentTerminalOutput(maxLines = 80): string {
  if (!terminal) return '';
  const buffer = terminal.buffer.active;
  const end = buffer.length;
  const start = Math.max(0, end - maxLines);
  const lines: string[] = [];
  for (let index = start; index < end; index += 1) {
    const line = buffer.getLine(index);
    if (line) lines.push(line.translateToString(true));
  }
  while (lines.length > 0 && !lines[lines.length - 1]?.trim()) {
    lines.pop();
  }
  return lines.join('\n').trim();
}

function askAssistantFromTerminal(): void {
  const text = contextMenu.value?.selection.trim() || readRecentTerminalOutput(80);
  closeContextMenu();
  if (!text) {
    ui.notify(t('terminal.askAssistantEmpty'));
    return;
  }
  const hostLabel = session.value
    ? `${session.value.username}@${session.value.host}:${session.value.port}`
    : (profile.value?.host ?? 'terminal');
  ui.attachTerminalSelection(hostLabel, text);
}

async function pasteFromClipboard(): Promise<void> {
  closeContextMenu();
  if (!terminal) return;
  let text = '';
  try {
    if (!navigator.clipboard?.readText) throw new Error('Clipboard read unavailable');
    text = await navigator.clipboard.readText();
  } catch {
    ui.notify(t('terminal.pasteUnavailable'));
    terminal.focus();
    return;
  }
  if (!text) {
    ui.notify(t('terminal.pasteUnavailable'));
    terminal.focus();
    return;
  }
  if (await confirmTerminalInput(text)) {
    terminal.paste(text);
  }
  terminal.focus();
}

function selectAllTerminal(): void {
  terminal?.selectAll();
  const selection = terminal?.getSelection() ?? '';
  selectionAvailable.value = Boolean(selection.trim());
  selectedChars.value = selection.length;
  closeContextMenu();
  terminal?.focus();
}

function clearTerminalDisplay(): void {
  pendingLeftClickCopy = null;
  terminal?.clear();
  terminal?.clearSelection();
  selectionAvailable.value = false;
  selectedChars.value = 0;
  closeContextMenu();
  terminal?.focus();
}

function updateClickedCellFromEvent(event: MouseEvent | PointerEvent, showReticle = true): void {
  const surface = terminalSurface.value;
  const screen = terminalHost.value?.querySelector<HTMLElement>('.xterm-screen');
  if (!surface || !screen || columns.value <= 0 || rows.value <= 0) return;
  const surfaceRect = surface.getBoundingClientRect();
  const screenRect = screen.getBoundingClientRect();
  if (screenRect.width <= 0 || screenRect.height <= 0) return;
  const cellWidth = screenRect.width / columns.value;
  const cellHeight = screenRect.height / rows.value;
  const relX = event.clientX - screenRect.left;
  const relY = event.clientY - screenRect.top;
  if (relX < 0 || relY < 0 || relX > screenRect.width || relY > screenRect.height) return;
  const colIndex = Math.max(0, Math.min(columns.value - 1, Math.floor(relX / cellWidth)));
  const rowIndex = Math.max(0, Math.min(rows.value - 1, Math.floor(relY / cellHeight)));
  clickedCell.value = {
    col: colIndex + 1,
    row: rowIndex + 1,
    left: screenRect.left - surfaceRect.left + colIndex * cellWidth,
    top: screenRect.top - surfaceRect.top + rowIndex * cellHeight,
    width: Math.max(4, cellWidth),
    height: Math.max(10, cellHeight),
  };
  if (reticleTimer !== null) {
    window.clearTimeout(reticleTimer);
    reticleTimer = null;
  }
  if (!showReticle) {
    reticleVisible.value = false;
    return;
  }
  reticleVisible.value = true;
  reticleTimer = window.setTimeout(() => {
    reticleVisible.value = false;
    reticleTimer = null;
  }, 1600);
}

let pendingLeftClickCopy: {
  text: string;
  clientX: number;
  clientY: number;
} | null = null;

function resolveBufferCellFromEvent(event: MouseEvent | PointerEvent): { col: number; row: number } | null {
  const screen = terminalHost.value?.querySelector<HTMLElement>('.xterm-screen');
  if (!terminal || !screen || columns.value <= 0 || rows.value <= 0) return null;
  const screenRect = screen.getBoundingClientRect();
  if (screenRect.width <= 0 || screenRect.height <= 0) return null;
  const relX = event.clientX - screenRect.left;
  const relY = event.clientY - screenRect.top;
  if (relX < 0 || relY < 0 || relX >= screenRect.width || relY >= screenRect.height) return null;
  const cellWidth = screenRect.width / columns.value;
  const cellHeight = screenRect.height / rows.value;
  const col = Math.max(0, Math.min(columns.value - 1, Math.floor(relX / cellWidth)));
  const viewportRow = Math.max(0, Math.min(rows.value - 1, Math.floor(relY / cellHeight)));
  return {
    col,
    row: terminal.buffer.active.viewportY + viewportRow,
  };
}

function handleTerminalPointerDown(event: PointerEvent): void {
  pendingLeftClickCopy = null;
  if (event.button !== 0) return;
  if (
    !contextMenu.value
    && !event.shiftKey
    && !event.ctrlKey
    && !event.altKey
    && !event.metaKey
    && terminal?.hasSelection()
  ) {
    const selectedText = terminal.getSelection();
    const cell = resolveBufferCellFromEvent(event);
    if (selectedText && cell && isCellInsideSelection(cell, terminal.getSelectionPosition(), terminal.cols)) {
      pendingLeftClickCopy = {
        text: selectedText,
        clientX: event.clientX,
        clientY: event.clientY,
      };
    }
  }
  reticleVisible.value = false;
  updateClickedCellFromEvent(event, false);
}

function handleTerminalPointerUp(event: PointerEvent): void {
  if (event.button !== 0) return;
  const pending = pendingLeftClickCopy;
  pendingLeftClickCopy = null;
  const shouldCopyOnClear = pending !== null
    && isPointerClickWithinThreshold(pending, event);
  window.setTimeout(() => {
    const hasSelection = Boolean(terminal?.hasSelection());
    if (shouldCopyOnClear && !hasSelection && pending) {
      void copyText(pending.text);
    }
    updateClickedCellFromEvent(event, !hasSelection);
  }, 0);
}

function handleTerminalContextMenu(event: MouseEvent): void {
  event.preventDefault();
  openContextMenuAt(event, true);
}

function handleDocumentPointerDown(event: PointerEvent): void {
  if (!contextMenu.value || terminalMenu.value?.contains(event.target as Node)) return;
  closeContextMenu();
}

function handleWindowKeydown(event: KeyboardEvent): void {
  if (event.key === 'Escape' && contextMenu.value) {
    event.preventDefault();
    closeContextMenu();
    terminal?.focus();
  }
}

function handleContextMenuKeydown(event: KeyboardEvent): void {
  if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) return;
  const buttons = [...(terminalMenu.value?.querySelectorAll<HTMLButtonElement>('button') ?? [])];
  if (buttons.length === 0) return;
  event.preventDefault();
  const current = buttons.indexOf(document.activeElement as HTMLButtonElement);
  const target = event.key === 'Home'
    ? 0
    : event.key === 'End'
      ? buttons.length - 1
      : event.key === 'ArrowDown'
        ? (current + 1 + buttons.length) % buttons.length
        : (current - 1 + buttons.length) % buttons.length;
  buttons[target]?.focus();
}

function replaySession(): void {
  if (!terminal) return;
  terminal.reset();
  bannerStage = 'none';
  outputOffset = 0;
  outputDecoder = new TextDecoder(settings.value.terminalEncoding);
  clearSearch();
  const sessionId = props.sessionId;
  if (!sessionId) {
    terminal.writeln(t('terminal.prompt'));
    return;
  }
  const chunks = sessions.outputBuffers[sessionId] ?? [];
  const outputStart = sessions.outputBufferStarts[sessionId] ?? 0;
  const state = session.value?.state;
  if (
    chunks.length === 0
    && state
    && !['connected', 'disconnected', 'failed', 'closed'].includes(state)
  ) {
    terminal.writeln(t('terminal.connectingHost'));
    bannerStage = 'connecting';
  }
  for (const chunk of chunks) writeDecodedOutput(chunk);
  outputOffset = outputStart + chunks.length;
}

function writeDecodedOutput(chunk: Uint8Array): void {
  const text = outputDecoder.decode(chunk, { stream: true });
  if (text) terminal?.write(text);
}

function readActiveTerminalLine(): string | null {
  if (!terminal) return null;
  const buffer = terminal.buffer.active;
  let row = buffer.baseY + buffer.cursorY;
  let startRow = row;
  while (startRow > 0 && buffer.getLine(startRow)?.isWrapped) {
    startRow -= 1;
  }
  let combined = '';
  for (let index = startRow; index <= row; index += 1) {
    const line = buffer.getLine(index);
    if (!line) break;
    combined += line.translateToString(true);
  }
  row += 1;
  while (buffer.getLine(row)?.isWrapped) {
    const line = buffer.getLine(row);
    if (!line) break;
    combined += line.translateToString(true);
    row += 1;
  }
  return combined || null;
}

function trackTerminalInput(data: string): void {
  const sessionId = props.sessionId;
  if (!sessionId) return;
  const isAlternateScreen = terminal?.buffer.active.type === 'alternate';
  const submittedCommands = terminalCommandTracker.feed(data, {
    isAlternateScreen,
    readPromptLine: readActiveTerminalLine,
  });
  for (const command of submittedCommands) {
    void sessions.recordCommandHistory(command, sessionId);
  }
  const resolved = terminalCwdTracker.feed(
    data,
    sessions.sessionCwd(sessionId),
    readActiveTerminalLine,
  );
  if (resolved) sessions.setSessionCwd(sessionId, resolved);
}

function scheduleSearchRefresh(): void {
  if (!props.searchOpen || !searchQuery.value.trim()) return;
  if (searchRefreshTimer !== null) window.clearTimeout(searchRefreshTimer);
  searchRefreshTimer = window.setTimeout(() => {
    searchRefreshTimer = null;
    refreshMatch(searchQuery.value, 'next', true);
  }, 250);
}

function appendSessionOutput(): void {
  const sessionId = props.sessionId;
  if (!terminal || !sessionId) return;
  const chunks = sessions.outputBuffers[sessionId] ?? [];
  const outputStart = sessions.outputBufferStarts[sessionId] ?? 0;
  const start = Math.max(0, outputOffset - outputStart);
  const pending = chunks.slice(start);
  outputOffset = outputStart + chunks.length;
  if (pending.length === 0) return;
  pending.forEach(writeDecodedOutput);
  scheduleSearchRefresh();
}

function fitTerminal(): void {
  if (!terminal || !fitAddon || !terminalHost.value) return;
  if (terminalHost.value.clientWidth < 2 || terminalHost.value.clientHeight < 2) return;
  try {
    fitAddon.fit();
  } catch {
    return;
  }
  columns.value = terminal.cols;
  rows.value = terminal.rows;
  schedulePtyResize();
}

function schedulePtyResize(force = false): void {
  if (!terminal) return;
  if (resizeTimer !== null) window.clearTimeout(resizeTimer);
  const sessionId = props.sessionId;
  const fittedColumns = terminal.cols;
  const fittedRows = terminal.rows;
  const signature = sessionId ? `${sessionId}:${fittedColumns}:${fittedRows}` : null;
  if (!force && signature === lastResizeSignature) return;
  resizeTimer = window.setTimeout(() => {
    resizeTimer = null;
    if (sessionId && props.sessionId === sessionId) {
      lastResizeSignature = signature;
      void sessions.resizeSession(sessionId, fittedColumns, fittedRows);
    }
  }, 80);
}

function refitTerminalAfterLayout(forceResize = false): void {
  void nextTick(() => window.requestAnimationFrame(() => window.requestAnimationFrame(() => {
    fitTerminal();
    if (forceResize) schedulePtyResize(true);
  })));
}

function applyTerminalFont(notifyFallback = false): void {
  if (!terminal) return;
  const resolution = resolveTerminalFontFamily(
    settings.value.terminalFontFamily,
    settings.value.terminalFontSize,
  );
  activeFontFamily.value = resolution.fontFamily;
  terminal.options.fontSize = settings.value.terminalFontSize;
  if (resolution.fellBack && notifyFallback && !fontFallbackNotified) {
    fontFallbackNotified = true;
    ui.notify(t('terminal.fontFallback'));
  }
  if (!resolution.fellBack) fontFallbackNotified = false;
  if (!props.visible || !terminalHost.value || terminalHost.value.clientWidth < 2) {
    pendingFontRefit = true;
    return;
  }
  pendingFontRefit = false;
  pulseTerminalFontMetrics(terminal, resolution.fontFamily);
  refitTerminalAfterLayout(lastResizeSignature === null);
}

function handleFontsLoaded(): void {
  applyTerminalFont(false);
}

async function reconnect(): Promise<void> {
  if (!session.value) return;
  emit('focus');
  await sessions.reconnectSession(session.value.id);
}

onMounted(async () => {
  systemThemeMedia = window.matchMedia('(prefers-color-scheme: light)');
  systemColorScheme.value = systemThemeMedia.matches ? 'light' : 'dark';
  systemThemeMedia.addEventListener('change', handleSystemThemeChange);
  const initialFont = resolveTerminalFontFamily(
    settings.value.terminalFontFamily,
    settings.value.terminalFontSize,
  );
  activeFontFamily.value = initialFont.fontFamily;
  terminal = new XTerm({
    ...getTerminalCompatibilityOptions(),
    allowProposedApi: true,
    cursorBlink: true,
    cursorStyle: 'block',
    cursorWidth: 2,
    cursorInactiveStyle: 'outline',
    minimumContrastRatio: minimumContrastRatio.value,
    screenReaderMode: true,
    convertEol: false,
    fontFamily: initialFont.fontFamily,
    fontSize: settings.value.terminalFontSize,
    scrollback: settings.value.terminalScrollback,
    theme: terminalPalette.value,
  });
  fitAddon = new FitAddon();
  searchAddon = new SearchAddon({ highlightLimit: 1000 });
  terminal.loadAddon(fitAddon);
  terminal.loadAddon(searchAddon);
  logColorizer = new TerminalLogColorizer(terminal, getTerminalLogColorPalette(terminalPalette.value));
  const resizeListener = terminal.onResize(({ cols, rows: nextRows }) => {
    columns.value = cols;
    rows.value = nextRows;
    schedulePtyResize();
  });
  disposeResizeListener = () => resizeListener.dispose();
  const selectionListener = terminal.onSelectionChange(() => {
    const selection = terminal?.getSelection() ?? '';
    selectionAvailable.value = Boolean(selection.trim());
    selectedChars.value = selection.length;
  });
  disposeSelectionListener = () => selectionListener.dispose();
  const searchResultsListener = searchAddon.onDidChangeResults((result) => {
    matchCount.value = result.resultCount;
    currentMatch.value = result.resultIndex >= 0 ? result.resultIndex + 1 : null;
  });
  disposeSearchResults = () => searchResultsListener.dispose();
  // OSC 7 (`file://host/path`) shell integration: track the working directory so
  // the file browser can follow the terminal. The payload stays in the pane.
  disposeOscCwd = terminal.parser.registerOscHandler(7, (data) => {
    const activeSessionId = props.sessionId;
    if (!activeSessionId) return false;
    const match = /^file:\/\/[^/]*(\/.*)$/.exec(data);
    const path = match?.[1];
    if (!path) return false;
    try {
      sessions.setSessionCwd(activeSessionId, decodeURIComponent(path));
    } catch {
      // Malformed percent-encoding: ignore the report entirely.
    }
    return true;
  });

  await nextTick();
  if (terminalHost.value) terminal.open(terminalHost.value);
  disposeBufferRecovery = registerTerminalBufferRenderRecovery(terminal);
  disposeForegroundAdapter = registerTerminalForegroundAdapter(terminal);
  disposeSelectionRenderer = registerTerminalSelectionRenderer(terminal);
  document.fonts?.addEventListener('loadingdone', handleFontsLoaded);
  const encoder = new TextEncoder();
  terminal.onData((data) => {
    trackTerminalInput(data);
    if (props.sessionId) void sessions.writeToSession(props.sessionId, encoder.encode(data));
  });
  pasteHandler = (event: ClipboardEvent) => {
    const text = event.clipboardData?.getData('text') ?? '';
    if (!settings.value.pasteProtection || !text.includes('\n') || !terminal) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    void confirmTerminalInput(text).then((accepted) => {
      if (accepted) terminal?.paste(text);
    });
  };
  copyHandler = (event: ClipboardEvent) => {
    if (Date.now() - lastShortcutCopyAt < 250) {
      event.preventDefault();
      event.stopImmediatePropagation();
    }
  };
  terminal.attachCustomKeyEventHandler((event) => {
    const action = classifyTerminalClipboardShortcut(event, Boolean(terminal?.hasSelection()));
    if (!action) return true;
    event.preventDefault();
    event.stopPropagation();
    if (event.repeat) return false;
    if (action === 'copy') {
      const selected = terminal?.getSelection() ?? '';
      if (selected) {
        lastShortcutCopyAt = Date.now();
        void copyText(selected);
      }
      return false;
    }
    if (action === 'paste') {
      void pasteFromClipboard();
      return false;
    }
    const selected = terminal?.getSelection() ?? '';
    if (selected) {
      lastShortcutCopyAt = Date.now();
      void copyText(selected);
    }
    terminal?.clearSelection();
    return false;
  });
  terminal.element?.addEventListener('copy', copyHandler, true);
  terminal.element?.addEventListener('paste', pasteHandler, true);
  pointerDownHandler = handleTerminalPointerDown;
  pointerUpHandler = handleTerminalPointerUp;
  contextMenuHandler = handleTerminalContextMenu;
  terminal.element?.addEventListener('pointerdown', pointerDownHandler, true);
  terminal.element?.addEventListener('pointerup', pointerUpHandler);
  terminal.element?.addEventListener('contextmenu', contextMenuHandler);
  document.addEventListener('pointerdown', handleDocumentPointerDown, true);
  window.addEventListener('keydown', handleWindowKeydown);
  resizeObserver = new ResizeObserver(fitTerminal);
  if (terminalHost.value) resizeObserver.observe(terminalHost.value);
  replaySession();
  if (props.visible) {
    fitTerminal();
    if (props.focused) terminal.focus();
  }
  void document.fonts?.ready.then(() => applyTerminalFont(true));
});

watch(
  () => props.sessionId,
  (nextSessionId, prevSessionId) => {
    if (nextSessionId === prevSessionId) return;
    terminalCwdTracker.reset();
    terminalCommandTracker.reset();
    if (resizeTimer !== null) {
      window.clearTimeout(resizeTimer);
      resizeTimer = null;
    }
    lastResizeSignature = null;
    pendingLeftClickCopy = null;
    closeContextMenu();
    replaySession();
    refitTerminalAfterLayout(true);
  },
);

watch(
  () => props.visible,
  (visible, wasVisible) => {
    if (!visible) {
      closeContextMenu();
      return;
    }
    if (wasVisible !== false) return;
    void nextTick(() => window.requestAnimationFrame(() => {
      if (!props.visible) return;
      if (terminal) {
        terminal.refresh(0, Math.max(0, terminal.rows - 1));
      }
      if (pendingFontRefit) applyTerminalFont(false);
      else fitTerminal();
      if (props.focused && !props.searchOpen) terminal?.focus();
    }));
  },
);

watch(
  () => [props.visible, props.focused] as const,
  ([visible, focused]) => {
    if (visible && focused && !props.searchOpen) void nextTick(() => terminal?.focus());
  },
);

watch(
  () => sessions.outputRevision,
  () => appendSessionOutput(),
);

watch(
  () => settings.value.terminalEncoding,
  () => replaySession(),
);

watch([terminalPalette, minimumContrastRatio], ([palette, ratio]) => {
  if (!terminal) return;
  terminal.options.theme = palette;
  terminal.options.minimumContrastRatio = ratio;
  logColorizer?.setPalette(getTerminalLogColorPalette(palette));
});

watch(
  () => session.value?.state,
  (state) => {
    if (
      state
      && !['connected', 'disconnected', 'failed', 'closed'].includes(state)
      && bannerStage === 'none'
    ) {
      terminal?.writeln(t('terminal.connectingHost'));
      bannerStage = 'connecting';
    } else if (state === 'connected') {
      if (bannerStage === 'connecting') {
        terminal?.writeln(t('terminal.connectedHost'));
        bannerStage = 'connected';
      }
      lastResizeSignature = null;
      refitTerminalAfterLayout(true);
    } else if (state === 'connecting' || state === 'disconnected' || state === 'failed') {
      appendSessionOutput();
      const trailingText = outputDecoder.decode();
      if (trailingText) terminal?.write(trailingText);
    }
  },
);

watch(
  () => [settings.value.terminalFontFamily, settings.value.terminalFontSize, settings.value.terminalScrollback] as const,
  ([fontFamily, fontSize, scrollback]) => {
    if (!terminal) return;
    void fontFamily;
    void fontSize;
    terminal.options.scrollback = scrollback;
    applyTerminalFont(true);
  },
);

watch(
  () => props.searchOpen,
  (open) => {
    if (open) {
      void nextTick(() => {
        searchInput.value?.focus();
        searchInput.value?.select();
      });
    } else {
      clearSearch();
    }
  },
);

watch(
  () => props.focusSearchToken,
  () => {
    if (props.searchOpen) {
      void nextTick(() => {
        searchInput.value?.focus();
        searchInput.value?.select();
      });
    }
  },
);

onBeforeUnmount(() => {
  if (resizeTimer !== null) window.clearTimeout(resizeTimer);
  if (searchRefreshTimer !== null) window.clearTimeout(searchRefreshTimer);
  if (reticleTimer !== null) window.clearTimeout(reticleTimer);
  systemThemeMedia?.removeEventListener('change', handleSystemThemeChange);
  resizeObserver?.disconnect();
  if (copyHandler) terminal?.element?.removeEventListener('copy', copyHandler, true);
  if (pasteHandler) terminal?.element?.removeEventListener('paste', pasteHandler, true);
  if (pointerDownHandler) terminal?.element?.removeEventListener('pointerdown', pointerDownHandler, true);
  if (pointerUpHandler) terminal?.element?.removeEventListener('pointerup', pointerUpHandler);
  if (contextMenuHandler) terminal?.element?.removeEventListener('contextmenu', contextMenuHandler);
  document.removeEventListener('pointerdown', handleDocumentPointerDown, true);
  window.removeEventListener('keydown', handleWindowKeydown);
  document.fonts?.removeEventListener('loadingdone', handleFontsLoaded);
  disposeSelectionListener?.();
  disposeSearchResults?.();
  disposeResizeListener?.();
  disposeOscCwd?.dispose();
  disposeSelectionRenderer?.dispose();
  disposeForegroundAdapter?.dispose();
  disposeBufferRecovery?.dispose();
  logColorizer?.dispose();
  searchAddon?.dispose();
  terminal?.dispose();
});

function handleSystemThemeChange(event: MediaQueryListEvent): void {
  systemColorScheme.value = event.matches ? 'light' : 'dark';
}

function focusTerminal(): void {
  terminal?.focus();
}

function activateTerminal(): void {
  emit('focus');
  terminal?.focus();
}

defineExpose({ focusTerminal, sessionId: computed(() => props.sessionId) });
</script>

<template>
  <section
    class="terminal-pane"
    :class="{ focused, searching: searchOpen, disconnected: session && session.state !== 'connected' }"
    :aria-label="session ? sessionName + ' terminal' : t('terminal.paneLabel')"
    @focusin="emit('focus')"
  >
    <header class="terminal-pane-header">
      <div class="terminal-pane-heading">
        <span v-if="session" class="state-dot" :class="session.state" />
        <strong>{{ sessionName }}</strong>
        <span v-if="session && localSession" class="terminal-pane-kind">{{ t('localTerminal.badge') }}</span>
        <span v-if="session && localSession" class="mono terminal-pane-host">{{ localMetadata?.workingDirectory ?? session.host }}</span>
        <span v-else-if="session" class="mono terminal-pane-host">{{ session.username }}@{{ session.host }}:{{ session.port }}</span>
      </div>
      <div class="terminal-pane-actions">
        <button type="button" class="icon-button" :aria-label="t('terminal.search')" :title="t('terminal.search')" :disabled="!session" @click="openSearch">
          <Search :size="13" />
        </button>
        <button
          v-if="selectionAvailable && session"
          type="button"
          class="icon-button"
          :aria-label="t('assistant.attachTerminalSelection')"
          :title="t('assistant.attachTerminalSelection')"
          @click="attachSelectionToAssistant"
        >
          <Bot :size="13" />
        </button>
        <button
          v-if="session && !localSession && ['disconnected', 'failed'].includes(session.state)"
          type="button"
          class="pane-reconnect"
          :disabled="sessions.busy"
          @click="reconnect"
        >
          {{ t('terminal.reconnectPane') }}
        </button>
        <button
          v-if="canClose"
          type="button"
          class="icon-button"
          :aria-label="t('terminal.removePane')"
          :title="t('terminal.removePane')"
          @click="emit('close')"
        >
          <X :size="13" />
        </button>
      </div>
    </header>

    <div v-if="visible && searchOpen" class="terminal-search" role="search">
      <Search :size="13" aria-hidden="true" />
      <input
        ref="searchInput"
        v-model="searchQuery"
        type="search"
        maxlength="256"
        :aria-label="t('terminal.search')"
        :placeholder="t('terminal.searchPlaceholder')"
        @input="handleSearchInput"
        @keydown="handleSearchKeydown"
      >
      <span class="terminal-search-position" aria-live="polite">
        {{ searchQuery && matchCount === 0 ? t('terminal.searchNoMatches') : searchPosition }}
      </span>
      <button type="button" class="icon-button" :aria-label="t('terminal.previousMatch')" :title="t('terminal.previousMatch')" :disabled="!searchQuery.trim()" @click="searchPrevious">
        <ArrowUp :size="13" />
      </button>
      <button type="button" class="icon-button" :aria-label="t('terminal.nextMatch')" :title="t('terminal.nextMatch')" :disabled="!searchQuery.trim()" @click="searchNext">
        <ArrowDown :size="13" />
      </button>
      <button type="button" class="icon-button" :aria-label="t('terminal.closeSearch')" :title="t('terminal.closeSearch')" @click="closeSearch">
        <X :size="13" />
      </button>
    </div>

    <div
      ref="terminalSurface"
      class="terminal-surface-shell"
      :style="{
        backgroundColor: terminalPalette.background,
        '--xterm-font': activeFontFamily,
        '--xterm-size': `${settings.terminalFontSize}px`,
        '--xterm-fg': terminalPalette.foreground,
        '--xterm-bg': terminalPalette.background,
        '--xterm-cursor': terminalPalette.cursor,
        '--xterm-cursor-accent': terminalPalette.cursorAccent,
        '--xterm-selection': terminalPalette.selectionBackground,
      }"
      @pointerdown="activateTerminal"
    >
      <div ref="terminalHost" class="terminal-pane-surface xterm-surface" />
      <div
        v-if="reticleVisible && clickedCell"
        class="terminal-click-reticle"
        aria-hidden="true"
        :style="{
          left: `${clickedCell.left}px`,
          top: `${clickedCell.top}px`,
          width: `${clickedCell.width}px`,
          height: `${clickedCell.height}px`,
        }"
      />
      <div
        v-if="contextMenu"
        ref="terminalMenu"
        class="terminal-context-menu"
        role="menu"
        :aria-label="t('terminal.paneLabel')"
        :style="{ insetInlineStart: `${contextMenu.x}px`, top: `${contextMenu.y}px` }"
        @pointerdown.stop
        @keydown="handleContextMenuKeydown"
      >
        <button v-if="contextMenu.selection" type="button" role="menuitem" @click="copySelection">
          <Copy :size="13" />{{ t('terminal.copySelection') }}
        </button>
        <button v-if="contextMenu.selection" type="button" role="menuitem" @click="copyAndInputSelection">
          <ClipboardPaste :size="13" />{{ t('terminal.copyAndInput') }}
        </button>
        <button v-if="contextMenu.includeClear" type="button" role="menuitem" @click="pasteFromClipboard">
          <ClipboardPaste :size="13" />{{ t('terminal.pasteFromClipboard') }}
        </button>
        <button v-if="contextMenu.selection" type="button" role="menuitem" @click="searchSelection">
          <Search :size="13" />{{ t('terminal.searchSelection') }}
        </button>
        <button type="button" role="menuitem" @click="askAssistantFromTerminal">
          <Bot :size="13" />{{ t(contextMenu.selection ? 'terminal.askAssistantSelection' : 'terminal.askAssistantRecent') }}
        </button>
        <button v-if="contextMenu.includeClear" type="button" role="menuitem" @click="selectAllTerminal">
          <CheckSquare :size="13" />{{ t('terminal.selectAll') }}
        </button>
        <button v-if="contextMenu.includeClear" type="button" role="menuitem" class="terminal-clear-action" @click="clearTerminalDisplay">
          <Trash2 :size="13" />{{ t('terminal.clearDisplay') }}
        </button>
      </div>
    </div>

    <TerminalQuickOpsBar
      v-if="visible"
      :focused="focused"
      :connected="remoteOpsConnected"
      :terminal-connected="connected"
      :session-state="session?.state ?? 'idle'"
      :environment="environmentLabel"
      :environment-tone="environmentTone"
      :session-state-label="sessionStateLabel"
      :encoding-label="terminalEncodingLabel"
      :columns="columns"
      :rows="rows"
      :cursor-cell="clickedCell ? { col: clickedCell.col, row: clickedCell.row } : null"
      :selected-chars="selectedChars"
      :elevated-remaining="elevatedLease ? elevatedRemaining : null"
      @revoke-elevation="revokeElevation"
    />
  </section>
</template>

<style scoped>
.terminal-pane {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  border: 0;
  background: hsl(var(--terminal-bg));
}

.terminal-pane.focused {
  box-shadow: inset 0 0 0 2px hsl(var(--ring));
}

.terminal-pane-header {
  display: flex;
  min-width: 0;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding-inline: 8px;
  color: hsl(var(--muted-foreground));
  background: hsl(var(--card));
  font-size: 0.6875rem;
  flex: 0 0 26px;
  height: 26px;
  border-bottom: 1px solid hsl(var(--border));
}

.terminal-pane-heading,
.terminal-pane-actions {
  display: flex;
  min-width: 0;
  align-items: center;
  gap: 5px;
}

.terminal-pane-heading strong {
  overflow: hidden;
  color: hsl(var(--foreground));
  font-size: 0.75rem;
  font-weight: 600;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.terminal-pane-host {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 0.6875rem;
}

.terminal-pane-kind {
  flex: 0 0 auto;
  padding: 0 4px;
  border: 1px solid hsl(var(--border));
  border-radius: 2px;
  color: hsl(var(--muted-foreground));
  font-size: 0.625rem;
  font-weight: 600;
  line-height: 1.3;
}

.terminal-pane-actions {
  flex: 0 0 auto;
}

.terminal-pane-actions .icon-button {
  width: 20px;
  height: 20px;
}

.pane-reconnect {
  height: 22px;
  padding-inline: 9px;
  border: 1px solid hsl(var(--border));
  border-radius: var(--radius);
  color: hsl(var(--foreground));
  background: hsl(var(--secondary));
  font-size: 0.7857rem;
  font-weight: 500;
  transition:
    background-color var(--duration-micro) var(--ease-arco),
    border-color var(--duration-micro) var(--ease-arco),
    color var(--duration-micro) var(--ease-arco);
}

.pane-reconnect:hover:not(:disabled) {
  background: hsl(var(--accent));
  border-color: hsl(var(--input-hover));
}

.pane-reconnect:disabled {
  cursor: not-allowed;
  opacity: 0.55;
}

.terminal-search {
  flex: 0 0 auto;
  display: flex;
  min-width: 0;
  align-items: center;
  gap: 5px;
  padding: 4px 8px;
  border-bottom: 1px solid hsl(var(--border));
  color: hsl(var(--muted-foreground));
  background: hsl(var(--card));
}

.terminal-search input {
  width: min(320px, 48%);
  min-width: 48px;
  height: 24px;
  padding-inline: 8px;
  border: 1px solid hsl(var(--input));
  border-radius: var(--radius);
  color: hsl(var(--foreground));
  background: hsl(var(--surface-inset));
  font-size: 0.8571rem;
  transition: border-color var(--duration-micro) var(--ease-arco), box-shadow var(--duration-micro) var(--ease-arco);
}

.terminal-search input:focus-visible {
  outline: 0;
  background: hsl(var(--card));
  border-color: hsl(var(--ring));
  box-shadow: 0 0 0 2px hsl(var(--ring) / 0.2);
}

.terminal-search-position {
  min-width: 54px;
  overflow: hidden;
  font-size: 0.75rem;
  text-align: end;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.terminal-surface-shell {
  flex: 1 1 0;
  position: relative;
  min-width: 0;
  min-height: 0;
  box-sizing: border-box;
  padding: 8px 10px 10px;
  overflow: hidden;
  background: hsl(var(--terminal-bg));
}

.terminal-pane-surface {
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
  box-sizing: border-box;
  padding: 0;
  overflow: hidden;
}

.terminal-pane-surface :deep(.xterm) {
  height: 100%;
  box-sizing: border-box;
  padding-bottom: 2px;
  cursor: text;
  font-kerning: none !important;
  font-variant-ligatures: none !important;
  text-spacing-trim: space-all;
  text-autospace: no-autospace;
}

.terminal-pane-surface :deep(.xterm-cursor.xterm-cursor-block) {
  background-color: var(--xterm-cursor, #165dff);
  color: var(--xterm-cursor-accent, #ffffff);
}

.terminal-pane-surface :deep(.xterm-cursor.xterm-cursor-outline) {
  outline: 1.5px solid var(--xterm-cursor, #165dff);
  outline-offset: -1.5px;
}

.terminal-pane-surface :deep(.xterm-selection div) {
  position: absolute;
  pointer-events: none;
  background-color: var(--xterm-selection, rgb(22 93 255 / 0.28));
  border-radius: 1px;
}

.terminal-pane-surface :deep(.xterm-viewport) {
  scrollbar-color: hsl(var(--muted-foreground) / 0.35) transparent;
}

.terminal-click-reticle {
  position: absolute;
  z-index: 4;
  border: 1.5px solid hsl(var(--primary));
  background: hsl(var(--primary) / 0.14);
  border-radius: 2px;
  pointer-events: none;
  box-shadow: 0 0 0 2px hsl(var(--primary) / 0.16);
}

.terminal-context-menu {
  position: absolute;
  z-index: 20;
  display: flex;
  width: 204px;
  flex-direction: column;
  gap: 1px;
  padding: 5px;
  border: 1px solid hsl(var(--border));
  border-radius: var(--radius-popover);
  color: hsl(var(--popover-foreground));
  background: hsl(var(--popover));
  box-shadow: var(--shadow-popover);
}

.terminal-context-menu button {
  display: flex;
  min-height: 28px;
  align-items: center;
  gap: 8px;
  padding: 4px 8px;
  border: 0;
  border-radius: var(--radius);
  color: inherit;
  background: transparent;
  font-size: 0.8571rem;
  text-align: start;
  transition: background-color var(--duration-micro) var(--ease-arco), color var(--duration-micro) var(--ease-arco);
}

.terminal-context-menu button:hover,
.terminal-context-menu button:focus-visible {
  outline: none;
  background: hsl(var(--accent));
}

.terminal-context-menu .terminal-clear-action {
  margin-top: 3px;
  padding-top: 6px;
  border-top: 1px solid hsl(var(--border));
  border-radius: 0 0 3px 3px;
  color: hsl(var(--destructive));
}
</style>
