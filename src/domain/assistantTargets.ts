import type { ConnectionProfile, SessionSummary } from '@/types/contracts';

export const ASSISTANT_TARGETS_STORAGE_KEY = 'filex.assistant.selectedTargets.v1';
export const MAX_ASSISTANT_SELECTED_TARGETS = 10;

export interface RememberedAssistantTarget {
  profileId: string;
  name: string;
  host: string;
  port: number;
  username: string;
}

export function normalizeRememberedTarget(input: unknown): RememberedAssistantTarget | null {
  if (!input || typeof input !== 'object' || Array.isArray(input)) return null;
  const candidate = input as Record<string, unknown>;
  const host = typeof candidate.host === 'string' ? candidate.host.trim().slice(0, 255) : '';
  const username = typeof candidate.username === 'string' ? candidate.username.trim().slice(0, 128) : '';
  const port = typeof candidate.port === 'number' && Number.isInteger(candidate.port) && candidate.port >= 1 && candidate.port <= 65_535
    ? candidate.port
    : 22;
  const profileId = typeof candidate.profileId === 'string' ? candidate.profileId.trim().slice(0, 128) : '';
  const name = typeof candidate.name === 'string' ? candidate.name.trim().slice(0, 160) : '';
  if (!host && !profileId) return null;
  return {
    profileId,
    name: name || (username && host ? `${username}@${host}` : host),
    host,
    port,
    username,
  };
}

export function readRememberedAssistantTargets(): RememberedAssistantTarget[] {
  try {
    const raw = window.localStorage.getItem(ASSISTANT_TARGETS_STORAGE_KEY);
    if (!raw) return [];
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    const seen = new Set<string>();
    const results: RememberedAssistantTarget[] = [];
    for (const item of parsed) {
      const normalized = normalizeRememberedTarget(item);
      if (!normalized) continue;
      const key = targetIdentityKey(normalized);
      if (seen.has(key)) continue;
      seen.add(key);
      results.push(normalized);
      if (results.length >= MAX_ASSISTANT_SELECTED_TARGETS) break;
    }
    return results;
  } catch {
    return [];
  }
}

export function writeRememberedAssistantTargets(targets: readonly RememberedAssistantTarget[]): void {
  try {
    const seen = new Set<string>();
    const bounded: RememberedAssistantTarget[] = [];
    for (const item of targets) {
      const normalized = normalizeRememberedTarget(item);
      if (!normalized) continue;
      const key = targetIdentityKey(normalized);
      if (seen.has(key)) continue;
      seen.add(key);
      bounded.push(normalized);
      if (bounded.length >= MAX_ASSISTANT_SELECTED_TARGETS) break;
    }
    window.localStorage.setItem(ASSISTANT_TARGETS_STORAGE_KEY, JSON.stringify(bounded));
  } catch {
    // Ignore storage quota or private-mode failures.
  }
}

export function targetIdentityKey(target: Pick<RememberedAssistantTarget, 'profileId' | 'host' | 'port' | 'username'>): string {
  if (target.profileId && !target.profileId.startsWith('quick:')) {
    return `profile:${target.profileId}`;
  }
  return `endpoint:${target.username.toLowerCase()}@${target.host.toLowerCase()}:${target.port}`;
}

export function toRememberedTarget(
  session: SessionSummary,
  profile: ConnectionProfile | null,
  isQuick: boolean,
): RememberedAssistantTarget {
  return {
    profileId: isQuick ? '' : session.profileId,
    name: (profile?.name?.trim() || `${session.username}@${session.host}`).slice(0, 160),
    host: session.host.trim(),
    port: session.port,
    username: session.username.trim(),
  };
}

export function sessionMatchesRememberedTarget(
  session: SessionSummary,
  profileName: string | null,
  isQuick: boolean,
  remembered: RememberedAssistantTarget,
): boolean {
  if (!isQuick && remembered.profileId && session.profileId === remembered.profileId) {
    return true;
  }
  const sameHostPort = session.host.toLowerCase() === remembered.host.toLowerCase()
    && session.port === remembered.port;
  if (sameHostPort && session.username.toLowerCase() === remembered.username.toLowerCase()) {
    return true;
  }
  if (
    profileName
    && remembered.name
    && profileName.trim().toLowerCase() === remembered.name.trim().toLowerCase()
    && sameHostPort
  ) {
    return true;
  }
  return false;
}

export function profileMatchesRememberedTarget(
  profile: ConnectionProfile,
  remembered: RememberedAssistantTarget,
): boolean {
  if (remembered.profileId && profile.id === remembered.profileId) return true;
  return profile.host.toLowerCase() === remembered.host.toLowerCase()
    && profile.port === remembered.port
    && profile.username.toLowerCase() === remembered.username.toLowerCase();
}

export function reconcileSelectedTargetSessionIds(options: {
  connectedSessions: readonly SessionSummary[];
  previousConnectedIds: ReadonlySet<string>;
  currentSelectedIds: readonly string[];
  rememberedTargets: readonly RememberedAssistantTarget[];
  activeSessionId: string | null;
  profileNameFor: (session: SessionSummary) => string | null;
  isQuickSession: (session: SessionSummary) => boolean;
  selectionExplicit: boolean;
}): string[] {
  const connectedIds = new Set(options.connectedSessions.map((item) => item.id));
  const preserved = options.currentSelectedIds.filter((id) => connectedIds.has(id));

  const matchedRemembered = options.connectedSessions
    .filter((session) => options.rememberedTargets.some((target) => sessionMatchesRememberedTarget(
      session,
      options.profileNameFor(session),
      options.isQuickSession(session),
      target,
    )))
    .map((session) => session.id);

  // If the user explicitly configured targets in this run, keep their selection
  // and also automatically attach newly-connected sessions that match remembered targets.
  if (options.selectionExplicit) {
    const next = [...preserved];
    for (const session of options.connectedSessions) {
      if (options.previousConnectedIds.has(session.id)) continue;
      if (matchedRemembered.includes(session.id) && !next.includes(session.id)) {
        next.push(session.id);
      }
    }
    if (next.length > 0) return next.slice(0, MAX_ASSISTANT_SELECTED_TARGETS);
  }

  // Prefer all connected sessions that match the user's last remembered selection.
  if (matchedRemembered.length > 0) {
    return matchedRemembered.slice(0, MAX_ASSISTANT_SELECTED_TARGETS);
  }

  // Otherwise preserve any still-connected selection, or fall back to the active connected SSH session.
  if (preserved.length > 0) {
    return preserved.slice(0, MAX_ASSISTANT_SELECTED_TARGETS);
  }
  if (options.activeSessionId && connectedIds.has(options.activeSessionId)) {
    return [options.activeSessionId];
  }
  const first = options.connectedSessions[0];
  return first ? [first.id] : [];
}
