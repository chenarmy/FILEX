import { beforeEach, describe, expect, it } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { useLocalTerminalsStore } from '@/stores/localTerminals';
import { useRemoteDesktopStore } from '@/stores/remoteDesktop';
import { useProtocolsStore } from '@/stores/protocols';
import { buildUnifiedConnectionItems, filterUnifiedConnections } from '@/domain/unifiedConnections';
import { enUS } from '@/i18n/locales/en-US';
import { zhCN } from '@/i18n/locales/zh-CN';

describe('Phase 7 & Phase 8 multi-protocol stores and i18n parity', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    window.localStorage.clear();
  });

  it('keeps en-US and zh-CN locale keys strictly synchronized', () => {
    const enKeys = Object.keys(enUS).sort();
    const zhKeys = Object.keys(zhCN).sort();
    expect(enKeys).toEqual(zhKeys);
  });

  it('provides safe browser-mode defaults for remoteDesktop store', async () => {
    const store = useRemoteDesktopStore();
    await store.loadProfiles();
    expect(store.profiles).toEqual([]);
    store.setScaleMode('sess-1', 'actual');
    expect(store.scaleModeBySession['sess-1']).toBe('actual');
    const created = await store.createProfile({
      name: 'Lab VNC',
      group: 'Lab',
      protocol: 'vnc',
      host: '127.0.0.1',
      port: 5900,
      username: '',
      allowInsecureDirect: false,
      clipboardSync: false,
      width: 1280,
      height: 800,
      tags: [],
    });
    expect(created).toBeNull();
    expect(store.lastError).toBe('errors.sshDesktopOnly');
  });

  it('provides safe browser-mode defaults for protocols store', async () => {
    const store = useProtocolsStore();
    await store.loadAll();
    expect(store.ftpProfiles).toEqual([]);
    expect(store.telnetProfiles).toEqual([]);
    expect(store.serialProfiles).toEqual([]);
    expect(store.serialPorts).toEqual([]);
  });

  it('persists local terminal presets and filters unified multi-protocol connections by type', () => {
    const localStore = useLocalTerminalsStore();
    const saved = localStore.createProfile({
      name: 'Workspace PowerShell',
      group: 'Dev',
      shellKind: 'windows_power_shell',
      workingDirectory: 'I:\\FILEX',
      tags: ['local'],
    });
    expect(saved).not.toBeNull();
    localStore.load();
    expect(localStore.profiles).toHaveLength(1);

    const unified = buildUnifiedConnectionItems({
      sshProfiles: [],
      remoteDesktopProfiles: [
        {
          id: 'rd-1',
          name: 'Prod VNC',
          group: 'Ops',
          protocol: 'vnc',
          host: '127.0.0.1',
          port: 5900,
          username: '',
          domain: null,
          sshRelayProfileId: 'ssh-1',
          proxyProfileId: null,
          allowInsecureDirect: false,
          clipboardSync: false,
          width: 1280,
          height: 800,
          tags: ['desktop'],
          favorite: true,
          lastUsedAt: null,
        },
      ],
      ftpProfiles: [
        {
          id: 'ftp-1',
          name: 'Release FTPS',
          group: 'Ops',
          host: 'files.example.com',
          port: 21,
          username: 'deploy',
          securityMode: 'explicit_tls',
          passiveMode: true,
          proxyProfileId: null,
          tags: [],
          favorite: false,
          lastUsedAt: null,
        },
      ],
      telnetProfiles: [],
      serialProfiles: [],
      localProfiles: localStore.profiles,
      serialBadgeLabel: 'Serial',
      localBadgeLabel: 'Local',
      localDefaultSubtitle: 'Default shell',
    });

    expect(unified).toHaveLength(3);
    expect(unified.map((item) => item.iconKind)).toEqual(['vnc', 'ftps', 'local']);
    expect(filterUnifiedConnections(unified, '', false, 'vnc')).toHaveLength(1);
    expect(filterUnifiedConnections(unified, '', false, 'local')[0]?.name).toBe('Workspace PowerShell');
    expect(filterUnifiedConnections(unified, '', true, 'all')).toHaveLength(1);
  });
});
