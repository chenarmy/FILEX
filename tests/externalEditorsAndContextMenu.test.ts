import { createPinia, setActivePinia } from 'pinia';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { clampMenuPosition, computeSubmenuPosition } from '@/domain/contextMenuPosition';
import { t } from '@/i18n';
import type {
  ExternalEditorSession,
  ExternalEditorSyncResult,
  LocalFileEntry,
  OperationResult,
} from '@/types/contracts';

const mockApi = vi.hoisted(() => ({
  openRemoteFileInEditor: vi.fn<
    (sessionId: string, path: string, editorPath: string | null) => Promise<OperationResult<ExternalEditorSession>>
  >(),
  syncExternalEditor: vi.fn<
    (id: string) => Promise<OperationResult<ExternalEditorSyncResult>>
  >(),
  closeExternalEditor: vi.fn<(id: string) => Promise<OperationResult<void>>>(),
  inspectLocalEntry: vi.fn<(path: string) => Promise<OperationResult<LocalFileEntry>>>(),
  selectExternalEditorExecutable: vi.fn<(title: string) => Promise<OperationResult<string | null>>>(),
}));

vi.mock('@/api/domain/externalEditorApi', () => ({
  openRemoteFileInEditor: mockApi.openRemoteFileInEditor,
  syncExternalEditor: mockApi.syncExternalEditor,
  closeExternalEditor: mockApi.closeExternalEditor,
}));

vi.mock('@/api/domain/localFilesApi', () => ({
  inspectLocalEntry: mockApi.inspectLocalEntry,
}));

vi.mock('@/api/domain/filePickerApi', () => ({
  selectExternalEditorExecutable: mockApi.selectExternalEditorExecutable,
}));

import { useExternalEditorsStore } from '@/stores/externalEditors';
import { useSettingsStore } from '@/stores/settings';
import { useUiStore } from '@/stores/ui';

function makeEditorSession(overrides: Partial<ExternalEditorSession> = {}): ExternalEditorSession {
  return {
    id: 'ext-1',
    sessionId: 'sess-1',
    remotePath: '/etc/app/bootstrap-prod.yml',
    localPath: 'C:\\Users\\dev\\AppData\\Roaming\\dev.filex.workbench\\external-open\\filex-open-1.yml',
    localRevision: 'rev-1',
    remoteRevision: 'rev-1',
    bytes: 878,
    state: 'watching',
    lastSyncedAtMs: null,
    error: null,
    ...overrides,
  };
}

function makeLocalEntry(overrides: Partial<LocalFileEntry> = {}): LocalFileEntry {
  return {
    name: 'filex-open-1.yml',
    path: 'C:\\Users\\dev\\AppData\\Roaming\\dev.filex.workbench\\external-open\\filex-open-1.yml',
    isDirectory: false,
    isSymlink: false,
    symlinkTarget: null,
    size: 878,
    modifiedAtMs: 1_700_000_000_000,
    permissionsMode: null,
    ...overrides,
  };
}

describe('contextMenuPosition', () => {
  it('clamps root menu positions safely inside viewport margins', () => {
    expect(
      clampMenuPosition({ x: 100, y: 120 }, { width: 220, height: 320 }, { width: 1280, height: 800 }),
    ).toEqual({ x: 100, y: 120 });

    expect(
      clampMenuPosition({ x: 1200, y: 700 }, { width: 220, height: 320 }, { width: 1280, height: 800 }),
    ).toEqual({ x: 1054, y: 474 });

    expect(
      clampMenuPosition({ x: -20, y: 4 }, { width: 400, height: 900 }, { width: 320, height: 600 }, 6),
    ).toEqual({ x: 6, y: 6 });
  });

  it('places submenu on the right in LTR and flips left near the right edge', () => {
    expect(
      computeSubmenuPosition({
        menuRect: { left: 200, right: 412, top: 100, bottom: 500 },
        openerRect: { left: 204, right: 408, top: 160, bottom: 184 },
        submenuSize: { width: 200, height: 112 },
        viewport: { width: 1280, height: 800 },
      }),
    ).toEqual({ x: 409, y: 156 });

    expect(
      computeSubmenuPosition({
        menuRect: { left: 1000, right: 1212, top: 100, bottom: 500 },
        openerRect: { left: 1004, right: 1208, top: 160, bottom: 184 },
        submenuSize: { width: 200, height: 112 },
        viewport: { width: 1280, height: 800 },
      }),
    ).toEqual({ x: 803, y: 156 });
  });

  it('places submenu on the left in RTL and flips right near the left edge', () => {
    expect(
      computeSubmenuPosition({
        menuRect: { left: 600, right: 812, top: 100, bottom: 500 },
        openerRect: { left: 604, right: 808, top: 200, bottom: 224 },
        submenuSize: { width: 200, height: 112 },
        viewport: { width: 1280, height: 800 },
        rtl: true,
      }),
    ).toEqual({ x: 403, y: 196 });

    expect(
      computeSubmenuPosition({
        menuRect: { left: 20, right: 232, top: 100, bottom: 500 },
        openerRect: { left: 24, right: 228, top: 200, bottom: 224 },
        submenuSize: { width: 200, height: 112 },
        viewport: { width: 1280, height: 800 },
        rtl: true,
      }),
    ).toEqual({ x: 229, y: 196 });
  });

  it('clamps submenu vertically when opener is near the bottom edge or submenu is oversized', () => {
    expect(
      computeSubmenuPosition({
        menuRect: { left: 200, right: 412, top: 100, bottom: 780 },
        openerRect: { left: 204, right: 408, top: 740, bottom: 764 },
        submenuSize: { width: 200, height: 140 },
        viewport: { width: 1280, height: 800 },
      }),
    ).toEqual({ x: 409, y: 654 });

    expect(
      computeSubmenuPosition({
        menuRect: { left: 50, right: 250, top: 10, bottom: 400 },
        openerRect: { left: 54, right: 246, top: 20, bottom: 44 },
        submenuSize: { width: 320, height: 700 },
        viewport: { width: 300, height: 500 },
        margin: 6,
      }),
    ).toEqual({ x: 6, y: 6 });
  });
});

describe('useExternalEditorsStore.openRemote', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.clearAllMocks();
    mockApi.inspectLocalEntry.mockResolvedValue({
      ok: true,
      data: makeLocalEntry(),
      requestId: 'inspect-1',
    });
    mockApi.closeExternalEditor.mockResolvedValue({
      ok: true,
      data: undefined,
      requestId: 'close-1',
    });
    mockApi.syncExternalEditor.mockResolvedValue({
      ok: true,
      data: { session: makeEditorSession({ state: 'synced' }), uploaded: false },
      requestId: 'sync-1',
    });
  });

  it('re-launches an already watching or synced file without resetting observed file metadata', async () => {
    const settings = useSettingsStore();
    settings.value.textEditorPreference = 'external';
    settings.value.externalEditorPath = 'D:\\winc\\winc.exe';

    const initial = makeEditorSession({ state: 'watching' });
    const synced = makeEditorSession({ state: 'synced' });
    mockApi.openRemoteFileInEditor
      .mockResolvedValueOnce({ ok: true, data: initial, requestId: 'open-1' })
      .mockResolvedValueOnce({ ok: true, data: synced, requestId: 'open-2' });

    const store = useExternalEditorsStore();
    expect(await store.openRemote('sess-1', initial.remotePath, 'preference')).toBe(true);
    expect(mockApi.inspectLocalEntry).toHaveBeenCalledTimes(1);

    // Re-open the same file with winc.exe while session is already watching.
    expect(await store.openRemote('sess-1', initial.remotePath, 'external')).toBe(true);
    expect(mockApi.openRemoteFileInEditor).toHaveBeenCalledTimes(2);
    expect(mockApi.openRemoteFileInEditor).toHaveBeenNthCalledWith(
      2,
      'sess-1',
      initial.remotePath,
      'D:\\winc\\winc.exe',
    );
    // Must not re-baseline observed metadata on re-open so pending local edits still sync.
    expect(mockApi.inspectLocalEntry).toHaveBeenCalledTimes(1);
    expect(mockApi.closeExternalEditor).not.toHaveBeenCalled();
  });

  it('uses externalEditorPath in external mode even when preference is internal', async () => {
    const settings = useSettingsStore();
    settings.value.textEditorPreference = 'internal';
    settings.value.externalEditorPath = 'D:\\winc\\winc.exe';

    const session = makeEditorSession();
    mockApi.openRemoteFileInEditor.mockResolvedValueOnce({
      ok: true,
      data: session,
      requestId: 'open-1',
    });

    const store = useExternalEditorsStore();
    const ui = useUiStore();
    expect(await store.openRemote('sess-1', session.remotePath, 'external')).toBe(true);
    expect(mockApi.openRemoteFileInEditor).toHaveBeenCalledWith(
      'sess-1',
      session.remotePath,
      'D:\\winc\\winc.exe',
    );
    expect(ui.toast).toBe(t('externalEditor.opened', { name: 'bootstrap-prod.yml' }));
  });

  it('passes null editorPath in system mode and reports systemOpened notification', async () => {
    const settings = useSettingsStore();
    settings.value.externalEditorPath = 'D:\\winc\\winc.exe';

    const session = makeEditorSession();
    mockApi.openRemoteFileInEditor.mockResolvedValueOnce({
      ok: true,
      data: session,
      requestId: 'open-1',
    });

    const store = useExternalEditorsStore();
    const ui = useUiStore();
    expect(await store.openRemote('sess-1', session.remotePath, 'system')).toBe(true);
    expect(mockApi.openRemoteFileInEditor).toHaveBeenCalledWith(
      'sess-1',
      session.remotePath,
      null,
    );
    expect(ui.toast).toBe(t('externalEditor.systemOpened'));
  });

  it('closes a failed session before re-opening the file', async () => {
    const settings = useSettingsStore();
    settings.value.externalEditorPath = 'D:\\winc\\winc.exe';

    const failedSession = makeEditorSession({ id: 'ext-failed', state: 'failed' });
    const freshSession = makeEditorSession({ id: 'ext-fresh', state: 'watching' });

    const store = useExternalEditorsStore();
    store.sessions = [failedSession];
    mockApi.openRemoteFileInEditor.mockResolvedValueOnce({
      ok: true,
      data: freshSession,
      requestId: 'open-fresh',
    });

    expect(await store.openRemote('sess-1', failedSession.remotePath, 'external')).toBe(true);
    expect(mockApi.closeExternalEditor).toHaveBeenCalledWith('ext-failed');
    expect(mockApi.openRemoteFileInEditor).toHaveBeenCalledWith(
      'sess-1',
      failedSession.remotePath,
      'D:\\winc\\winc.exe',
    );
    expect(store.sessions.map((item) => item.id)).toEqual(['ext-fresh']);
  });
});
