<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { ArrowUp, Folder, FolderPlus, File, Power, RefreshCw, ShieldAlert, ShieldCheck, Trash2 } from 'lucide-vue-next';
import { t } from '@/i18n';
import { useProtocolsStore } from '@/stores/protocols';
import { useSessionsStore } from '@/stores/sessions';
import { useUiStore } from '@/stores/ui';
import type { RemoteFileEntry, SessionSummary } from '@/types/contracts';

const props = defineProps<{
  session: SessionSummary;
}>();

const protocols = useProtocolsStore();
const sessions = useSessionsStore();
const ui = useUiStore();

const pathInput = ref('/');
const newFolderName = ref('');
const showNewFolder = ref(false);

const currentPath = computed(() => protocols.ftpPathBySession[props.session.id] ?? '/');
const entries = computed(() => protocols.ftpEntriesBySession[props.session.id] ?? []);
const isPlainInsecure = computed(() => props.session.sessionKind === 'ftp');

watch(currentPath, (next) => {
  pathInput.value = next;
}, { immediate: true });

async function navigate(targetPath: string): Promise<void> {
  const normalized = targetPath.trim() || '/';
  await protocols.loadFtpDir(props.session.id, normalized);
}

async function navigateUp(): Promise<void> {
  const parts = currentPath.value.split('/').filter(Boolean);
  parts.pop();
  await navigate(`/${parts.join('/')}`);
}

async function createFolder(): Promise<void> {
  const name = newFolderName.value.trim();
  if (!name) return;
  const base = currentPath.value.replace(/\/+$/, '');
  const full = `${base}/${name}`;
  if (await protocols.mkdirFtp(props.session.id, full)) {
    newFolderName.value = '';
    showNewFolder.value = false;
    await navigate(currentPath.value);
  }
}

async function deleteEntry(entry: RemoteFileEntry): Promise<void> {
  const accepted = await ui.confirm({
    title: t('protocols.ftpDeleteTitle'),
    message: t('protocols.ftpDeleteConfirm', { path: entry.path }),
    confirmLabel: t('common.delete'),
    danger: true,
  });
  if (!accepted) return;
  if (await protocols.removeFtpEntry(props.session.id, entry.path, entry.isDirectory)) {
    await navigate(currentPath.value);
  }
}

async function disconnect(): Promise<void> {
  await protocols.disconnectFtp(props.session.id);
  sessions.removeLocalOnlySession(props.session.id);
}
</script>

<template>
  <section class="ftp-workspace" :aria-label="t('protocols.ftpWorkspaceTitle')">
    <header class="ftp-header">
      <div class="ftp-header-left">
        <span class="ftp-badge" :class="{ insecure: isPlainInsecure }">
          <ShieldAlert v-if="isPlainInsecure" :size="12" />
          <ShieldCheck v-else :size="12" />
          {{ isPlainInsecure ? t('protocols.ftpPlainBadge') : t('protocols.ftpsTlsBadge') }}
        </span>
        <strong>{{ session.username }}@{{ session.host }}:{{ session.port }}</strong>
      </div>
      <div class="ftp-header-actions">
        <button type="button" class="icon-button" :title="t('files.up')" @click="navigateUp"><ArrowUp :size="13" /></button>
        <button type="button" class="icon-button" :title="t('common.refresh')" @click="navigate(currentPath)"><RefreshCw :size="13" /></button>
        <button type="button" class="icon-button" :title="t('files.newFolder')" @click="showNewFolder = !showNewFolder"><FolderPlus :size="13" /></button>
        <button type="button" class="button compact danger" @click="disconnect"><Power :size="12" />{{ t('remoteDesktop.disconnect') }}</button>
      </div>
    </header>

    <p v-if="isPlainInsecure" class="ftp-insecure-banner" role="alert">
      <ShieldAlert :size="13" />{{ t('protocols.ftpPlainWarningBanner') }}
    </p>

    <div class="ftp-path-bar">
      <input v-model="pathInput" spellcheck="false" @keydown.enter="navigate(pathInput)">
      <button type="button" class="button compact" @click="navigate(pathInput)">{{ t('common.open') }}</button>
    </div>

    <div v-if="showNewFolder" class="ftp-path-bar">
      <input v-model="newFolderName" :placeholder="t('files.newFolder')" @keydown.enter="createFolder">
      <button type="button" class="button primary compact" @click="createFolder">{{ t('common.create') }}</button>
    </div>

    <p v-if="protocols.lastError" class="form-error" role="alert">{{ t(protocols.lastError as Parameters<typeof t>[0]) }}</p>

    <div class="ftp-table-wrap">
      <table class="ftp-table">
        <thead>
          <tr>
            <th>{{ t('files.name') }}</th>
            <th>{{ t('files.size') }}</th>
            <th>{{ t('files.permissions') }}</th>
            <th />
          </tr>
        </thead>
        <tbody>
          <tr v-if="entries.length === 0">
            <td colspan="4" class="ftp-empty">{{ t('files.empty') }}</td>
          </tr>
          <tr v-for="entry in entries" :key="entry.path" @dblclick="entry.isDirectory && navigate(entry.path)">
            <td>
              <button v-if="entry.isDirectory" type="button" class="ftp-link" @click="navigate(entry.path)">
                <Folder :size="13" />{{ entry.name }}
              </button>
              <span v-else class="ftp-file"><File :size="13" />{{ entry.name }}</span>
            </td>
            <td class="mono">{{ entry.size != null ? `${entry.size} B` : '—' }}</td>
            <td class="mono">{{ entry.permissionsMode != null ? entry.permissionsMode.toString(8).padStart(3, '0') : '—' }}</td>
            <td class="ftp-row-actions">
              <button type="button" class="icon-button danger" :aria-label="t('common.delete')" @click="deleteEntry(entry)">
                <Trash2 :size="12" />
              </button>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
  </section>
</template>

<style scoped>
.ftp-workspace {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
  background: var(--background);
}
.ftp-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 6px 10px;
  border-bottom: 1px solid var(--border);
  background: var(--card);
}
.ftp-header-left,
.ftp-header-actions {
  display: flex;
  align-items: center;
  gap: 6px;
}
.ftp-badge {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 11px;
  font-weight: 600;
  padding: 2px 7px;
  border-radius: 3px;
  background: color-mix(in srgb, #10b981 18%, transparent);
  color: #10b981;
}
.ftp-badge.insecure {
  background: color-mix(in srgb, var(--destructive) 18%, transparent);
  color: var(--destructive);
}
.ftp-insecure-banner {
  display: flex;
  align-items: center;
  gap: 6px;
  margin: 0;
  padding: 6px 10px;
  font-size: 11px;
  background: color-mix(in srgb, var(--destructive) 14%, transparent);
  color: var(--destructive);
  border-bottom: 1px solid var(--border);
}
.ftp-path-bar {
  display: flex;
  gap: 6px;
  padding: 6px 10px;
  border-bottom: 1px solid var(--border);
}
.ftp-path-bar input {
  flex: 1;
  font-family: var(--font-mono);
}
.ftp-table-wrap {
  flex: 1;
  overflow: auto;
}
.ftp-table {
  width: 100%;
  border-collapse: collapse;
  font-size: 12px;
}
.ftp-table th,
.ftp-table td {
  padding: 5px 10px;
  border-bottom: 1px solid var(--border);
  text-align: left;
}
.ftp-link,
.ftp-file {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  background: transparent;
  border: 0;
  padding: 0;
  color: inherit;
  cursor: pointer;
}
.ftp-empty {
  text-align: center;
  color: var(--muted-foreground);
  padding: 20px;
}
.ftp-row-actions {
  text-align: right;
}
.mono {
  font-family: var(--font-mono);
}
</style>
