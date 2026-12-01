import { createPinia, setActivePinia } from 'pinia';
import { beforeEach, describe, expect, it } from 'vitest';
import {
  assistantDiagnoseMaxSteps,
  formatAssistantExecOutputForModel,
  parseAssistantExecRequest,
  resolveAssistantExecTarget,
  type AssistantExecTargetCandidate,
} from '@/domain/assistantExec';
import {
  MAX_ASSISTANT_SELECTED_TARGETS,
  readRememberedAssistantTargets,
  writeRememberedAssistantTargets,
} from '@/domain/assistantTargets';
import { useAssistantStore } from '@/stores/assistant';
import { useConnectionsStore } from '@/stores/connections';
import { useSessionsStore } from '@/stores/sessions';
import type { ConnectionProfile, SessionSummary } from '@/types/contracts';

function makeProfile(overrides: Partial<ConnectionProfile> & { id: string; name: string; host: string }): ConnectionProfile {
  return {
    group: 'Ops',
    port: 22,
    username: 'ops',
    environment: 'production',
    tags: [],
    authenticationMethod: 'password',
    identityFile: null,
    keyId: null,
    proxyProfileId: null,
    proxyJump: null,
    proxyJumpProfileIds: [],
    favorite: false,
    credentialRef: null,
    state: 'idle',
    latencyMs: null,
    lastUsedAt: null,
    ...overrides,
  };
}

function makeSession(overrides: Partial<SessionSummary> & { id: string; profileId: string; host: string }): SessionSummary {
  return {
    generation: 1,
    sessionKind: 'ssh',
    capabilities: ['remote_shell', 'sftp', 'remote_edit', 'host_monitoring', 'tunneling', 'remote_jobs'],
    state: 'connected',
    port: 22,
    username: 'ops',
    lastError: null,
    ...overrides,
  };
}

describe('AI assistant remembered targets & multi-host collaborative analysis', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    localStorage.clear();
  });

  it('persists remembered assistant target connections with dedupe and upper bound', () => {
    const raw = Array.from({ length: MAX_ASSISTANT_SELECTED_TARGETS + 4 }, (_, index) => ({
      profileId: `prof-${index}`,
      name: `app-${index}`,
      host: `10.0.0.${index + 1}`,
      port: 22,
      username: 'ops',
    }));
    writeRememberedAssistantTargets([...raw, raw[0]!]);
    const restored = readRememberedAssistantTargets();
    expect(restored).toHaveLength(MAX_ASSISTANT_SELECTED_TARGETS);
    expect(restored[0]?.name).toBe('app-0');
  });

  it('remembers selected single/multiple connections across store re-instantiation and exposes offline remembered profiles', () => {
    const connections = useConnectionsStore();
    const sessions = useSessionsStore();
    const assistant = useAssistantStore();

    const webA = makeProfile({ id: 'p-web-1', name: 'web-01', host: '10.0.1.10' });
    const webB = makeProfile({ id: 'p-web-2', name: 'web-02', host: '10.0.1.11' });
    const db = makeProfile({ id: 'p-db-1', name: 'db-01', host: '10.0.2.20' });
    connections.profiles = [webA, webB, db];

    const sWebA = makeSession({ id: 's-1', profileId: 'p-web-1', host: '10.0.1.10' });
    const sWebB = makeSession({ id: 's-2', profileId: 'p-web-2', host: '10.0.1.11' });
    const sDb = makeSession({ id: 's-3', profileId: 'p-db-1', host: '10.0.2.20' });
    sessions.summaries = [sWebA, sWebB, sDb];
    sessions.activeSessionId = 's-1';

    // Select two servers for collaborative analysis.
    assistant.setSelectedTargetSessions(['s-2', 's-3']);
    expect(assistant.selectedTargetSessionIds).toEqual(['s-2', 's-3']);
    expect(readRememberedAssistantTargets().map((item) => item.name)).toEqual(['web-02', 'db-01']);

    // Simulate a fresh restart where only web-01 and web-02 are connected, and db-01 is offline.
    setActivePinia(createPinia());
    const connections2 = useConnectionsStore();
    const sessions2 = useSessionsStore();
    connections2.profiles = [webA, webB, db];
    sessions2.summaries = [
      makeSession({ id: 's-new-1', profileId: 'p-web-1', host: '10.0.1.10' }),
      makeSession({ id: 's-new-2', profileId: 'p-web-2', host: '10.0.1.11' }),
    ];
    sessions2.activeSessionId = 's-new-1';

    const assistant2 = useAssistantStore();
    // Automatically restores remembered web-02 instead of blindly defaulting to active web-01.
    expect(assistant2.selectedTargetSessionIds).toEqual(['s-new-2']);
    expect(assistant2.disconnectedRememberedProfiles.map((p) => p.id)).toEqual(['p-db-1']);

    // When db-01 connects later, it is automatically added to the selected targets.
    sessions2.summaries = [
      ...sessions2.summaries,
      makeSession({ id: 's-new-3', profileId: 'p-db-1', host: '10.0.2.20' }),
    ];
    expect(assistant2.selectedTargetSessionIds).toEqual(['s-new-2', 's-new-3']);
    expect(assistant2.disconnectedRememberedProfiles).toEqual([]);
  });

  it('parses multi-host filex-exec-v1 target field and resolves the requested server', () => {
    const content = [
      '先检查数据库主机的连接数。',
      '```filex-exec-v1',
      '{"command":"ss -tulpen | head -n 30","reason":"检查数据库监听端口","target":"db-01"}',
      '```',
    ].join('\n');
    const proposal = parseAssistantExecRequest(content);
    expect(proposal).toEqual({
      command: 'ss -tulpen | head -n 30',
      reason: '检查数据库监听端口',
      target: 'db-01',
    });

    const candidates: AssistantExecTargetCandidate[] = [
      { sessionId: 's-1', generation: 1, host: '10.0.1.10', port: 22, name: 'web-01', username: 'ops' },
      { sessionId: 's-2', generation: 1, host: '10.0.2.20', port: 22, name: 'db-01', username: 'ops' },
    ];
    expect(resolveAssistantExecTarget(proposal!, candidates, 's-1')?.sessionId).toBe('s-2');
    expect(resolveAssistantExecTarget({ target: '10.0.1.10:22' }, candidates, 's-2')?.sessionId).toBe('s-1');
    expect(resolveAssistantExecTarget({}, candidates, 's-2')?.sessionId).toBe('s-2');
    expect(assistantDiagnoseMaxSteps(1)).toBe(6);
    expect(assistantDiagnoseMaxSteps(3)).toBe(12);

    const formatted = formatAssistantExecOutputForModel({
      command: 'uptime',
      risk: 'read_only',
      exitCode: 0,
      stdout: 'load average: 0.12',
      stderr: '',
      truncated: false,
      durationMs: 35,
    }, 10_000, 'db-01 (10.0.2.20:22)');
    expect(formatted).toContain('Target: db-01 (10.0.2.20:22)');
  });
});
