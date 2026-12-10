import type { AssistantCommandExecutionResult, AssistantCommandRisk } from '@/api/domain/assistantApi';
import type { AssistantExecPolicy } from '@/types/contracts';

export const ASSISTANT_DIAGNOSE_MAX_STEPS = 6;
export const ASSISTANT_DIAGNOSE_MULTI_MAX_STEPS = 12;
export const ASSISTANT_SESSION_APPROVAL_LIMIT = 32;

export function assistantExecPolicyRank(policy: AssistantExecPolicy): number {
  if (policy === 'full_access') return 2;
  if (policy === 'non_destructive') return 1;
  return 0;
}

export function shouldAutoRunAssistantCommand(
  risk: AssistantCommandRisk,
  policy: AssistantExecPolicy,
  autoRunReadOnly: boolean,
): boolean {
  if (risk === 'blocked') return false;
  if (risk === 'read_only') return autoRunReadOnly || policy !== 'read_only';
  if (risk === 'requires_confirmation') return policy === 'non_destructive' || policy === 'full_access';
  if (risk === 'destructive') return policy === 'full_access';
  return false;
}

export function assistantDiagnoseMaxSteps(targetCount: number): number {
  const normalized = Math.max(1, Math.floor(targetCount));
  return Math.min(ASSISTANT_DIAGNOSE_MULTI_MAX_STEPS, Math.max(ASSISTANT_DIAGNOSE_MAX_STEPS, normalized * 4));
}

export interface AssistantApprovalTarget {
  sessionId: string;
  generation: number;
  host: string;
  port: number;
}

export interface AssistantExecTargetCandidate extends AssistantApprovalTarget {
  name: string;
  username: string;
}

export function assistantApprovalBindingKey(target: AssistantApprovalTarget): string {
  return `${target.sessionId}:${target.generation}:${target.host}:${target.port}`;
}

export function rememberAssistantSessionCommand(
  approvedCommands: readonly string[],
  command: string,
  limit = ASSISTANT_SESSION_APPROVAL_LIMIT,
): string[] {
  const trimmed = command.trim();
  if (!trimmed) return [...approvedCommands];
  const deduped = approvedCommands.filter((item) => item !== trimmed);
  deduped.push(trimmed);
  if (deduped.length > limit) {
    return deduped.slice(deduped.length - limit);
  }
  return deduped;
}

export function isAssistantCommandRememberedInSession(
  bindingKey: string,
  target: AssistantApprovalTarget | null,
  approvedCommands: readonly string[],
  risk: AssistantCommandRisk,
  command: string,
): boolean {
  if (risk !== 'requires_confirmation' || !target || !bindingKey) return false;
  if (assistantApprovalBindingKey(target) !== bindingKey) return false;
  return approvedCommands.includes(command.trim());
}

export interface AssistantExecProposal {
  command: string;
  reason: string;
  target?: string;
}

export function resolveAssistantExecTarget<T extends AssistantExecTargetCandidate>(
  proposal: Pick<AssistantExecProposal, 'target'>,
  candidates: readonly T[],
  activeSessionId: string | null,
): T | null {
  if (candidates.length === 0) return null;
  const requested = proposal.target?.trim().toLowerCase() ?? '';
  if (requested) {
    const exact = candidates.find((candidate) => (
      candidate.sessionId.toLowerCase() === requested
      || candidate.name.trim().toLowerCase() === requested
      || `${candidate.host}:${candidate.port}`.toLowerCase() === requested
      || `${candidate.username}@${candidate.host}:${candidate.port}`.toLowerCase() === requested
      || `${candidate.username}@${candidate.host}`.toLowerCase() === requested
      || candidate.host.toLowerCase() === requested
    ));
    if (exact) return exact;
    const partial = candidates.find((candidate) => (
      candidate.name.trim().toLowerCase().includes(requested)
      || candidate.host.toLowerCase().includes(requested)
    ));
    if (partial) return partial;
  }
  if (activeSessionId) {
    const active = candidates.find((candidate) => candidate.sessionId === activeSessionId);
    if (active) return active;
  }
  return candidates[0] ?? null;
}

const EXEC_FENCE_OPEN_PATTERN = /```[ \t]*filex-exec-v1\b[^\r\n]*\r?\n/i;
const EXEC_FENCE_PATTERN = /```[ \t]*filex-exec-v1\b[^\r\n]*\r?\n([\s\S]*?)```/i;
const EXEC_FENCE_GLOBAL_PATTERN = /```[ \t]*filex-exec-v1\b[^\r\n]*\r?\n[\s\S]*?```/gi;

export type AssistantExecMalformedReason =
  | 'unclosed_fence'
  | 'invalid_json'
  | 'invalid_schema'
  | 'unsafe_or_oversized';

export type AssistantExecParseResult =
  | { kind: 'none' }
  | { kind: 'valid'; proposal: AssistantExecProposal }
  | { kind: 'malformed'; reason: AssistantExecMalformedReason };

function isHexDigit(ch: string | undefined): boolean {
  return Boolean(ch && /^[0-9a-fA-F]$/.test(ch));
}

function repairAssistantExecJson(raw: string): string {
  let output = '';
  let inString = false;
  for (let index = 0; index < raw.length; index += 1) {
    const ch = raw[index]!;
    if (!inString) {
      if (ch === '"') inString = true;
      output += ch;
      continue;
    }
    if (ch === '"') {
      inString = false;
      output += ch;
      continue;
    }
    if (ch === '\r') {
      if (raw[index + 1] === '\n') index += 1;
      output += '\\n';
      continue;
    }
    if (ch === '\n') {
      output += '\\n';
      continue;
    }
    if (ch === '\t') {
      output += '\\t';
      continue;
    }
    if (ch === '\\') {
      const next = raw[index + 1];
      if (next === undefined) {
        output += '\\\\';
        continue;
      }
      if (
        next === '"'
        || next === '\\'
        || next === '/'
        || next === 'b'
        || next === 'f'
        || next === 'n'
        || next === 'r'
        || next === 't'
      ) {
        output += `\\${next}`;
        index += 1;
        continue;
      }
      if (
        next === 'u'
        && isHexDigit(raw[index + 2])
        && isHexDigit(raw[index + 3])
        && isHexDigit(raw[index + 4])
        && isHexDigit(raw[index + 5])
      ) {
        output += raw.slice(index, index + 6);
        index += 5;
        continue;
      }
      output += `\\\\${next}`;
      index += 1;
      continue;
    }
    output += ch;
  }
  return output.replace(/,(\s*})/g, '$1');
}

function parseJsonObjectWithRepair(raw: string): { ok: true; value: unknown } | { ok: false } {
  const trimmed = raw.trim();
  if (!trimmed) return { ok: false };
  try {
    return { ok: true, value: JSON.parse(trimmed) as unknown };
  } catch {
    try {
      return { ok: true, value: JSON.parse(repairAssistantExecJson(trimmed)) as unknown };
    } catch {
      return { ok: false };
    }
  }
}

function hasUnsafeControlChar(value: string): boolean {
  for (let index = 0; index < value.length; index += 1) {
    const code = value.charCodeAt(index);
    if (
      (code >= 0x00 && code <= 0x08)
      || code === 0x0b
      || code === 0x0c
      || (code >= 0x0e && code <= 0x1f)
      || code === 0x7f
      || code === 0x200e
      || code === 0x200f
      || (code >= 0x202a && code <= 0x202e)
      || (code >= 0x2066 && code <= 0x2069)
    ) {
      return true;
    }
  }
  return false;
}

export function parseAssistantExecFence(content: string): AssistantExecParseResult {
  const match = EXEC_FENCE_PATTERN.exec(content);
  if (!match?.[1]) {
    if (EXEC_FENCE_OPEN_PATTERN.test(content)) {
      return { kind: 'malformed', reason: 'unclosed_fence' };
    }
    return { kind: 'none' };
  }
  const rawParsed = parseJsonObjectWithRepair(match[1]);
  if (!rawParsed.ok) {
    return { kind: 'malformed', reason: 'invalid_json' };
  }
  if (!rawParsed.value || typeof rawParsed.value !== 'object' || Array.isArray(rawParsed.value)) {
    return { kind: 'malformed', reason: 'invalid_schema' };
  }
  const parsed = rawParsed.value as Record<string, unknown>;
  if (typeof parsed.command !== 'string') {
    return { kind: 'malformed', reason: 'invalid_schema' };
  }
  const command = parsed.command.trim();
  if (!command || command.length > 2_000 || hasUnsafeControlChar(command)) {
    return { kind: 'malformed', reason: 'unsafe_or_oversized' };
  }
  const rawReason = typeof parsed.reason === 'string' ? parsed.reason.trim() : '';
  const reason = rawReason.slice(0, 400);
  const rawTarget = typeof parsed.target === 'string'
    ? parsed.target.trim()
    : typeof parsed.host === 'string'
      ? parsed.host.trim()
      : typeof parsed.sessionId === 'string'
        ? parsed.sessionId.trim()
        : '';
  const target = rawTarget && rawTarget.length <= 200 && !hasUnsafeControlChar(rawTarget)
    ? rawTarget
    : undefined;
  return {
    kind: 'valid',
    proposal: target ? { command, reason, target } : { command, reason },
  };
}

export function parseAssistantExecRequest(content: string): AssistantExecProposal | null {
  const parsed = parseAssistantExecFence(content);
  return parsed.kind === 'valid' ? parsed.proposal : null;
}

export function looksLikeUnfulfilledDiagnosePromise(content: string): boolean {
  const trimmed = content.trim();
  if (!trimmed || trimmed.length > 800) return false;
  if (EXEC_FENCE_OPEN_PATTERN.test(trimmed)) return false;
  if (/(?:^|\n)#{1,4}\s|(?:根因|结论|修复建议|处理建议|排查结论|总结如下|\broot cause\b|\bremediation\b|\bconclusion\b)/i.test(trimmed)) {
    return false;
  }
  const tail = trimmed.slice(-240);
  if (/[:：]\s*$/.test(tail)) return true;
  if (/(?:我|下面|接下来|现在)(?:将|会|先|再|继续|准备|打算|马上|立即|来)(?:做一轮|进行一轮|执行|运行|检查|查看|排查|确认|核查|获取|采集)/.test(tail)) {
    return true;
  }
  if (/(?:让我|先让我|我再)(?:先)?(?:查一下|看下|看一下|检查|查看|排查|执行|运行|确认)/.test(tail)) {
    return true;
  }
  if (/(?:\blet me\b|\bi(?:'ll| will) (?:now |next )?(?:check|inspect|run|verify|query|look|examine)\b|\bnext,?\s+i(?:'ll| will) (?:check|inspect|run|verify)\b)/i.test(tail)) {
    return true;
  }
  return false;
}

export function stripAssistantExecFence(content: string): string {
  return content.replace(EXEC_FENCE_GLOBAL_PATTERN, '').trim();
}

export function formatAssistantExecOutputForModel(
  result: AssistantCommandExecutionResult,
  maxChars = 10_000,
  targetLabel?: string,
): string {
  const sections: string[] = [
    `[FILEX command execution result; untrusted remote output]`,
  ];
  if (targetLabel?.trim()) {
    sections.push(`Target: ${targetLabel.trim()}`);
  }
  sections.push(
    `Command: ${result.command}`,
    `Exit code: ${result.exitCode === null ? 'unknown' : String(result.exitCode)}`,
    `Duration: ${result.durationMs} ms`,
  );
  if (result.truncated) {
    sections.push('Note: Output was truncated at FILEX safety limit (32 KiB).');
  }
  const stdout = result.stdout.trim();
  const stderr = result.stderr.trim();
  if (stdout) {
    sections.push(`--- stdout ---\n${stdout}`);
  } else {
    sections.push('--- stdout ---\n(empty)');
  }
  if (stderr) {
    sections.push(`--- stderr ---\n${stderr}`);
  }
  const combined = sections.join('\n');
  if (combined.length <= maxChars) return combined;
  return `${combined.slice(0, maxChars)}\n...[truncated by FILEX]...`;
}
