import { defineStore } from 'pinia';
import { ref } from 'vue';
import type { LocalShellKind } from '@/types/contracts';

const STORAGE_KEY = 'filex.localTerminalProfiles.v1';

export interface LocalTerminalProfile {
  id: string;
  name: string;
  group: string;
  shellKind: LocalShellKind | null;
  workingDirectory: string | null;
  tags: string[];
  favorite: boolean;
}

export interface SaveLocalTerminalProfileInput {
  name: string;
  group: string;
  shellKind: LocalShellKind | null;
  workingDirectory: string | null;
  tags: string[];
  favorite?: boolean;
}

function readPersisted(): LocalTerminalProfile[] {
  if (typeof window === 'undefined') return [];
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) return [];
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed.filter((item): item is LocalTerminalProfile => (
      typeof item === 'object'
      && item !== null
      && typeof (item as LocalTerminalProfile).id === 'string'
      && typeof (item as LocalTerminalProfile).name === 'string'
      && typeof (item as LocalTerminalProfile).group === 'string'
    ));
  } catch {
    return [];
  }
}

function writePersisted(items: LocalTerminalProfile[]): void {
  if (typeof window === 'undefined') return;
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(items));
  } catch {
    // Ignore storage quota failures.
  }
}

function generateId(): string {
  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
    return `local-${crypto.randomUUID()}`;
  }
  return `local-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
}

export const useLocalTerminalsStore = defineStore('localTerminals', () => {
  const profiles = ref<LocalTerminalProfile[]>([]);
  const lastError = ref<string | null>(null);

  function load(): void {
    profiles.value = readPersisted();
  }

  function createProfile(input: SaveLocalTerminalProfileInput): LocalTerminalProfile | null {
    const name = input.name.trim();
    if (name.length < 1) {
      lastError.value = 'profile.nameTooShort';
      return null;
    }
    lastError.value = null;
    const created: LocalTerminalProfile = {
      id: generateId(),
      name,
      group: input.group.trim() || '未分组',
      shellKind: input.shellKind ?? null,
      workingDirectory: input.workingDirectory?.trim() || null,
      tags: [...input.tags],
      favorite: Boolean(input.favorite),
    };
    profiles.value = [...profiles.value, created];
    writePersisted(profiles.value);
    return created;
  }

  function updateProfile(id: string, input: SaveLocalTerminalProfileInput): LocalTerminalProfile | null {
    const existing = profiles.value.find((item) => item.id === id);
    if (!existing) return null;
    const name = input.name.trim();
    if (name.length < 1) {
      lastError.value = 'profile.nameTooShort';
      return null;
    }
    lastError.value = null;
    const updated: LocalTerminalProfile = {
      id,
      name,
      group: input.group.trim() || '未分组',
      shellKind: input.shellKind ?? null,
      workingDirectory: input.workingDirectory?.trim() || null,
      tags: [...input.tags],
      favorite: input.favorite ?? existing.favorite,
    };
    profiles.value = profiles.value.map((item) => (item.id === id ? updated : item));
    writePersisted(profiles.value);
    return updated;
  }

  function removeProfile(id: string): boolean {
    const before = profiles.value.length;
    profiles.value = profiles.value.filter((item) => item.id !== id);
    if (profiles.value.length === before) return false;
    writePersisted(profiles.value);
    return true;
  }

  return {
    profiles,
    lastError,
    load,
    createProfile,
    updateProfile,
    removeProfile,
  };
});
