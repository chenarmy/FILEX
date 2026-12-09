import { describe, expect, it } from 'vitest';
import {
  ALT_DOUBLE_TAP_WINDOW_MS,
  DEFAULT_TERMINAL_FONT_FAMILY,
  clampTerminalMenuPosition,
  classifyTerminalClipboardShortcut,
  isCellInsideSelection,
  isPointerClickWithinThreshold,
  registerAltTap,
  resolveTerminalFontFamily,
} from '@/domain/terminalInteractions';

const plainAlt = { key: 'Alt', repeat: false, ctrlKey: false, metaKey: false, shiftKey: false };

describe('terminal interactions', () => {
  it('opens history only for two plain Alt taps inside the bounded interval', () => {
    const first = registerAltTap(null, 100, plainAlt);
    expect(first).toEqual({ lastTapAt: 100, openHistory: false });
    expect(registerAltTap(first.lastTapAt, 100 + ALT_DOUBLE_TAP_WINDOW_MS, plainAlt).openHistory).toBe(true);
    expect(registerAltTap(100, 101, { ...plainAlt, ctrlKey: true })).toEqual({
      lastTapAt: null,
      openHistory: false,
    });
  });

  it('falls back when the effective terminal font is proportional and upgrades legacy unquoted stacks', () => {
    const proportional = (text: string) => text.startsWith('i') ? text.length * 4 : text.length * 9;
    const monospace = (text: string) => text.length * 8;
    expect(resolveTerminalFontFamily('Example Sans', 13, proportional)).toEqual({
      fontFamily: DEFAULT_TERMINAL_FONT_FAMILY,
      fellBack: true,
    });
    expect(resolveTerminalFontFamily('JetBrains Mono, Consolas, monospace', 13, monospace)).toEqual({
      fontFamily: DEFAULT_TERMINAL_FONT_FAMILY,
      fellBack: false,
    });
    expect(
      resolveTerminalFontFamily("'JetBrains Mono', 'Cascadia Mono', Consolas, 'Courier New', monospace", 13, monospace),
    ).toEqual({
      fontFamily: DEFAULT_TERMINAL_FONT_FAMILY,
      fellBack: false,
    });
    expect(DEFAULT_TERMINAL_FONT_FAMILY).toContain('HarmonyOS Sans SC');
    expect(resolveTerminalFontFamily('Example Mono', 13, monospace)).toEqual({
      fontFamily: 'Example Mono',
      fellBack: false,
    });
  });

  it('keeps the terminal menu inside its surface', () => {
    expect(clampTerminalMenuPosition(
      { x: 490, y: 390 },
      { left: 100, top: 100, width: 400, height: 300 },
      { width: 160, height: 180 },
    )).toEqual({ x: 234, y: 114 });
  });

  it('classifies terminal clipboard shortcuts once without interfering with SIGINT', () => {
    const base = { type: 'keydown', ctrlKey: false, metaKey: false, shiftKey: false, altKey: false };
    expect(classifyTerminalClipboardShortcut({ ...base, ctrlKey: true, key: 'c' }, true)).toBe('copy_and_clear');
    expect(classifyTerminalClipboardShortcut({ ...base, ctrlKey: true, key: 'c' }, false)).toBeNull();
    expect(classifyTerminalClipboardShortcut({ ...base, ctrlKey: true, shiftKey: true, key: 'C' }, true)).toBe('copy');
    expect(classifyTerminalClipboardShortcut({ ...base, metaKey: true, key: 'c' }, true)).toBe('copy_and_clear');
    expect(classifyTerminalClipboardShortcut({ ...base, ctrlKey: true, shiftKey: true, key: 'V' }, false)).toBe('paste');
    expect(classifyTerminalClipboardShortcut({ ...base, type: 'keyup', ctrlKey: true, key: 'c' }, true)).toBeNull();
    expect(classifyTerminalClipboardShortcut({ ...base, ctrlKey: true, altKey: true, key: 'c' }, true)).toBeNull();
  });

  it('matches clicks strictly inside single-line and multi-line terminal selections', () => {
    const singleLine = { start: { x: 4, y: 12 }, end: { x: 10, y: 12 } };
    expect(isCellInsideSelection({ col: 4, row: 12 }, singleLine, 80)).toBe(true);
    expect(isCellInsideSelection({ col: 9, row: 12 }, singleLine, 80)).toBe(true);
    expect(isCellInsideSelection({ col: 3, row: 12 }, singleLine, 80)).toBe(false);
    expect(isCellInsideSelection({ col: 10, row: 12 }, singleLine, 80)).toBe(false);
    expect(isCellInsideSelection({ col: 6, row: 11 }, singleLine, 80)).toBe(false);

    const multiLine = { start: { x: 15, y: 2 }, end: { x: 6, y: 4 } };
    expect(isCellInsideSelection({ col: 14, row: 2 }, multiLine, 80)).toBe(false);
    expect(isCellInsideSelection({ col: 15, row: 2 }, multiLine, 80)).toBe(true);
    expect(isCellInsideSelection({ col: 0, row: 3 }, multiLine, 80)).toBe(true);
    expect(isCellInsideSelection({ col: 79, row: 3 }, multiLine, 80)).toBe(true);
    expect(isCellInsideSelection({ col: 5, row: 4 }, multiLine, 80)).toBe(true);
    expect(isCellInsideSelection({ col: 6, row: 4 }, multiLine, 80)).toBe(false);

    const reversed = { start: { x: 10, y: 12 }, end: { x: 4, y: 12 } };
    expect(isCellInsideSelection({ col: 6, row: 12 }, reversed, 80)).toBe(true);
    expect(isCellInsideSelection({ col: 12, row: 12 }, reversed, 80)).toBe(false);
    expect(isCellInsideSelection({ col: 4, row: 12 }, { start: { x: 4, y: 12 }, end: { x: 4, y: 12 } }, 80)).toBe(false);
    expect(isCellInsideSelection({ col: 4, row: 12 }, null, 80)).toBe(false);
  });

  it('distinguishes left clicks from drags using the pointer threshold', () => {
    expect(isPointerClickWithinThreshold({ clientX: 100, clientY: 100 }, { clientX: 103, clientY: 104 })).toBe(true);
    expect(isPointerClickWithinThreshold({ clientX: 100, clientY: 100 }, { clientX: 106, clientY: 100 })).toBe(false);
  });
});
