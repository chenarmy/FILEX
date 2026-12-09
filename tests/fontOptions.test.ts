import { describe, expect, it } from 'vitest';
import {
  canMoveFont,
  canRemoveFont,
  getFontOptionsForMode,
  moveFontSelection,
  parseFontStack,
  serializeFontStack,
  toggleFontSelection,
} from '@/domain/fontOptions';
import { DEFAULT_TERMINAL_FONT_FAMILY } from '@/domain/terminalInteractions';
import { defaultUiFontFamily } from '@/runtime/safeSettingsRepository';

describe('font multi-select domain logic', () => {
  it('parses CSS font stacks without generic families and canonicalizes known names', () => {
    expect(parseFontStack('"harmonyos sans sc", \'PingFang SC\', sans-serif, -apple-system')).toEqual([
      'HarmonyOS Sans SC',
      'PingFang SC',
    ]);
    expect(parseFontStack(DEFAULT_TERMINAL_FONT_FAMILY)).toEqual([
      'JetBrains Mono',
      'Cascadia Mono',
      'Consolas',
      'Courier New',
      'HarmonyOS Sans SC',
    ]);
  });

  it('round-trips UI and terminal default stacks cleanly', () => {
    expect(serializeFontStack(parseFontStack(defaultUiFontFamily), 'ui')).toBe(defaultUiFontFamily);
    expect(serializeFontStack(parseFontStack(DEFAULT_TERMINAL_FONT_FAMILY), 'terminal')).toBe(
      DEFAULT_TERMINAL_FONT_FAMILY,
    );
  });

  it('always places terminal monospace fonts ahead of CJK fallback fonts', () => {
    const stack = serializeFontStack(['HarmonyOS Sans SC', 'Consolas', 'PingFang SC', 'JetBrains Mono'], 'terminal');
    expect(stack).toBe("Consolas, 'JetBrains Mono', 'HarmonyOS Sans SC', 'PingFang SC', monospace");
  });

  it('toggles fonts while protecting the last required font', () => {
    const singleUi = '"HarmonyOS Sans SC", sans-serif';
    expect(canRemoveFont(['HarmonyOS Sans SC'], 'HarmonyOS Sans SC', 'ui')).toBe(false);
    expect(toggleFontSelection(singleUi, 'HarmonyOS Sans SC', 'ui')).toBe(singleUi);

    const addedUi = toggleFontSelection(singleUi, 'Inter', 'ui');
    expect(addedUi).toBe('"HarmonyOS Sans SC", "Inter", sans-serif');
    expect(toggleFontSelection(addedUi, 'Inter', 'ui')).toBe(singleUi);

    const minimalTerminal = "Consolas, 'HarmonyOS Sans SC', monospace";
    expect(canRemoveFont(['Consolas', 'HarmonyOS Sans SC'], 'Consolas', 'terminal')).toBe(false);
    expect(canRemoveFont(['Consolas', 'HarmonyOS Sans SC'], 'HarmonyOS Sans SC', 'terminal')).toBe(true);
    expect(toggleFontSelection(minimalTerminal, 'Consolas', 'terminal')).toBe(minimalTerminal);
    expect(toggleFontSelection(minimalTerminal, 'HarmonyOS Sans SC', 'terminal')).toBe('Consolas, monospace');
  });

  it('reorders fonts within their priority group', () => {
    const uiStack = '"HarmonyOS Sans SC", "PingFang SC", "Inter", sans-serif';
    expect(moveFontSelection(uiStack, 'Inter', -1, 'ui')).toBe(
      '"HarmonyOS Sans SC", "Inter", "PingFang SC", sans-serif',
    );
    expect(canMoveFont(['HarmonyOS Sans SC', 'Inter'], 'HarmonyOS Sans SC', -1, 'ui')).toBe(false);

    const termStack = "'JetBrains Mono', Consolas, 'HarmonyOS Sans SC', 'PingFang SC', monospace";
    expect(canMoveFont(['JetBrains Mono', 'Consolas', 'HarmonyOS Sans SC', 'PingFang SC'], 'HarmonyOS Sans SC', -1, 'terminal')).toBe(false);
    expect(moveFontSelection(termStack, 'Consolas', -1, 'terminal')).toBe(
      "Consolas, 'JetBrains Mono', 'HarmonyOS Sans SC', 'PingFang SC', monospace",
    );
    expect(moveFontSelection(termStack, 'PingFang SC', -1, 'terminal')).toBe(
      "'JetBrains Mono', Consolas, 'PingFang SC', 'HarmonyOS Sans SC', monospace",
    );
  });

  it('surfaces unrecognized saved custom fonts so they can be viewed or removed without typing', () => {
    const options = getFontOptionsForMode('terminal', ['Consolas', 'My Custom Mono']);
    expect(options.find((item) => item.family === 'My Custom Mono')).toEqual({
      family: 'My Custom Mono',
      label: 'My Custom Mono',
      group: 'mono',
      custom: true,
    });
  });
});
