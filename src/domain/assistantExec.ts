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

const EXEC_FENCE_PATTERN = /```filex-exec-v1[ \t]*\r?\n([\s\S]*?)```/i;
const EXEC_FENCE_GLOBAL_PATTERN = /```filex-exec-v1[ \t]*\r?\n[\s\S]*?```/gi;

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

export function parseAssistantExecRequest(content: string): AssistantExecProposal | null {
  const match = EXEC_FENCE_PATTERN.exec(content);
  if (!match?.[1]) return null;
  try {
    const parsed = JSON.parse(match[1].trim()) as Record<string, unknown>;
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return null;
    if (typeof parsed.command !== 'string') return null;
    const command = parsed.command.trim();
    if (!command || command.length > 2_000 || hasUnsafeControlChar(command)) return null;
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
    return target ? { command, reason, target } : { command, reason };
  } catch {
    return null;
  }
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
