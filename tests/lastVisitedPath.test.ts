import { beforeEach, describe, expect, it } from 'vitest';
import {
  MAX_REMEMBERED_REMOTE_PATHS,
  isValidRemotePath,
  normalizeConnectionPathKey,
  readLastVisitedRemotePath,
  writeLastVisitedRemotePath,
} from '@/domain/lastVisitedPath';

describe('last visited remote path memory per connection name', () => {
  beforeEach(() => {
    localStorage.clear();
  });

  it('normalizes connection key using connection name with endpoint fallback', () => {
    expect(normalizeConnectionPathKey('  Prod Web 01  ', 'ops@10.0.0.1:22')).toBe('Prod Web 01');
    expect(normalizeConnectionPathKey('   ', 'ops@10.0.0.1:22')).toBe('ops@10.0.0.1:22');
    expect(normalizeConnectionPathKey(null, null)).toBeNull();
  });

  it('validates remote paths and rejects relative or control-character paths', () => {
    expect(isValidRemotePath('/var/log/nginx')).toBe(true);
    expect(isValidRemotePath('/')).toBe(true);
    expect(isValidRemotePath('.')).toBe(false);
    expect(isValidRemotePath('relative/path')).toBe(false);
    expect(isValidRemotePath('/var/\u0000log')).toBe(false);
  });

  it('persists and retrieves last visited path for connections sharing the same name', () => {
    const key = normalizeConnectionPathKey('API-Server', 'root@10.0.0.5:22');
    writeLastVisitedRemotePath(key, '/srv/app/releases', 1_000);
    expect(readLastVisitedRemotePath(key)).toBe('/srv/app/releases');

    // Another session/profile with the exact same connection name restores the same path.
    const sameNameKey = normalizeConnectionPathKey('API-Server', 'deploy@10.0.0.99:2222');
    expect(readLastVisitedRemotePath(sameNameKey)).toBe('/srv/app/releases');

    // Updating overwrites with latest path.
    writeLastVisitedRemotePath(sameNameKey, '/etc/nginx/conf.d', 2_000);
    expect(readLastVisitedRemotePath('API-Server')).toBe('/etc/nginx/conf.d');
  });

  it('bounds stored entries to MAX_REMEMBERED_REMOTE_PATHS keeping most recent', () => {
    for (let index = 0; index < MAX_REMEMBERED_REMOTE_PATHS + 15; index += 1) {
      writeLastVisitedRemotePath(`conn-${index}`, `/opt/service-${index}`, 1_000 + index);
    }
    expect(readLastVisitedRemotePath('conn-0')).toBeNull();
    expect(readLastVisitedRemotePath(`conn-${MAX_REMEMBERED_REMOTE_PATHS + 14}`)).toBe(
      `/opt/service-${MAX_REMEMBERED_REMOTE_PATHS + 14}`,
    );
  });
});
