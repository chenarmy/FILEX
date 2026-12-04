import { describe, expect, it } from 'vitest';
import {
  connectionStateForProfile,
  connectionStateForSession,
} from '@/domain/connectionStatus';
import type { SessionState, SessionSummary } from '@/types/contracts';

function session(
  id: string,
  profileId: string,
  state: SessionState,
): SessionSummary {
  return {
    id,
    generation: 1,
    profileId,
    sessionKind: 'ssh',
    capabilities: ['remote_shell'],
    state,
    host: '192.0.2.10',
    port: 22,
    username: 'operator',
    lastError: null,
  };
}

describe('connection status projection', () => {
  it('maps detailed session states onto the shared visual state model', () => {
    expect(connectionStateForSession('connected')).toBe('connected');
    expect(connectionStateForSession('authenticating')).toBe('connecting');
    expect(connectionStateForSession('reconnecting')).toBe('connecting');
    expect(connectionStateForSession('disconnected')).toBe('degraded');
    expect(connectionStateForSession('failed')).toBe('failed');
    expect(connectionStateForSession('idle')).toBe('idle');
  });

  it('prefers the selected session so navigation and the active tab agree', () => {
    const sessions = [
      session('session-1', 'profile-1', 'connected'),
      session('session-2', 'profile-1', 'failed'),
    ];
    expect(connectionStateForProfile('profile-1', sessions, 'session-1')).toBe('connected');
    expect(connectionStateForProfile('profile-1', sessions, 'session-2')).toBe('failed');
  });

  it('uses live session state instead of the persisted profile field', () => {
    const sessions = [
      session('session-1', 'profile-1', 'connecting'),
      session('session-2', 'profile-1', 'connected'),
    ];
    expect(connectionStateForProfile('profile-1', sessions)).toBe('connected');
    expect(connectionStateForProfile('profile-2', sessions)).toBe('idle');
  });
});
