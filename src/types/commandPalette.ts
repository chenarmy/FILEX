import type { KeyboardShortcuts } from '@/types/contracts';

export type CommandPaletteCommandId =
  | Exclude<keyof KeyboardShortcuts, 'commandPalette'>
  | 'openOverview'
  | 'openLocalTerminal'
  | 'openRemoteDesktop'
  | 'openProtocols'
  | 'openKeyProxyLibrary'
  | 'toggleCompactComposer'
  | 'showMonitor'
  | 'disconnectActiveSession';

export interface CommandPaletteCommand {
  id: CommandPaletteCommandId;
  label: string;
  keywords?: string;
  shortcut?: string;
  disabled?: boolean;
}
