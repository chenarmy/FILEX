export type FileTableColumnKey = 'name' | 'size' | 'type' | 'modified' | 'permissions' | 'owner';
export type FileTablePaneId = 'local' | 'remote';
export type FileTableColumnWidths = Record<FileTableColumnKey, number>;

export const FILE_TABLE_COLUMNS_STORAGE_KEY = 'filex.fileTableColumns.v1';

export const FILE_TABLE_COLUMN_ORDER: readonly FileTableColumnKey[] = [
  'name',
  'size',
  'type',
  'modified',
  'permissions',
  'owner',
] as const;

export const FILE_TABLE_COLUMN_LIMITS: Record<FileTableColumnKey, { default: number; min: number; max: number }> = {
  name: { default: 240, min: 100, max: 1_200 },
  size: { default: 84, min: 52, max: 260 },
  type: { default: 72, min: 48, max: 220 },
  modified: { default: 144, min: 88, max: 320 },
  permissions: { default: 84, min: 52, max: 220 },
  owner: { default: 96, min: 56, max: 320 },
};

export const DEFAULT_FILE_TABLE_COLUMN_WIDTHS: FileTableColumnWidths = {
  name: FILE_TABLE_COLUMN_LIMITS.name.default,
  size: FILE_TABLE_COLUMN_LIMITS.size.default,
  type: FILE_TABLE_COLUMN_LIMITS.type.default,
  modified: FILE_TABLE_COLUMN_LIMITS.modified.default,
  permissions: FILE_TABLE_COLUMN_LIMITS.permissions.default,
  owner: FILE_TABLE_COLUMN_LIMITS.owner.default,
};

export type PersistedFileTableColumns = Record<FileTablePaneId, FileTableColumnWidths | null>;

export function clampFileTableColumnWidth(column: FileTableColumnKey, width: number): number {
  const limits = FILE_TABLE_COLUMN_LIMITS[column];
  if (!Number.isFinite(width)) return limits.default;
  return Math.min(limits.max, Math.max(limits.min, Math.round(width)));
}

export function normalizeFileTableColumnWidths(
  input: Partial<Record<FileTableColumnKey, unknown>> | null | undefined,
): FileTableColumnWidths | null {
  if (!input || typeof input !== 'object' || Array.isArray(input)) return null;
  let hasAnyValid = false;
  const result = { ...DEFAULT_FILE_TABLE_COLUMN_WIDTHS };
  for (const key of FILE_TABLE_COLUMN_ORDER) {
    const raw = input[key];
    if (typeof raw === 'number' && Number.isFinite(raw)) {
      result[key] = clampFileTableColumnWidth(key, raw);
      hasAnyValid = true;
    }
  }
  return hasAnyValid ? result : null;
}

export function readPersistedFileTableColumns(): PersistedFileTableColumns {
  const empty: PersistedFileTableColumns = { local: null, remote: null };
  try {
    const raw = window.localStorage.getItem(FILE_TABLE_COLUMNS_STORAGE_KEY);
    if (!raw) return empty;
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return empty;
    const record = parsed as Record<string, unknown>;
    return {
      local: normalizeFileTableColumnWidths(record.local as Partial<Record<FileTableColumnKey, unknown>> | null),
      remote: normalizeFileTableColumnWidths(record.remote as Partial<Record<FileTableColumnKey, unknown>> | null),
    };
  } catch {
    return empty;
  }
}

export function writePersistedFileTableColumns(columns: PersistedFileTableColumns): void {
  try {
    const normalized: PersistedFileTableColumns = {
      local: normalizeFileTableColumnWidths(columns.local),
      remote: normalizeFileTableColumnWidths(columns.remote),
    };
    window.localStorage.setItem(FILE_TABLE_COLUMNS_STORAGE_KEY, JSON.stringify(normalized));
  } catch {
    // Ignore storage quota or private-mode failures.
  }
}

export function buildFileTableColumnStyle(widths: FileTableColumnWidths | null): Record<string, string> {
  if (!widths) return {};
  const horizontalChrome6 = 20 + 5 * 8;
  const horizontalChrome3 = 16 + 2 * 6;
  const horizontalChrome2 = 16 + 6;
  const total6 = widths.name + widths.size + widths.type + widths.modified + widths.permissions + widths.owner + horizontalChrome6;
  const total3 = widths.name + widths.size + widths.permissions + horizontalChrome3;
  const total2 = widths.name + widths.size + horizontalChrome2;
  return {
    '--file-col-name': `${widths.name}px`,
    '--file-col-size': `${widths.size}px`,
    '--file-col-type': `${widths.type}px`,
    '--file-col-modified': `${widths.modified}px`,
    '--file-col-permissions': `${widths.permissions}px`,
    '--file-col-owner': `${widths.owner}px`,
    '--file-table-min-width-6': `${total6}px`,
    '--file-table-min-width-3': `${total3}px`,
    '--file-table-min-width-2': `${total2}px`,
  };
}
