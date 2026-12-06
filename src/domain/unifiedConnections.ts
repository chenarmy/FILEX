import type {
  ConnectionProfile,
  FtpProfile,
  RemoteDesktopProfile,
  SerialProfile,
  TelnetProfile,
} from '@/types/contracts';
import type { LocalTerminalProfile } from '@/stores/localTerminals';
import type { ConnectionFormProtocol } from '@/stores/ui';

export type ConnectionTypeFilter = 'all' | ConnectionFormProtocol;

export interface UnifiedConnectionItem {
  key: string;
  kind: ConnectionFormProtocol;
  id: string;
  name: string;
  group: string;
  subtitle: string;
  badge: string | null;
  badgeTone: 'default' | 'accent' | 'danger' | 'success';
  iconKind: 'ssh' | 'vnc' | 'rdp' | 'ftps' | 'ftp' | 'telnet' | 'serial' | 'local';
  favorite: boolean;
  tags: string[];
  sshProfile?: ConnectionProfile;
  remoteDesktopProfile?: RemoteDesktopProfile;
  ftpProfile?: FtpProfile;
  telnetProfile?: TelnetProfile;
  serialProfile?: SerialProfile;
  localProfile?: LocalTerminalProfile;
}

const localShellLabels: Record<string, string> = {
  windows_power_shell: 'PowerShell',
  power_shell_core: 'pwsh',
  cmd: 'CMD',
  bash: 'Bash',
  zsh: 'Zsh',
  fish: 'Fish',
  sh: 'sh',
};

export function buildUnifiedConnectionItems(sources: {
  sshProfiles: ConnectionProfile[];
  remoteDesktopProfiles: RemoteDesktopProfile[];
  ftpProfiles: FtpProfile[];
  telnetProfiles: TelnetProfile[];
  serialProfiles: SerialProfile[];
  localProfiles: LocalTerminalProfile[];
  serialBadgeLabel: string;
  localBadgeLabel: string;
  localDefaultSubtitle: string;
}): UnifiedConnectionItem[] {
  const items: UnifiedConnectionItem[] = [];

  for (const profile of sources.sshProfiles) {
    items.push({
      key: `ssh:${profile.id}`,
      kind: 'ssh',
      id: profile.id,
      name: profile.name,
      group: profile.group,
      subtitle: `${profile.username}@${profile.host}`,
      badge: 'SSH',
      badgeTone: 'default',
      iconKind: 'ssh',
      favorite: profile.favorite,
      tags: profile.tags,
      sshProfile: profile,
    });
  }

  for (const profile of sources.remoteDesktopProfiles) {
    const relaySuffix = profile.sshRelayProfileId ? ' · SSH' : '';
    items.push({
      key: `${profile.protocol}:${profile.id}`,
      kind: profile.protocol,
      id: profile.id,
      name: profile.name,
      group: profile.group,
      subtitle: `${profile.host}:${profile.port}${relaySuffix}`,
      badge: profile.protocol.toUpperCase(),
      badgeTone: 'accent',
      iconKind: profile.protocol,
      favorite: profile.favorite,
      tags: profile.tags,
      remoteDesktopProfile: profile,
    });
  }

  for (const profile of sources.ftpProfiles) {
    const isPlain = profile.securityMode === 'plain_insecure';
    items.push({
      key: `ftp:${profile.id}`,
      kind: 'ftp',
      id: profile.id,
      name: profile.name,
      group: profile.group,
      subtitle: `${profile.username}@${profile.host}:${profile.port}`,
      badge: isPlain ? 'FTP' : 'FTPS',
      badgeTone: isPlain ? 'danger' : 'success',
      iconKind: isPlain ? 'ftp' : 'ftps',
      favorite: profile.favorite,
      tags: profile.tags,
      ftpProfile: profile,
    });
  }

  for (const profile of sources.telnetProfiles) {
    items.push({
      key: `telnet:${profile.id}`,
      kind: 'telnet',
      id: profile.id,
      name: profile.name,
      group: profile.group,
      subtitle: `${profile.host}:${profile.port}`,
      badge: 'Telnet',
      badgeTone: 'danger',
      iconKind: 'telnet',
      favorite: profile.favorite,
      tags: profile.tags,
      telnetProfile: profile,
    });
  }

  for (const profile of sources.serialProfiles) {
    items.push({
      key: `serial:${profile.id}`,
      kind: 'serial',
      id: profile.id,
      name: profile.name,
      group: profile.group,
      subtitle: `${profile.portName} · ${profile.baudRate}`,
      badge: sources.serialBadgeLabel,
      badgeTone: 'default',
      iconKind: 'serial',
      favorite: profile.favorite,
      tags: profile.tags,
      serialProfile: profile,
    });
  }

  for (const profile of sources.localProfiles) {
    const shellLabel = profile.shellKind
      ? (localShellLabels[profile.shellKind] ?? profile.shellKind)
      : sources.localDefaultSubtitle;
    const parts = [shellLabel, profile.workingDirectory].filter(Boolean);
    items.push({
      key: `local:${profile.id}`,
      kind: 'local',
      id: profile.id,
      name: profile.name,
      group: profile.group,
      subtitle: parts.join(' · '),
      badge: sources.localBadgeLabel,
      badgeTone: 'success',
      iconKind: 'local',
      favorite: profile.favorite,
      tags: profile.tags,
      localProfile: profile,
    });
  }

  return items;
}

export function filterUnifiedConnections(
  items: UnifiedConnectionItem[],
  query: string,
  favoritesOnly: boolean,
  typeFilter: ConnectionTypeFilter = 'all',
): UnifiedConnectionItem[] {
  const normalized = query.trim().toLocaleLowerCase();
  return items.filter((item) => {
    if (favoritesOnly && !item.favorite) return false;
    if (typeFilter !== 'all' && item.kind !== typeFilter) return false;
    if (!normalized) return true;
    const haystack = [
      item.name,
      item.group,
      item.subtitle,
      item.kind,
      item.badge ?? '',
      item.sshProfile?.environment ?? '',
      ...item.tags,
    ]
      .join(' ')
      .toLocaleLowerCase();
    return haystack.includes(normalized);
  });
}

export function groupUnifiedConnections(
  items: UnifiedConnectionItem[],
  customGroups: string[],
  includeEmptyCustomGroups: boolean,
): Map<string, UnifiedConnectionItem[]> {
  const groups = new Map<string, UnifiedConnectionItem[]>();
  for (const item of items) {
    const list = groups.get(item.group) ?? [];
    list.push(item);
    groups.set(item.group, list);
  }
  if (includeEmptyCustomGroups) {
    for (const groupName of customGroups) {
      if (!groups.has(groupName)) groups.set(groupName, []);
    }
  }
  return groups;
}
