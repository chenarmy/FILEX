import { beforeEach, describe, expect, it } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { useRemoteDesktopStore } from '@/stores/remoteDesktop';
import { useProtocolsStore } from '@/stores/protocols';
import { enUS } from '@/i18n/locales/en-US';
import { zhCN } from '@/i18n/locales/zh-CN';

describe('Phase 7 & Phase 8 multi-protocol stores and i18n parity', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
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
});
