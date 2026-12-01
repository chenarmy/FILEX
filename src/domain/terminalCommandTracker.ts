import { shouldExcludeCommandFromHistory } from '@/domain/commandHistory';

type EscapeState = 'none' | 'esc' | 'csi' | 'ss3' | 'osc' | 'osc_esc';

const SENSITIVE_PROMPT_PATTERN = /(?:password|passphrase|passwd|pin\s*code|verification\s*code|\botp\b|auth(?:entication)?\s*token|secret|enter\s+pin)(?:[^\r\n]{0,80})?[:：?]\s*$/i;

export function looksLikeSensitivePrompt(line: string | null | undefined): boolean {
  if (!line) return false;
  const trimmed = line.replace(/[\r\n]+$/, '').trim();
  if (!trimmed) return false;
  return SENSITIVE_PROMPT_PATTERN.test(trimmed);
}

export function extractSubmittedCommandFromPromptLine(line: string): string | null {
  const normalized = line.replace(/[\r\n]+$/, '').trimEnd();
  if (!normalized || looksLikeSensitivePrompt(normalized)) return null;
  // Common POSIX / PowerShell / cmd / starship prompts:
  // e.g. "root@host:~# ls -la", "[user@host /app]$ docker ps", "PS C:\Users> dir", "❯ git status"
  const match = /^(?:(?:PS\s+)?[A-Za-z]:\\[^>]*>|\[[^\]]+\][$#%>]|[^\s@]+@[^\s:]+:[^$#%>]*[$#%>]|.*?[$#%❯➜>])\s+(.+)$/.exec(normalized);
  const extracted = match?.[1]?.trim() ?? '';
  return extracted || null;
}

export interface TerminalCommandTracker {
  feed: (
    data: string,
    options?: {
      isAlternateScreen?: boolean;
      readPromptLine?: () => string | null;
    },
  ) => string[];
  reset: () => void;
}

export function createTerminalCommandTracker(): TerminalCommandTracker {
  let buffer = '';
  let tainted = false;
  let escapeState: EscapeState = 'none';

  function reset(): void {
    buffer = '';
    tainted = false;
    escapeState = 'none';
  }

  function feed(
    data: string,
    options?: {
      isAlternateScreen?: boolean;
      readPromptLine?: () => string | null;
    },
  ): string[] {
    if (options?.isAlternateScreen) {
      reset();
      return [];
    }

    const submitted: string[] = [];
    for (const character of data) {
      if (escapeState === 'esc') {
        tainted = true;
        if (character === '[') escapeState = 'csi';
        else if (character === 'O') escapeState = 'ss3';
        else if (character === ']') escapeState = 'osc';
        else escapeState = 'none';
        continue;
      }
      if (escapeState === 'csi') {
        if (character >= '@' && character <= '~') escapeState = 'none';
        continue;
      }
      if (escapeState === 'ss3') {
        escapeState = 'none';
        continue;
      }
      if (escapeState === 'osc') {
        if (character === '\x07') escapeState = 'none';
        else if (character === '\x1b') escapeState = 'osc_esc';
        continue;
      }
      if (escapeState === 'osc_esc') {
        escapeState = character === '\\' ? 'none' : 'osc';
        continue;
      }

      if (character === '\r' || character === '\n') {
        const raw = buffer;
        const wasTainted = tainted;
        buffer = '';
        tainted = false;
        const promptLine = options?.readPromptLine?.() ?? null;
        if (looksLikeSensitivePrompt(promptLine)) {
          continue;
        }
        let candidate = '';
        if (!wasTainted) {
          candidate = raw.trim();
        } else if (promptLine) {
          candidate = extractSubmittedCommandFromPromptLine(promptLine) ?? '';
        }
        if (candidate && !shouldExcludeCommandFromHistory(candidate)) {
          submitted.push(candidate);
        }
        continue;
      }
      if (character === '\x03' || character === '\x15') {
        buffer = '';
        tainted = false;
        continue;
      }
      if (character === '\x1b') {
        tainted = true;
        escapeState = 'esc';
        continue;
      }
      if (character === '\t' || character === '\x17') {
        tainted = true;
        continue;
      }
      if (character === '\x7f' || character === '\x08') {
        if (!tainted) buffer = buffer.slice(0, -1);
        continue;
      }
      if (character < ' ') {
        tainted = true;
        continue;
      }
      if (!tainted && buffer.length < 4_096) {
        buffer += character;
      }
    }
    return submitted;
  }

  return { feed, reset };
}
