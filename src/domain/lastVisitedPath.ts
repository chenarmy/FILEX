export const LAST_VISITED_PATHS_STORAGE_KEY = 'filex.lastVisitedRemotePaths.v1';
export const MAX_REMEMBERED_REMOTE_PATHS = 200;

interface RememberedRemotePathEntry {
  path: string;
  updatedAtMs: number;
}

type RememberedRemotePathMap = Record<string, RememberedRemotePathEntry>;

export function normalizeConnectionPathKey(
  connectionName: string | null | undefined,
  fallbackEndpoint?: string | null,
): string | null {
  const primary = connectionName?.trim() ?? '';
  if (primary) return primary.slice(0, 256);
  const fallback = fallbackEndpoint?.trim() ?? '';
  if (fallback) return fallback.slice(0, 256);
  return null;
}

export function isValidRemotePath(path: string | null | undefined): path is string {
  if (typeof path !== 'string') return false;
  const trimmed = path.trim();
  if (!trimmed.startsWith('/') || trimmed.length > 4_096) return false;
  for (let index = 0; index < trimmed.length; index += 1) {
    const code = trimmed.charCodeAt(index);
    if (code < 0x20 || code === 0x7f) return false;
  }
  return true;
}

function readAllEntries(): RememberedRemotePathMap {
  try {
    const raw = window.localStorage.getItem(LAST_VISITED_PATHS_STORAGE_KEY);
    if (!raw) return {};
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return {};
    const normalized: RememberedRemotePathMap = {};
    for (const [key, value] of Object.entries(parsed as Record<string, unknown>)) {
      const normalizedKey = key.trim();
      if (!normalizedKey || normalizedKey.length > 256) continue;
      if (typeof value === 'string') {
        if (isValidRemotePath(value)) {
          normalized[normalizedKey] = { path: value.trim(), updatedAtMs: 0 };
        }
        continue;
      }
      if (!value || typeof value !== 'object' || Array.isArray(value)) continue;
      const candidate = value as { path?: unknown; updatedAtMs?: unknown };
      if (typeof candidate.path === 'string' && isValidRemotePath(candidate.path)) {
        normalized[normalizedKey] = {
          path: candidate.path.trim(),
          updatedAtMs: typeof candidate.updatedAtMs === 'number' && Number.isFinite(candidate.updatedAtMs)
            ? candidate.updatedAtMs
            : 0,
        };
      }
    }
    return normalized;
  } catch {
    return {};
  }
}

function writeAllEntries(entries: RememberedRemotePathMap): void {
  try {
    const sorted = Object.entries(entries)
      .sort((left, right) => right[1].updatedAtMs - left[1].updatedAtMs)
      .slice(0, MAX_REMEMBERED_REMOTE_PATHS);
    const bounded: RememberedRemotePathMap = {};
    for (const [key, value] of sorted) {
      bounded[key] = value;
    }
    window.localStorage.setItem(LAST_VISITED_PATHS_STORAGE_KEY, JSON.stringify(bounded));
  } catch {
    // Ignore storage quota or private-mode failures.
  }
}

export function readLastVisitedRemotePath(connectionKey: string | null | undefined): string | null {
  if (!connectionKey) return null;
  const key = connectionKey.trim();
  if (!key) return null;
  const entries = readAllEntries();
  return entries[key]?.path ?? null;
}

export function writeLastVisitedRemotePath(
  connectionKey: string | null | undefined,
  remotePath: string,
  nowMs = Date.now(),
): void {
  if (!connectionKey || !isValidRemotePath(remotePath)) return;
  const key = connectionKey.trim();
  if (!key) return;
  const entries = readAllEntries();
  entries[key] = {
    path: remotePath.trim(),
    updatedAtMs: nowMs,
  };
  writeAllEntries(entries);
}
