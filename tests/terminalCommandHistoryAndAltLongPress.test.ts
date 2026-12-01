import { createPinia, setActivePinia } from 'pinia';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MAX_PROFILE_COMMAND_HISTORY_ENTRIES } from '@/domain/commandHistory';
import {
  createTerminalCommandTracker,
  extractSubmittedCommandFromPromptLine,
  looksLikeSensitivePrompt,
} from '@/domain/terminalCommandTracker';
import { ALT_LONG_PRESS_MS, createAltLongPressController } from '@/domain/terminalInteractions';
import { useSessionsStore } from '@/stores/sessions';
import type { SessionSummary } from '@/types/contracts';

function makeSession(id = 'sess-1'): SessionSummary {
  return {
    id,
    generation: 1,
    profileId: 'prof-1',
    sessionKind: 'ssh',
    capabilities: ['remote_shell', 'sftp'],
    state: 'connected',
    host: '10.0.0.10',
    port: 22,
    username: 'ops',
    lastError: null,
  };
}

describe('command history 30-item cap, terminal capture, and Alt long-press', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    localStorage.clear();
  });

  it('caps command history at 30 most recent records', async () => {
    expect(MAX_PROFILE_COMMAND_HISTORY_ENTRIES).toBe(30);
    const sessions = useSessionsStore();
    sessions.summaries = [makeSession('s-1')];
    sessions.activeSessionId = 's-1';

    for (let index = 1; index <= 36; index += 1) {
      await sessions.recordCommandHistory(`echo cmd-${index}`, 's-1');
    }
    expect(sessions.commandHistoryEntries).toHaveLength(30);
    expect(sessions.commandHistoryEntries[0]?.command).toBe('echo cmd-36');
    expect(sessions.commandHistoryEntries[29]?.command).toBe('echo cmd-7');
  });

  it('captures typed and tab-completed terminal commands while excluding passwords and alternate screens', () => {
    const tracker = createTerminalCommandTracker();

    // Plain typing with backspace
    expect(tracker.feed('docker pss\x7f\r')).toEqual(['docker ps']);

    // Ctrl+C cancels line
    expect(tracker.feed('rm -rf /tmp/foo\x03ls -la\r')).toEqual(['ls -la']);

    // Tab completion falls back to prompt line extraction
    expect(tracker.feed('cat /etc/ng\t\r', {
      readPromptLine: () => 'root@web-01:~# cat /etc/nginx/nginx.conf',
    })).toEqual(['cat /etc/nginx/nginx.conf']);

    // Alternate screen (vim/htop) produces no command history
    expect(tracker.feed(':wq\r', { isAlternateScreen: true })).toEqual([]);

    // Sensitive password prompts are never recorded
    expect(looksLikeSensitivePrompt('[sudo] password for ops:')).toBe(true);
    expect(looksLikeSensitivePrompt('Enter passphrase for key: ')).toBe(true);
    expect(tracker.feed('MySecretPassword\r', {
      readPromptLine: () => '[sudo] password for ops: ',
    })).toEqual([]);

    // Inline secret command is excluded
    expect(tracker.feed('export API_TOKEN=secret123\r')).toEqual([]);

    // Prompt extraction works for POSIX & PowerShell prompts
    expect(extractSubmittedCommandFromPromptLine('[ops@web-01 /srv]$ journalctl -u nginx -n 50')).toBe(
      'journalctl -u nginx -n 50',
    );
    expect(extractSubmittedCommandFromPromptLine('PS C:\\Users\\Admin> git status')).toBe('git status');
  });

  it('triggers Alt long-press only after sustained plain Alt hold and cancels on chords or early release', () => {
    vi.useFakeTimers();
    try {
      const onTrigger = vi.fn();
      const controller = createAltLongPressController({ onTrigger });

      // Quick tap does not trigger
      controller.handleKeydown({ key: 'Alt', repeat: false, ctrlKey: false, metaKey: false, shiftKey: false, altKey: true });
      vi.advanceTimersByTime(ALT_LONG_PRESS_MS - 100);
      expect(controller.handleKeyup({ key: 'Alt' })).toBe(false);
      vi.advanceTimersByTime(300);
      expect(onTrigger).not.toHaveBeenCalled();

      // Alt+Tab / Alt+C chord cancels trigger
      controller.handleKeydown({ key: 'Alt', repeat: false, ctrlKey: false, metaKey: false, shiftKey: false, altKey: true });
      vi.advanceTimersByTime(100);
      controller.handleKeydown({ key: 'c', repeat: false, ctrlKey: false, metaKey: false, shiftKey: false, altKey: true });
      vi.advanceTimersByTime(ALT_LONG_PRESS_MS + 100);
      expect(onTrigger).not.toHaveBeenCalled();
      controller.handleKeyup({ key: 'Alt' });

      // Sustained plain Alt hold triggers once and prevents default on keyup
      controller.handleKeydown({ key: 'Alt', repeat: false, ctrlKey: false, metaKey: false, shiftKey: false, altKey: true });
      vi.advanceTimersByTime(ALT_LONG_PRESS_MS);
      expect(onTrigger).toHaveBeenCalledTimes(1);
      const preventDefault = vi.fn();
      expect(controller.handleKeyup({ key: 'Alt', preventDefault })).toBe(true);
      expect(preventDefault).toHaveBeenCalledTimes(1);

      controller.dispose();
    } finally {
      vi.useRealTimers();
    }
  });
});
