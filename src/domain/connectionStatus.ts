import type { ConnectionState, SessionState, SessionSummary } from '@/types/contracts';

const CONNECTING_STATES = new Set<SessionState>([
  'resolving',
  'connecting',
  'verifying_host',
  'trust_required',
  'ready_to_authenticate',
  'authenticating',
  'reconnecting',
]);

export function connectionStateForSession(state: SessionState): ConnectionState {
  if (state === 'connected') return 'connected';
  if (CONNECTING_STATES.has(state)) return 'connecting';
  if (state === 'failed' || state === 'closed') return 'failed';
  if (state === 'disconnected' || state === 'disconnecting') return 'degraded';
  return 'idle';
}

export function connectionStateForProfile(
  profileId: string,
  sessions: SessionSummary[],
  activeSessionId: string | null = null,
): ConnectionState {
  const matching = sessions.filter((session) => session.profileId === profileId);
  if (matching.length === 0) return 'idle';

  const activeSession = matching.find((session) => session.id === activeSessionId);
  if (activeSession) return connectionStateForSession(activeSession.state);

  if (matching.some((session) => session.state === 'connected')) return 'connected';
  if (matching.some((session) => CONNECTING_STATES.has(session.state))) return 'connecting';
  if (matching.some((session) => session.state === 'failed' || session.state === 'closed')) return 'failed';
  if (matching.some((session) => session.state === 'disconnected' || session.state === 'disconnecting')) {
    return 'degraded';
  }
  return 'idle';
}
