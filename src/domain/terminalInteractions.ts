export const DEFAULT_TERMINAL_FONT_FAMILY = "'JetBrains Mono', 'Cascadia Mono', Consolas, 'Courier New', 'HarmonyOS Sans SC', monospace";
export const LEGACY_TERMINAL_FONT_FAMILY = 'JetBrains Mono, Consolas, monospace';
export const LEGACY_TERMINAL_FONT_FAMILIES = [
  LEGACY_TERMINAL_FONT_FAMILY,
  "'JetBrains Mono', 'Cascadia Mono', Consolas, 'Courier New', monospace",
] as const;
export const ALT_DOUBLE_TAP_WINDOW_MS = 420;
export const ALT_LONG_PRESS_MS = 450;

export interface AltLongPressController {
  handleKeydown: (event: Pick<KeyboardEvent, 'key' | 'repeat' | 'ctrlKey' | 'metaKey' | 'shiftKey' | 'altKey'>) => void;
  handleKeyup: (event: Pick<KeyboardEvent, 'key'> & { preventDefault?: () => void }) => boolean;
  cancel: () => void;
  dispose: () => void;
}

export function createAltLongPressController(options: {
  delayMs?: number;
  onTrigger: () => void;
  setTimer?: (callback: () => void, ms: number) => number;
  clearTimer?: (id: number) => void;
}): AltLongPressController {
  const delayMs = options.delayMs ?? ALT_LONG_PRESS_MS;
  const setTimer = options.setTimer ?? ((cb, ms) => window.setTimeout(cb, ms));
  const clearTimer = options.clearTimer ?? ((id) => window.clearTimeout(id));
  let timerId: number | null = null;
  let holdingAlt = false;
  let chorded = false;
  let triggered = false;

  function clearPendingTimer(): void {
    if (timerId !== null) {
      clearTimer(timerId);
      timerId = null;
    }
  }

  function cancel(): void {
    clearPendingTimer();
    holdingAlt = false;
    chorded = false;
    triggered = false;
  }

  function handleKeydown(
    event: Pick<KeyboardEvent, 'key' | 'repeat' | 'ctrlKey' | 'metaKey' | 'shiftKey' | 'altKey'>,
  ): void {
    const plainAlt = event.key === 'Alt'
      && !event.ctrlKey
      && !event.metaKey
      && !event.shiftKey;
    if (plainAlt) {
      if (holdingAlt || chorded || triggered) return;
      holdingAlt = true;
      timerId = setTimer(() => {
        timerId = null;
        if (!holdingAlt || chorded) return;
        triggered = true;
        options.onTrigger();
      }, delayMs);
      return;
    }
    if (holdingAlt || event.altKey) {
      clearPendingTimer();
      chorded = true;
    }
  }

  function handleKeyup(event: Pick<KeyboardEvent, 'key'> & { preventDefault?: () => void }): boolean {
    if (event.key !== 'Alt') return false;
    const wasTriggered = triggered;
    clearPendingTimer();
    holdingAlt = false;
    chorded = false;
    triggered = false;
    if (wasTriggered) {
      event.preventDefault?.();
    }
    return wasTriggered;
  }

  return {
    handleKeydown,
    handleKeyup,
    cancel,
    dispose: cancel,
  };
}

export type AltTapState = {
  lastTapAt: number | null;
  openHistory: boolean;
};

export function registerAltTap(
  lastTapAt: number | null,
  now: number,
  event: Pick<KeyboardEvent, 'key' | 'repeat' | 'ctrlKey' | 'metaKey' | 'shiftKey'>,
): AltTapState {
  const plainAlt = event.key === 'Alt'
    && !event.repeat
    && !event.ctrlKey
    && !event.metaKey
    && !event.shiftKey;
  if (!plainAlt) return { lastTapAt: null, openHistory: false };
  if (lastTapAt !== null && now - lastTapAt <= ALT_DOUBLE_TAP_WINDOW_MS) {
    return { lastTapAt: null, openHistory: true };
  }
  return { lastTapAt: now, openHistory: false };
}

type TextWidthMeasure = (text: string, font: string) => number;

function canvasTextWidth(text: string, font: string): number {
  const canvas = document.createElement('canvas');
  const context = canvas.getContext('2d');
  if (!context) return Number.NaN;
  context.font = font;
  return context.measureText(text).width;
}

export function isEffectiveMonospaceFont(
  fontFamily: string,
  fontSize: number,
  measureText: TextWidthMeasure = canvasTextWidth,
): boolean {
  const font = `${fontSize}px ${fontFamily}`;
  const widths = ['i', 'W', '0', 'M'].map((character) => measureText(character.repeat(16), font) / 16);
  if (widths.some((width) => !Number.isFinite(width) || width <= 0)) return true;
  return Math.max(...widths) - Math.min(...widths) <= 0.05;
}

export function resolveTerminalFontFamily(
  requested: string,
  fontSize: number,
  measureText?: TextWidthMeasure,
): { fontFamily: string; fellBack: boolean } {
  const trimmed = requested.trim();
  const normalized = !trimmed || (LEGACY_TERMINAL_FONT_FAMILIES as readonly string[]).includes(trimmed)
    ? DEFAULT_TERMINAL_FONT_FAMILY
    : trimmed;
  if (isEffectiveMonospaceFont(normalized, fontSize, measureText)) {
    return { fontFamily: normalized, fellBack: false };
  }
  return { fontFamily: DEFAULT_TERMINAL_FONT_FAMILY, fellBack: true };
}

export function clampTerminalMenuPosition(
  pointer: { x: number; y: number },
  surface: { left: number; top: number; width: number; height: number },
  menu: { width: number; height: number },
): { x: number; y: number } {
  const padding = 6;
  return {
    x: Math.max(padding, Math.min(pointer.x - surface.left, surface.width - menu.width - padding)),
    y: Math.max(padding, Math.min(pointer.y - surface.top, surface.height - menu.height - padding)),
  };
}

export type TerminalClipboardShortcut = 'copy' | 'copy_and_clear' | 'paste' | null;

export interface TerminalSelectionRange {
  start: { x: number; y: number };
  end: { x: number; y: number };
}

export const LEFT_CLICK_COPY_MAX_DRAG_PX = 5;

export function isCellInsideSelection(
  cell: { col: number; row: number },
  selection: TerminalSelectionRange | null | undefined,
  totalColumns: number,
): boolean {
  if (!selection || totalColumns <= 0) return false;
  const forward = selection.start.y < selection.end.y
    || (selection.start.y === selection.end.y && selection.start.x <= selection.end.x);
  const start = forward ? selection.start : selection.end;
  const end = forward ? selection.end : selection.start;
  if (cell.row < start.y || cell.row > end.y) return false;
  const firstColumn = cell.row === start.y ? start.x : 0;
  const lastColumn = cell.row === end.y ? end.x : totalColumns;
  return cell.col >= firstColumn && cell.col < lastColumn;
}

export function isPointerClickWithinThreshold(
  down: { clientX: number; clientY: number },
  up: { clientX: number; clientY: number },
  maxDistancePx = LEFT_CLICK_COPY_MAX_DRAG_PX,
): boolean {
  return Math.hypot(up.clientX - down.clientX, up.clientY - down.clientY) <= maxDistancePx;
}

export function classifyTerminalClipboardShortcut(
  event: Pick<KeyboardEvent, 'type' | 'key' | 'ctrlKey' | 'metaKey' | 'shiftKey' | 'altKey'>,
  hasSelection: boolean,
): TerminalClipboardShortcut {
  if (event.type !== 'keydown' || event.altKey) return null;
  const key = event.key.toLowerCase();
  const accel = event.ctrlKey || event.metaKey;
  if (accel && event.shiftKey && key === 'c') {
    return 'copy';
  }
  if (accel && event.shiftKey && key === 'v') {
    return 'paste';
  }
  if (accel && !event.shiftKey && key === 'c' && hasSelection) {
    return 'copy_and_clear';
  }
  return null;
}
