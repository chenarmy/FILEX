import { describe, expect, it } from 'vitest';
import {
  ASSISTANT_SESSION_APPROVAL_LIMIT,
  assistantApprovalBindingKey,
  assistantExecPolicyRank,
  formatAssistantExecOutputForModel,
  isAssistantCommandRememberedInSession,
  looksLikeUnfulfilledDiagnosePromise,
  parseAssistantExecFence,
  parseAssistantExecRequest,
  rememberAssistantSessionCommand,
  shouldAutoRunAssistantCommand,
  stripAssistantExecFence,
} from '@/domain/assistantExec';

describe('assistant diagnostic execution protocol', () => {
  it('parses a valid filex-exec-v1 JSON fence and strips it from visible markdown', () => {
    const content = [
      '我将先检查 CPU 占用最高的进程。',
      '```filex-exec-v1',
      '{"command":"ps aux --sort=-%cpu | head -n 15","reason":"定位高 CPU 进程"}',
      '```',
    ].join('\n');

    expect(parseAssistantExecRequest(content)).toEqual({
      command: 'ps aux --sort=-%cpu | head -n 15',
      reason: '定位高 CPU 进程',
    });
    expect(stripAssistantExecFence(content)).toBe('我将先检查 CPU 占用最高的进程。');
  });

  it('rejects malformed JSON, missing commands, and unsafe control characters', () => {
    expect(parseAssistantExecRequest('plain text without fence')).toBeNull();
    expect(parseAssistantExecRequest('```filex-exec-v1\n{"reason":"no cmd"}\n```')).toBeNull();
    expect(parseAssistantExecRequest('```filex-exec-v1\n{"command":"ps\u0000aux"}\n```')).toBeNull();
    expect(parseAssistantExecRequest('```filex-exec-v1\nnot-json\n```')).toBeNull();

    expect(parseAssistantExecFence('plain text')).toEqual({ kind: 'none' });
    expect(parseAssistantExecFence('```filex-exec-v1\n{"command":"ls -la"')).toEqual({
      kind: 'malformed',
      reason: 'unclosed_fence',
    });
    expect(parseAssistantExecFence('```filex-exec-v1\nnot-json\n```')).toEqual({
      kind: 'malformed',
      reason: 'invalid_json',
    });
    expect(parseAssistantExecFence('```filex-exec-v1\n{"reason":"missing"}\n```')).toEqual({
      kind: 'malformed',
      reason: 'invalid_schema',
    });
    expect(parseAssistantExecFence('```filex-exec-v1\n{"command":"ps\u0000aux"}\n```')).toEqual({
      kind: 'malformed',
      reason: 'invalid_json',
    });
    expect(parseAssistantExecFence('```filex-exec-v1\n{"command":"ps\\u0000aux"}\n```')).toEqual({
      kind: 'malformed',
      reason: 'unsafe_or_oversized',
    });
    expect(parseAssistantExecFence(`\`\`\`filex-exec-v1\n{"command":"${'a'.repeat(2_001)}"}\n\`\`\``)).toEqual({
      kind: 'malformed',
      reason: 'unsafe_or_oversized',
    });
  });

  it('repairs common unescaped shell backslashes, raw newlines, trailing commas, and fence spacing', () => {
    const withShellRegex = [
      '再做一轮检查：',
      '``` filex-exec-v1 json',
      '{"command":"ss -tlnp | grep -E \':(1883|8080)\\s\' | awk \'{print $1}\'","reason":"检查端口",}',
      '```',
    ].join('\n');
    // Construct a literal invalid JSON escape `\s` (single backslash before `s`).
    const invalidEscapeFence = '```filex-exec-v1\n{"command":"ss -tlnp | grep -E \':(1883|8080)\\s\'","reason":"检查端口"}\n```'
      .replace('\\\\s', '\\s');
    const rawNewlineFence = '```filex-exec-v1\n{"command":"echo a\necho b","reason":"两行检查",}\n```';

    expect(parseAssistantExecRequest(withShellRegex)).toEqual({
      command: "ss -tlnp | grep -E ':(1883|8080)\\s' | awk '{print $1}'",
      reason: '检查端口',
    });
    expect(parseAssistantExecRequest(invalidEscapeFence)).toEqual({
      command: "ss -tlnp | grep -E ':(1883|8080)\\s'",
      reason: '检查端口',
    });
    expect(parseAssistantExecRequest(rawNewlineFence)).toEqual({
      command: 'echo a\necho b',
      reason: '两行检查',
    });
    expect(stripAssistantExecFence(withShellRegex)).toBe('再做一轮检查：');
  });

  it('detects unfulfilled diagnose promises without false positives on final diagnoses', () => {
    expect(looksLikeUnfulfilledDiagnosePromise(
      '第一轮结果显示没有 Docker 和相关进程。我再做一轮只读检查：确认主机身份与运行时间、全部监听端口、是否存在安装目录、unit 文件以及 Java/Erlang 进程。',
    )).toBe(true);
    expect(looksLikeUnfulfilledDiagnosePromise('Let me inspect the listening ports and systemd units next.')).toBe(true);
    expect(looksLikeUnfulfilledDiagnosePromise('下面我将检查服务状态：')).toBe(true);

    expect(looksLikeUnfulfilledDiagnosePromise(
      '根因分析：当前主机未安装 EMQX 与 ThingsBoard，建议确认目标服务器 IP 是否正确。',
    )).toBe(false);
    expect(looksLikeUnfulfilledDiagnosePromise(
      '## 排查结论\n服务运行正常，无需进一步操作。',
    )).toBe(false);
    expect(looksLikeUnfulfilledDiagnosePromise(
      '建议你接下来检查防火墙规则和反向代理配置。',
    )).toBe(false);
  });

  it('formats execution results with exit code, stdout, stderr, and truncation notices', () => {
    const formatted = formatAssistantExecOutputForModel({
      command: 'free -h',
      risk: 'read_only',
      exitCode: 0,
      stdout: 'Mem: 3.6Gi total, 2.5Gi used',
      stderr: '',
      truncated: true,
      durationMs: 142,
    });
    expect(formatted).toContain('Command: free -h');
    expect(formatted).toContain('Exit code: 0');
    expect(formatted).toContain('truncated');
    expect(formatted).toContain('Mem: 3.6Gi total, 2.5Gi used');
  });

  it('scopes session-remembered command approvals strictly to session generation, host, port, and risk tier', () => {
    const target = { sessionId: 'sess-1', generation: 3, host: '10.0.0.10', port: 22 };
    const bindingKey = assistantApprovalBindingKey(target);
    let approved = rememberAssistantSessionCommand([], '  systemctl reload nginx  ');
    approved = rememberAssistantSessionCommand(approved, 'systemctl reload nginx');
    expect(approved).toEqual(['systemctl reload nginx']);

    // Exact match within the same target generation and requires_confirmation risk tier.
    expect(isAssistantCommandRememberedInSession(
      bindingKey,
      target,
      approved,
      'requires_confirmation',
      'systemctl reload nginx',
    )).toBe(true);

    // Different command does not match.
    expect(isAssistantCommandRememberedInSession(
      bindingKey,
      target,
      approved,
      'requires_confirmation',
      'systemctl restart nginx',
    )).toBe(false);

    // Destructive and blocked tiers are never auto-approved from session memory.
    expect(isAssistantCommandRememberedInSession(
      bindingKey,
      target,
      approved,
      'destructive',
      'systemctl reload nginx',
    )).toBe(false);
    expect(isAssistantCommandRememberedInSession(
      bindingKey,
      target,
      approved,
      'blocked',
      'systemctl reload nginx',
    )).toBe(false);

    // Changing generation, sessionId, host, or port invalidates remembered approvals.
    expect(isAssistantCommandRememberedInSession(
      bindingKey,
      { ...target, generation: 4 },
      approved,
      'requires_confirmation',
      'systemctl reload nginx',
    )).toBe(false);
    expect(isAssistantCommandRememberedInSession(
      bindingKey,
      { ...target, sessionId: 'sess-2' },
      approved,
      'requires_confirmation',
      'systemctl reload nginx',
    )).toBe(false);
    expect(isAssistantCommandRememberedInSession(
      bindingKey,
      { ...target, host: '10.0.0.11' },
      approved,
      'requires_confirmation',
      'systemctl reload nginx',
    )).toBe(false);
    expect(isAssistantCommandRememberedInSession(
      bindingKey,
      { ...target, port: 2222 },
      approved,
      'requires_confirmation',
      'systemctl reload nginx',
    )).toBe(false);
    expect(isAssistantCommandRememberedInSession(
      bindingKey,
      null,
      approved,
      'requires_confirmation',
      'systemctl reload nginx',
    )).toBe(false);
  });

  it('bounds remembered session approvals to the configured limit', () => {
    let approved: string[] = [];
    for (let index = 0; index < ASSISTANT_SESSION_APPROVAL_LIMIT + 5; index += 1) {
      approved = rememberAssistantSessionCommand(approved, `cmd-${index}`);
    }
    expect(approved).toHaveLength(ASSISTANT_SESSION_APPROVAL_LIMIT);
    expect(approved[0]).toBe('cmd-5');
    expect(approved[approved.length - 1]).toBe(`cmd-${ASSISTANT_SESSION_APPROVAL_LIMIT + 4}`);
  });

  it('enforces the 3-tier assistant execution policy across risk classes', () => {
    expect(assistantExecPolicyRank('read_only')).toBe(0);
    expect(assistantExecPolicyRank('non_destructive')).toBe(1);
    expect(assistantExecPolicyRank('full_access')).toBe(2);

    // read_only policy
    expect(shouldAutoRunAssistantCommand('read_only', 'read_only', true)).toBe(true);
    expect(shouldAutoRunAssistantCommand('read_only', 'read_only', false)).toBe(false);
    expect(shouldAutoRunAssistantCommand('requires_confirmation', 'read_only', true)).toBe(false);
    expect(shouldAutoRunAssistantCommand('destructive', 'read_only', true)).toBe(false);
    expect(shouldAutoRunAssistantCommand('blocked', 'read_only', true)).toBe(false);

    // non_destructive policy
    expect(shouldAutoRunAssistantCommand('read_only', 'non_destructive', false)).toBe(true);
    expect(shouldAutoRunAssistantCommand('requires_confirmation', 'non_destructive', false)).toBe(true);
    expect(shouldAutoRunAssistantCommand('destructive', 'non_destructive', true)).toBe(false);
    expect(shouldAutoRunAssistantCommand('blocked', 'non_destructive', true)).toBe(false);

    // full_access policy
    expect(shouldAutoRunAssistantCommand('read_only', 'full_access', false)).toBe(true);
    expect(shouldAutoRunAssistantCommand('requires_confirmation', 'full_access', false)).toBe(true);
    expect(shouldAutoRunAssistantCommand('destructive', 'full_access', false)).toBe(true);
    expect(shouldAutoRunAssistantCommand('blocked', 'full_access', true)).toBe(false);
  });
});
