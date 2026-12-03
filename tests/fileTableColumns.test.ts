import { beforeEach, describe, expect, it } from 'vitest';
import {
  DEFAULT_FILE_TABLE_COLUMN_WIDTHS,
  FILE_TABLE_COLUMN_LIMITS,
  buildFileTableColumnStyle,
  clampFileTableColumnWidth,
  normalizeFileTableColumnWidths,
  readPersistedFileTableColumns,
  writePersistedFileTableColumns,
} from '@/domain/fileTableColumns';

describe('resizable file table column widths', () => {
  beforeEach(() => {
    localStorage.clear();
  });

  it('clamps column widths within safe per-column bounds', () => {
    expect(clampFileTableColumnWidth('name', 20)).toBe(FILE_TABLE_COLUMN_LIMITS.name.min);
    expect(clampFileTableColumnWidth('name', 5_000)).toBe(FILE_TABLE_COLUMN_LIMITS.name.max);
    expect(clampFileTableColumnWidth('name', 482.6)).toBe(483);
    expect(clampFileTableColumnWidth('size', Number.NaN)).toBe(FILE_TABLE_COLUMN_LIMITS.size.default);
  });

  it('persists local and remote column widths independently and normalizes corrupt storage', () => {
    expect(readPersistedFileTableColumns()).toEqual({ local: null, remote: null });

    writePersistedFileTableColumns({
      local: { ...DEFAULT_FILE_TABLE_COLUMN_WIDTHS, name: 420 },
      remote: { ...DEFAULT_FILE_TABLE_COLUMN_WIDTHS, name: 640, modified: 180 },
    });

    const restored = readPersistedFileTableColumns();
    expect(restored.local?.name).toBe(420);
    expect(restored.remote?.name).toBe(640);
    expect(restored.remote?.modified).toBe(180);

    // Resetting one pane preserves the other pane's custom widths.
    writePersistedFileTableColumns({ local: null, remote: restored.remote });
    expect(readPersistedFileTableColumns().local).toBeNull();
    expect(readPersistedFileTableColumns().remote?.name).toBe(640);

    // Invalid payloads degrade safely to null.
    expect(normalizeFileTableColumnWidths(null)).toBeNull();
    expect(normalizeFileTableColumnWidths({})).toBeNull();
  });

  it('builds CSS custom properties and responsive minimum widths for horizontal scrolling', () => {
    expect(buildFileTableColumnStyle(null)).toEqual({});

    const style = buildFileTableColumnStyle({
      name: 520,
      size: 90,
      type: 70,
      modified: 150,
      permissions: 80,
      owner: 100,
    });
    expect(style['--file-col-name']).toBe('520px');
    expect(style['--file-col-size']).toBe('90px');
    expect(style['--file-table-min-width-6']).toBe(`${520 + 90 + 70 + 150 + 80 + 100 + 60}px`);
    expect(style['--file-table-min-width-3']).toBe(`${520 + 90 + 80 + 28}px`);
    expect(style['--file-table-min-width-2']).toBe(`${520 + 90 + 22}px`);
  });
});
