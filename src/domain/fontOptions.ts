import { DEFAULT_TERMINAL_FONT_FAMILY } from '@/domain/terminalInteractions';

export type FontSelectMode = 'ui' | 'terminal';
export type FontOptionGroup = 'cjk' | 'latin' | 'mono';

export interface FontOption {
  family: string;
  label: string;
  group: FontOptionGroup;
  bundled?: boolean;
  custom?: boolean;
}

const GENERIC_FAMILIES = new Set([
  'sans-serif',
  'serif',
  'monospace',
  'system-ui',
  'ui-sans-serif',
  'ui-monospace',
  'ui-serif',
  'cursive',
  'fantasy',
  '-apple-system',
  'blinkmacsystemfont',
]);

export const UI_FONT_OPTIONS: readonly FontOption[] = [
  { family: 'HarmonyOS Sans SC', label: 'HarmonyOS Sans SC', group: 'cjk', bundled: true },
  { family: 'HarmonyOS Sans', label: 'HarmonyOS Sans', group: 'cjk' },
  { family: 'PingFang SC', label: 'PingFang SC', group: 'cjk' },
  { family: 'Microsoft YaHei UI', label: 'Microsoft YaHei UI', group: 'cjk' },
  { family: 'Microsoft YaHei', label: 'Microsoft YaHei', group: 'cjk' },
  { family: 'Noto Sans CJK SC', label: 'Noto Sans CJK SC', group: 'cjk' },
  { family: 'Source Han Sans SC', label: 'Source Han Sans SC', group: 'cjk' },
  { family: 'Inter', label: 'Inter', group: 'latin' },
  { family: 'Segoe UI', label: 'Segoe UI', group: 'latin' },
  { family: 'SF Pro Text', label: 'SF Pro Text', group: 'latin' },
  { family: 'Roboto', label: 'Roboto', group: 'latin' },
];

export const TERMINAL_FONT_OPTIONS: readonly FontOption[] = [
  { family: 'JetBrains Mono', label: 'JetBrains Mono', group: 'mono' },
  { family: 'Cascadia Mono', label: 'Cascadia Mono', group: 'mono' },
  { family: 'Cascadia Code', label: 'Cascadia Code', group: 'mono' },
  { family: 'Consolas', label: 'Consolas', group: 'mono' },
  { family: 'SF Mono', label: 'SF Mono', group: 'mono' },
  { family: 'Menlo', label: 'Menlo', group: 'mono' },
  { family: 'Fira Code', label: 'Fira Code', group: 'mono' },
  { family: 'Sarasa Mono SC', label: 'Sarasa Mono SC', group: 'mono' },
  { family: 'Courier New', label: 'Courier New', group: 'mono' },
  { family: 'HarmonyOS Sans SC', label: 'HarmonyOS Sans SC', group: 'cjk', bundled: true },
  { family: 'PingFang SC', label: 'PingFang SC', group: 'cjk' },
  { family: 'Microsoft YaHei UI', label: 'Microsoft YaHei UI', group: 'cjk' },
  { family: 'Noto Sans CJK SC', label: 'Noto Sans CJK SC', group: 'cjk' },
];

const CANONICAL_BY_LOWER = new Map<string, string>(
  [...UI_FONT_OPTIONS, ...TERMINAL_FONT_OPTIONS].map((option) => [
    option.family.toLowerCase(),
    option.family,
  ]),
);

const TERMINAL_CJK_SET = new Set(
  TERMINAL_FONT_OPTIONS.filter((option) => option.group === 'cjk').map((option) => option.family.toLowerCase()),
);

export function isTerminalCjkFallback(family: string): boolean {
  return TERMINAL_CJK_SET.has(family.trim().toLowerCase());
}

function stripQuotes(raw: string): string {
  const trimmed = raw.trim();
  if (
    (trimmed.startsWith('"') && trimmed.endsWith('"'))
    || (trimmed.startsWith("'") && trimmed.endsWith("'"))
  ) {
    return trimmed.slice(1, -1).trim();
  }
  return trimmed;
}

export function parseFontStack(fontFamily: string): string[] {
  const seen = new Set<string>();
  const result: string[] = [];
  for (const part of fontFamily.split(',')) {
    const cleaned = stripQuotes(part);
    if (!cleaned) continue;
    const lower = cleaned.toLowerCase();
    if (GENERIC_FAMILIES.has(lower) || seen.has(lower)) continue;
    seen.add(lower);
    result.push(CANONICAL_BY_LOWER.get(lower) ?? cleaned);
  }
  return result;
}

export function formatCssFontToken(family: string, mode: FontSelectMode): string {
  const cleaned = stripQuotes(family);
  if (mode === 'ui') {
    return `"${cleaned.replace(/"/g, '')}"`;
  }
  if (/^[A-Za-z0-9-]+$/.test(cleaned)) {
    return cleaned;
  }
  return `'${cleaned.replace(/'/g, '')}'`;
}

export function serializeFontStack(families: readonly string[], mode: FontSelectMode): string {
  const deduped: string[] = [];
  const seen = new Set<string>();
  for (const raw of families) {
    const cleaned = stripQuotes(raw);
    if (!cleaned) continue;
    const lower = cleaned.toLowerCase();
    if (GENERIC_FAMILIES.has(lower) || seen.has(lower)) continue;
    seen.add(lower);
    deduped.push(CANONICAL_BY_LOWER.get(lower) ?? cleaned);
  }

  if (deduped.length === 0) {
    return mode === 'terminal'
      ? DEFAULT_TERMINAL_FONT_FAMILY
      : '"HarmonyOS Sans SC", "HarmonyOS Sans", "PingFang SC", "Microsoft YaHei UI", "Noto Sans CJK SC", sans-serif';
  }

  if (mode === 'terminal') {
    const mono = deduped.filter((item) => !isTerminalCjkFallback(item));
    const cjk = deduped.filter((item) => isTerminalCjkFallback(item));
    const ordered = [...mono, ...cjk];
    return `${ordered.map((item) => formatCssFontToken(item, 'terminal')).join(', ')}, monospace`;
  }

  return `${deduped.map((item) => formatCssFontToken(item, 'ui')).join(', ')}, sans-serif`;
}

export function canRemoveFont(
  selected: readonly string[],
  family: string,
  mode: FontSelectMode,
): boolean {
  const target = family.trim().toLowerCase();
  const isPresent = selected.some((item) => item.toLowerCase() === target);
  if (!isPresent || selected.length <= 1) return false;
  if (mode === 'terminal' && !isTerminalCjkFallback(family)) {
    const remainingMono = selected.filter(
      (item) => item.toLowerCase() !== target && !isTerminalCjkFallback(item),
    );
    return remainingMono.length > 0;
  }
  return true;
}

export function toggleFontSelection(
  current: string,
  family: string,
  mode: FontSelectMode,
): string {
  const selected = parseFontStack(current);
  const target = family.trim().toLowerCase();
  const exists = selected.some((item) => item.toLowerCase() === target);

  if (exists) {
    if (!canRemoveFont(selected, family, mode)) {
      return serializeFontStack(selected, mode);
    }
    return serializeFontStack(
      selected.filter((item) => item.toLowerCase() !== target),
      mode,
    );
  }

  return serializeFontStack([...selected, family], mode);
}

export function canMoveFont(
  selected: readonly string[],
  family: string,
  direction: -1 | 1,
  mode: FontSelectMode,
): boolean {
  const target = family.trim().toLowerCase();
  const bucket = mode === 'terminal'
    ? selected.filter((item) => isTerminalCjkFallback(item) === isTerminalCjkFallback(family))
    : [...selected];
  const index = bucket.findIndex((item) => item.toLowerCase() === target);
  if (index === -1) return false;
  const nextIndex = index + direction;
  return nextIndex >= 0 && nextIndex < bucket.length;
}

export function moveFontSelection(
  current: string,
  family: string,
  direction: -1 | 1,
  mode: FontSelectMode,
): string {
  const selected = parseFontStack(current);
  const target = family.trim().toLowerCase();

  if (mode === 'terminal') {
    const targetIsCjk = isTerminalCjkFallback(family);
    const mono = selected.filter((item) => !isTerminalCjkFallback(item));
    const cjk = selected.filter((item) => isTerminalCjkFallback(item));
    const bucket = targetIsCjk ? cjk : mono;
    const index = bucket.findIndex((item) => item.toLowerCase() === target);
    const nextIndex = index + direction;
    if (index === -1 || nextIndex < 0 || nextIndex >= bucket.length) {
      return serializeFontStack(selected, mode);
    }
    const [item] = bucket.splice(index, 1);
    if (!item) return serializeFontStack(selected, mode);
    bucket.splice(nextIndex, 0, item);
    return serializeFontStack([...mono, ...cjk], mode);
  }

  const next = [...selected];
  const index = next.findIndex((item) => item.toLowerCase() === target);
  const nextIndex = index + direction;
  if (index === -1 || nextIndex < 0 || nextIndex >= next.length) {
    return serializeFontStack(selected, mode);
  }
  const [item] = next.splice(index, 1);
  if (!item) return serializeFontStack(selected, mode);
  next.splice(nextIndex, 0, item);
  return serializeFontStack(next, mode);
}

export function getFontOptionsForMode(
  mode: FontSelectMode,
  currentSelected: readonly string[],
): FontOption[] {
  const base = mode === 'terminal' ? TERMINAL_FONT_OPTIONS : UI_FONT_OPTIONS;
  const known = new Set(base.map((option) => option.family.toLowerCase()));
  const extras: FontOption[] = [];
  for (const family of currentSelected) {
    const lower = family.toLowerCase();
    if (!known.has(lower)) {
      known.add(lower);
      extras.push({
        family,
        label: family,
        group: mode === 'terminal' ? 'mono' : 'latin',
        custom: true,
      });
    }
  }
  return [...base, ...extras];
}
