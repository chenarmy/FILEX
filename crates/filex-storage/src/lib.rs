mod command_history;
mod key_proxy;
mod multi_protocol;
mod path_bookmarks;

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

use filex_contracts::{
    AppError, AuthenticationMethod, ConflictPolicy, ConnectionProfile, ConnectionState,
    EnvironmentKind, HostTrustRecord, HostTrustSource, RemoteState, SafeSettings,
    TransferDirection, TransferResumeState, TransferState, TransferTask, TrustProtocol, TunnelKind,
    TunnelRule, X11ForwardingConfig,
};
use filex_core::{
    HostTrustImportExpectation, HostTrustRepository, ProfileRepository, SettingsRepository,
    TransferRepository, TunnelRuleRepository,
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params, types::Type};

const DEFAULT_WORKSPACE_ID: &str = "default";

struct Migration {
    version: i64,
    sql: &'static str,
}

const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        sql: r#"
        CREATE TABLE workspaces (
            id TEXT PRIMARY KEY NOT NULL,
            name TEXT NOT NULL,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );

        INSERT INTO workspaces (id, name) VALUES ('default', 'Infrastructure');

        CREATE TABLE connection_profiles (
            id TEXT PRIMARY KEY NOT NULL,
            workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
            name TEXT NOT NULL,
            group_name TEXT NOT NULL,
            host TEXT NOT NULL,
            port INTEGER NOT NULL CHECK (port BETWEEN 1 AND 65535),
            username TEXT NOT NULL,
            environment TEXT NOT NULL CHECK (environment IN ('production', 'staging', 'development')),
            favorite INTEGER NOT NULL DEFAULT 0 CHECK (favorite IN (0, 1)),
            credential_ref TEXT,
            last_used_at TEXT,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );

        CREATE INDEX connection_profiles_workspace_name
            ON connection_profiles(workspace_id, name COLLATE NOCASE);

        CREATE TABLE profile_tags (
            profile_id TEXT NOT NULL REFERENCES connection_profiles(id) ON DELETE CASCADE,
            tag TEXT NOT NULL,
            PRIMARY KEY (profile_id, tag)
        );

        CREATE TABLE app_settings (
            key TEXT PRIMARY KEY NOT NULL,
            json_value TEXT NOT NULL,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );
        "#,
    },
    Migration {
        version: 2,
        sql: r#"
            ALTER TABLE connection_profiles
                ADD COLUMN authentication_method TEXT NOT NULL DEFAULT 'password'
                CHECK (authentication_method IN ('password', 'private_key', 'agent'));
            ALTER TABLE connection_profiles ADD COLUMN identity_file TEXT;
            ALTER TABLE connection_profiles ADD COLUMN proxy_jump TEXT;

            CREATE TABLE host_trust_records (
                id TEXT PRIMARY KEY NOT NULL,
                host TEXT NOT NULL,
                port INTEGER NOT NULL CHECK (port BETWEEN 1 AND 65535),
                algorithm TEXT NOT NULL,
                fingerprint_sha256 TEXT NOT NULL,
                previous_fingerprint_sha256 TEXT,
                source TEXT NOT NULL CHECK (source IN ('imported_known_hosts', 'filex_decision')),
                first_seen_at TEXT NOT NULL,
                last_seen_at TEXT NOT NULL
            );

            CREATE INDEX host_trust_endpoint
                ON host_trust_records(host COLLATE NOCASE, port, algorithm, last_seen_at DESC);
        "#,
    },
    Migration {
        version: 3,
        sql: r#"
            CREATE TABLE transfer_tasks (
                id TEXT PRIMARY KEY NOT NULL,
                profile_id TEXT NOT NULL REFERENCES connection_profiles(id) ON DELETE CASCADE,
                session_id TEXT,
                direction TEXT NOT NULL CHECK (direction IN ('upload', 'download')),
                local_path TEXT NOT NULL,
                remote_path TEXT NOT NULL,
                state TEXT NOT NULL CHECK (state IN ('queued', 'running', 'paused', 'completed', 'failed', 'cancelled')),
                bytes_transferred INTEGER NOT NULL DEFAULT 0 CHECK (bytes_transferred >= 0),
                total_bytes INTEGER CHECK (total_bytes IS NULL OR total_bytes >= 0),
                conflict_policy TEXT NOT NULL CHECK (conflict_policy IN ('ask', 'overwrite', 'skip', 'rename')),
                error_json TEXT,
                created_at_ms INTEGER NOT NULL,
                updated_at_ms INTEGER NOT NULL
            );

            CREATE INDEX transfer_tasks_state_created
                ON transfer_tasks(state, created_at_ms);
        "#,
    },
    Migration {
        version: 4,
        sql: r#"
            CREATE TABLE tunnel_rules (
                id TEXT PRIMARY KEY NOT NULL,
                profile_id TEXT NOT NULL REFERENCES connection_profiles(id) ON DELETE CASCADE,
                name TEXT NOT NULL,
                kind TEXT NOT NULL CHECK (kind IN ('local', 'dynamic')),
                bind_host TEXT NOT NULL,
                bind_port INTEGER NOT NULL CHECK (bind_port BETWEEN 0 AND 65535),
                target_host TEXT,
                target_port INTEGER CHECK (target_port IS NULL OR target_port BETWEEN 1 AND 65535),
                CHECK ((kind = 'local' AND target_host IS NOT NULL AND target_port IS NOT NULL)
                    OR (kind = 'dynamic' AND target_host IS NULL AND target_port IS NULL))
            );

            CREATE INDEX tunnel_rules_profile_name
                ON tunnel_rules(profile_id, name COLLATE NOCASE);
        "#,
    },
    Migration {
        version: 5,
        sql: r#"
            ALTER TABLE tunnel_rules RENAME TO tunnel_rules_v4;

            CREATE TABLE tunnel_rules (
                id TEXT PRIMARY KEY NOT NULL,
                profile_id TEXT NOT NULL REFERENCES connection_profiles(id) ON DELETE CASCADE,
                name TEXT NOT NULL,
                kind TEXT NOT NULL CHECK (kind IN ('local', 'dynamic', 'remote')),
                bind_host TEXT NOT NULL,
                bind_port INTEGER NOT NULL CHECK (bind_port BETWEEN 0 AND 65535),
                target_host TEXT,
                target_port INTEGER CHECK (target_port IS NULL OR target_port BETWEEN 1 AND 65535),
                CHECK ((kind IN ('local', 'remote') AND target_host IS NOT NULL AND target_port IS NOT NULL)
                    OR (kind = 'dynamic' AND target_host IS NULL AND target_port IS NULL))
            );

            INSERT INTO tunnel_rules (id, profile_id, name, kind, bind_host, bind_port, target_host, target_port)
                SELECT id, profile_id, name, kind, bind_host, bind_port, target_host, target_port
                FROM tunnel_rules_v4;
            DROP TABLE tunnel_rules_v4;

            CREATE INDEX tunnel_rules_profile_name
                ON tunnel_rules(profile_id, name COLLATE NOCASE);
        "#,
    },
    Migration {
        version: 6,
        sql: r#"
            CREATE TABLE connection_profile_jumps (
                profile_id TEXT NOT NULL REFERENCES connection_profiles(id) ON DELETE CASCADE,
                hop_index INTEGER NOT NULL CHECK (hop_index BETWEEN 0 AND 3),
                jump_profile_id TEXT NOT NULL REFERENCES connection_profiles(id) ON DELETE RESTRICT,
                PRIMARY KEY (profile_id, hop_index),
                UNIQUE (profile_id, jump_profile_id),
                CHECK (profile_id <> jump_profile_id)
            );

            CREATE INDEX connection_profile_jumps_target
                ON connection_profile_jumps(jump_profile_id);
        "#,
    },
    Migration {
        version: 7,
        sql: r#"
            ALTER TABLE tunnel_rules
                ADD COLUMN auto_start INTEGER NOT NULL DEFAULT 0
                CHECK (auto_start IN (0, 1));
        "#,
    },
    Migration {
        version: 8,
        sql: r#"
            CREATE TABLE ssh_keys (
                id TEXT PRIMARY KEY NOT NULL,
                label TEXT NOT NULL,
                key_path TEXT NOT NULL,
                algorithm TEXT NOT NULL,
                fingerprint_sha256 TEXT NOT NULL,
                passphrase_ref TEXT,
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
                updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            );

            CREATE TABLE proxy_profiles (
                id TEXT PRIMARY KEY NOT NULL,
                label TEXT NOT NULL,
                kind TEXT NOT NULL CHECK (kind IN ('socks5', 'http_connect')),
                host TEXT NOT NULL,
                port INTEGER NOT NULL CHECK (port BETWEEN 1 AND 65535),
                username TEXT,
                credential_ref TEXT,
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
                updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            );

            ALTER TABLE connection_profiles
                ADD COLUMN key_id TEXT REFERENCES ssh_keys(id) ON DELETE SET NULL;

            ALTER TABLE connection_profiles
                ADD COLUMN proxy_profile_id TEXT REFERENCES proxy_profiles(id) ON DELETE SET NULL;
        "#,
    },
    Migration {
        version: 9,
        sql: r#"
            CREATE TABLE profile_command_history (
                id TEXT PRIMARY KEY NOT NULL,
                profile_id TEXT NOT NULL REFERENCES connection_profiles(id) ON DELETE CASCADE,
                command TEXT NOT NULL,
                created_at_ms INTEGER NOT NULL
            );

            CREATE INDEX profile_command_history_profile_created
                ON profile_command_history(profile_id, created_at_ms DESC);
        "#,
    },
    Migration {
        version: 10,
        sql: r#"
            CREATE TABLE path_bookmarks (
                id TEXT PRIMARY KEY NOT NULL,
                profile_id TEXT NOT NULL REFERENCES connection_profiles(id) ON DELETE CASCADE,
                side TEXT NOT NULL CHECK (side IN ('local', 'remote')),
                label TEXT NOT NULL,
                path TEXT NOT NULL,
                created_at_ms INTEGER NOT NULL,
                UNIQUE(profile_id, side, path)
            );

            CREATE INDEX path_bookmarks_profile_side_created
                ON path_bookmarks(profile_id, side, created_at_ms DESC);
        "#,
    },
    Migration {
        version: 11,
        sql: r#"
            ALTER TABLE transfer_tasks
                ADD COLUMN remote_size_bytes INTEGER CHECK (remote_size_bytes IS NULL OR remote_size_bytes >= 0);
            ALTER TABLE transfer_tasks
                ADD COLUMN remote_mtime_ms INTEGER CHECK (remote_mtime_ms IS NULL OR remote_mtime_ms >= 0);
            ALTER TABLE transfer_tasks
                ADD COLUMN staging_path TEXT;
            ALTER TABLE transfer_tasks
                ADD COLUMN resume_state TEXT NOT NULL DEFAULT 'not_applicable'
                CHECK (resume_state IN ('not_applicable', 'safe_to_resume', 'restart_from_beginning', 'identity_changed'));
        "#,
    },
    Migration {
        version: 12,
        sql: r#"
            CREATE TABLE transfer_tasks_v12 (
                id TEXT PRIMARY KEY NOT NULL,
                profile_id TEXT NOT NULL REFERENCES connection_profiles(id) ON DELETE CASCADE,
                session_id TEXT,
                direction TEXT NOT NULL CHECK (direction IN ('upload', 'download', 'remote_to_remote')),
                local_path TEXT NOT NULL,
                remote_path TEXT NOT NULL,
                state TEXT NOT NULL CHECK (state IN ('queued', 'running', 'paused', 'completed', 'failed', 'cancelled')),
                bytes_transferred INTEGER NOT NULL DEFAULT 0 CHECK (bytes_transferred >= 0),
                total_bytes INTEGER CHECK (total_bytes IS NULL OR total_bytes >= 0),
                conflict_policy TEXT NOT NULL CHECK (conflict_policy IN ('ask', 'overwrite', 'skip', 'rename')),
                error_json TEXT,
                created_at_ms INTEGER NOT NULL,
                updated_at_ms INTEGER NOT NULL,
                remote_size_bytes INTEGER CHECK (remote_size_bytes IS NULL OR remote_size_bytes >= 0),
                remote_mtime_ms INTEGER CHECK (remote_mtime_ms IS NULL OR remote_mtime_ms >= 0),
                staging_path TEXT,
                resume_state TEXT NOT NULL DEFAULT 'not_applicable'
                    CHECK (resume_state IN ('not_applicable', 'safe_to_resume', 'restart_from_beginning', 'identity_changed')),
                destination_profile_id TEXT REFERENCES connection_profiles(id) ON DELETE CASCADE,
                destination_session_id TEXT,
                destination_remote_path TEXT
            );

            INSERT INTO transfer_tasks_v12 (
                id, profile_id, session_id, direction, local_path, remote_path, state,
                bytes_transferred, total_bytes, conflict_policy, error_json, created_at_ms,
                updated_at_ms, remote_size_bytes, remote_mtime_ms, staging_path, resume_state,
                destination_profile_id, destination_session_id, destination_remote_path
            )
            SELECT
                id, profile_id, session_id, direction, local_path, remote_path, state,
                bytes_transferred, total_bytes, conflict_policy, error_json, created_at_ms,
                updated_at_ms, remote_size_bytes, remote_mtime_ms, staging_path, resume_state,
                NULL, NULL, NULL
            FROM transfer_tasks;

            DROP TABLE transfer_tasks;
            ALTER TABLE transfer_tasks_v12 RENAME TO transfer_tasks;

            CREATE INDEX transfer_tasks_state_created
                ON transfer_tasks(state, created_at_ms);
        "#,
    },
    Migration {
        version: 13,
        sql: r#"
            ALTER TABLE connection_profiles
                ADD COLUMN x11_forwarding_json TEXT;

            ALTER TABLE host_trust_records
                ADD COLUMN protocol TEXT NOT NULL DEFAULT 'ssh'
                CHECK (protocol IN ('ssh', 'vnc_tls', 'rdp_tls', 'ftps_tls'));
            ALTER TABLE host_trust_records
                ADD COLUMN cert_subject TEXT;
            ALTER TABLE host_trust_records
                ADD COLUMN cert_not_after TEXT;

            CREATE INDEX host_trust_protocol_endpoint
                ON host_trust_records(protocol, host COLLATE NOCASE, port, algorithm, last_seen_at DESC);

            ALTER TABLE tunnel_rules RENAME TO tunnel_rules_v12;
            CREATE TABLE tunnel_rules (
                id TEXT PRIMARY KEY NOT NULL,
                profile_id TEXT NOT NULL REFERENCES connection_profiles(id) ON DELETE CASCADE,
                name TEXT NOT NULL,
                kind TEXT NOT NULL CHECK (kind IN ('local', 'dynamic', 'http_connect', 'remote')),
                bind_host TEXT NOT NULL,
                bind_port INTEGER NOT NULL CHECK (bind_port BETWEEN 0 AND 65535),
                target_host TEXT,
                target_port INTEGER CHECK (target_port IS NULL OR target_port BETWEEN 1 AND 65535),
                auto_start INTEGER NOT NULL DEFAULT 0 CHECK (auto_start IN (0, 1)),
                CHECK ((kind IN ('local', 'remote') AND target_host IS NOT NULL AND target_port IS NOT NULL)
                    OR (kind IN ('dynamic', 'http_connect') AND target_host IS NULL AND target_port IS NULL))
            );
            INSERT INTO tunnel_rules (id, profile_id, name, kind, bind_host, bind_port, target_host, target_port, auto_start)
            SELECT id, profile_id, name, kind, bind_host, bind_port, target_host, target_port, auto_start
            FROM tunnel_rules_v12;
            DROP TABLE tunnel_rules_v12;
            CREATE INDEX tunnel_rules_profile_name
                ON tunnel_rules(profile_id, name COLLATE NOCASE);

            CREATE TABLE remote_desktop_profiles (
                id TEXT PRIMARY KEY NOT NULL,
                name TEXT NOT NULL,
                group_name TEXT NOT NULL DEFAULT '未分组',
                protocol TEXT NOT NULL CHECK (protocol IN ('vnc', 'rdp')),
                host TEXT NOT NULL,
                port INTEGER NOT NULL CHECK (port BETWEEN 1 AND 65535),
                username TEXT NOT NULL DEFAULT '',
                domain TEXT,
                ssh_relay_profile_id TEXT REFERENCES connection_profiles(id) ON DELETE SET NULL,
                proxy_profile_id TEXT REFERENCES proxy_profiles(id) ON DELETE SET NULL,
                allow_insecure_direct INTEGER NOT NULL DEFAULT 0 CHECK (allow_insecure_direct IN (0, 1)),
                clipboard_sync INTEGER NOT NULL DEFAULT 0 CHECK (clipboard_sync IN (0, 1)),
                width INTEGER NOT NULL DEFAULT 1280 CHECK (width BETWEEN 320 AND 4096),
                height INTEGER NOT NULL DEFAULT 800 CHECK (height BETWEEN 240 AND 4096),
                credential_ref TEXT,
                favorite INTEGER NOT NULL DEFAULT 0 CHECK (favorite IN (0, 1)),
                tags_json TEXT NOT NULL DEFAULT '[]',
                last_used_at TEXT,
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
                updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            );
            CREATE INDEX remote_desktop_profiles_name
                ON remote_desktop_profiles(protocol, name COLLATE NOCASE);

            CREATE TABLE ftp_profiles (
                id TEXT PRIMARY KEY NOT NULL,
                name TEXT NOT NULL,
                group_name TEXT NOT NULL DEFAULT '未分组',
                host TEXT NOT NULL,
                port INTEGER NOT NULL CHECK (port BETWEEN 1 AND 65535),
                username TEXT NOT NULL,
                security_mode TEXT NOT NULL DEFAULT 'explicit_tls'
                    CHECK (security_mode IN ('explicit_tls', 'implicit_tls', 'plain_insecure')),
                passive_mode INTEGER NOT NULL DEFAULT 1 CHECK (passive_mode IN (0, 1)),
                proxy_profile_id TEXT REFERENCES proxy_profiles(id) ON DELETE SET NULL,
                credential_ref TEXT,
                favorite INTEGER NOT NULL DEFAULT 0 CHECK (favorite IN (0, 1)),
                tags_json TEXT NOT NULL DEFAULT '[]',
                last_used_at TEXT,
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
                updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            );
            CREATE INDEX ftp_profiles_name
                ON ftp_profiles(name COLLATE NOCASE);

            CREATE TABLE telnet_profiles (
                id TEXT PRIMARY KEY NOT NULL,
                name TEXT NOT NULL,
                group_name TEXT NOT NULL DEFAULT '未分组',
                host TEXT NOT NULL,
                port INTEGER NOT NULL CHECK (port BETWEEN 1 AND 65535),
                proxy_profile_id TEXT REFERENCES proxy_profiles(id) ON DELETE SET NULL,
                terminal_type TEXT NOT NULL DEFAULT 'xterm-256color',
                encoding TEXT NOT NULL DEFAULT 'utf-8',
                favorite INTEGER NOT NULL DEFAULT 0 CHECK (favorite IN (0, 1)),
                tags_json TEXT NOT NULL DEFAULT '[]',
                last_used_at TEXT,
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
                updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            );
            CREATE INDEX telnet_profiles_name
                ON telnet_profiles(name COLLATE NOCASE);

            CREATE TABLE serial_profiles (
                id TEXT PRIMARY KEY NOT NULL,
                name TEXT NOT NULL,
                group_name TEXT NOT NULL DEFAULT '未分组',
                port_name TEXT NOT NULL,
                baud_rate INTEGER NOT NULL CHECK (baud_rate BETWEEN 300 AND 4000000),
                data_bits TEXT NOT NULL DEFAULT 'eight' CHECK (data_bits IN ('five', 'six', 'seven', 'eight')),
                stop_bits TEXT NOT NULL DEFAULT 'one' CHECK (stop_bits IN ('one', 'two')),
                parity TEXT NOT NULL DEFAULT 'none' CHECK (parity IN ('none', 'odd', 'even')),
                flow_control TEXT NOT NULL DEFAULT 'none' CHECK (flow_control IN ('none', 'hardware', 'software')),
                encoding TEXT NOT NULL DEFAULT 'utf-8',
                favorite INTEGER NOT NULL DEFAULT 0 CHECK (favorite IN (0, 1)),
                tags_json TEXT NOT NULL DEFAULT '[]',
                last_used_at TEXT,
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
                updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            );
            CREATE INDEX serial_profiles_name
                ON serial_profiles(name COLLATE NOCASE);
        "#,
    },
];

pub struct SqliteProfileRepository {
    pub(crate) connection: Mutex<Connection>,
    database_path: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageDiagnosticsSnapshot {
    pub sqlite_version: &'static str,
    pub schema_version: Option<i64>,
    pub database_file_bytes: Option<u64>,
    pub integrity_check: &'static str,
    pub foreign_key_check: &'static str,
}

impl StorageDiagnosticsSnapshot {
    pub fn unavailable() -> Self {
        Self {
            sqlite_version: rusqlite::version(),
            schema_version: None,
            database_file_bytes: None,
            integrity_check: "unavailable",
            foreign_key_check: "unavailable",
        }
    }
}

impl SqliteProfileRepository {
    pub fn open(path: &Path) -> Result<Self, AppError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|_| storage_error("DATABASE_DIRECTORY_FAILED"))?;
        }
        let connection =
            Connection::open(path).map_err(|_| storage_error("DATABASE_OPEN_FAILED"))?;
        let mut repository = Self::from_connection(connection)?;
        repository.database_path = Some(
            path.canonicalize()
                .map_err(|_| storage_error("DATABASE_PATH_INVALID"))?,
        );
        Ok(repository)
    }

    pub fn open_in_memory() -> Result<Self, AppError> {
        let connection =
            Connection::open_in_memory().map_err(|_| storage_error("DATABASE_OPEN_FAILED"))?;
        Self::from_connection(connection)
    }

    fn from_connection(mut connection: Connection) -> Result<Self, AppError> {
        connection
            .busy_timeout(Duration::from_secs(5))
            .map_err(|_| storage_error("DATABASE_CONFIG_FAILED"))?;
        connection
            .execute_batch(
                "PRAGMA foreign_keys = ON;\
                 PRAGMA journal_mode = WAL;\
                 PRAGMA synchronous = NORMAL;",
            )
            .map_err(|_| storage_error("DATABASE_CONFIG_FAILED"))?;
        migrate(&mut connection)?;
        Ok(Self {
            connection: Mutex::new(connection),
            database_path: None,
        })
    }

    pub fn schema_version(&self) -> Result<i64, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        current_schema_version(&connection)
    }

    pub fn diagnostics_snapshot(&self) -> StorageDiagnosticsSnapshot {
        let database_file_bytes = self
            .database_path
            .as_deref()
            .and_then(|path| fs::metadata(path).ok().map(|metadata| metadata.len()));
        let connection = match self.connection.try_lock() {
            Ok(connection) => connection,
            Err(_) => {
                return StorageDiagnosticsSnapshot {
                    sqlite_version: rusqlite::version(),
                    schema_version: None,
                    database_file_bytes,
                    integrity_check: "unavailable",
                    foreign_key_check: "unavailable",
                };
            }
        };

        StorageDiagnosticsSnapshot {
            sqlite_version: rusqlite::version(),
            schema_version: current_schema_version(&connection).ok(),
            database_file_bytes,
            integrity_check: diagnostics_integrity_status(&connection),
            foreign_key_check: diagnostics_foreign_key_status(&connection),
        }
    }

    pub fn backup_to(&self, path: &Path) -> Result<u64, AppError> {
        if path.exists() {
            return Err(storage_error("BACKUP_ALREADY_EXISTS"));
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|_| storage_error("BACKUP_DIRECTORY_FAILED"))?;
        }
        let destination = path
            .to_str()
            .ok_or_else(|| storage_error("BACKUP_PATH_INVALID"))?;
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        connection
            .execute("VACUUM INTO ?1", [destination])
            .map_err(|_| storage_error("BACKUP_CREATE_FAILED"))?;
        fs::metadata(path)
            .map(|metadata| metadata.len())
            .map_err(|_| storage_error("BACKUP_METADATA_FAILED"))
    }

    pub fn restore_from_backup(&self, source_path: &Path) -> Result<u64, AppError> {
        let database_path = self
            .database_path
            .as_deref()
            .ok_or_else(backup_invalid_error)?;
        let source_path = source_path
            .canonicalize()
            .map_err(|_| backup_invalid_error())?;
        if source_path == database_path {
            return Err(backup_invalid_error());
        }
        let source = Connection::open_with_flags(
            &source_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|_| backup_invalid_error())?;
        let source_schema = current_schema_version(&source).map_err(|_| backup_invalid_error())?;
        let latest_schema = MIGRATIONS
            .last()
            .map(|migration| migration.version)
            .unwrap_or(0);
        if source_schema == 0 || source_schema > latest_schema {
            return Err(backup_invalid_error());
        }
        validate_database_integrity(&source).map_err(|_| backup_invalid_error())?;
        let source_bytes = fs::metadata(&source_path)
            .map_err(|_| backup_invalid_error())?
            .len();

        let rollback_path = database_path.with_file_name(format!(
            ".filex-restore-rollback-{}.sqlite3",
            uuid::Uuid::new_v4()
        ));
        let mut connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        let rollback_string = rollback_path
            .to_str()
            .ok_or_else(|| storage_error("BACKUP_PATH_INVALID"))?;
        connection
            .execute("VACUUM INTO ?1", [rollback_string])
            .map_err(|_| storage_error("BACKUP_CREATE_FAILED"))?;

        let restore_result = restore_database(&source, &mut connection)
            .and_then(|()| migrate(&mut connection))
            .and_then(|()| validate_database_integrity(&connection));
        if restore_result.is_err() {
            let rollback_source = Connection::open_with_flags(
                &rollback_path,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
                    | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
            );
            let rollback_result = rollback_source
                .map_err(|_| backup_rollback_error())
                .and_then(|rollback| restore_database(&rollback, &mut connection))
                .and_then(|()| migrate(&mut connection));
            let _ = fs::remove_file(&rollback_path);
            if rollback_result.is_err() {
                return Err(backup_rollback_error());
            }
            return Err(backup_restore_error());
        }
        let _ = fs::remove_file(&rollback_path);
        Ok(source_bytes)
    }

    pub fn read_app_setting(&self, key: &str) -> Result<Option<String>, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        connection
            .query_row(
                "SELECT json_value FROM app_settings WHERE key = ?1",
                [key],
                |row| row.get(0),
            )
            .optional()
            .map_err(|_| storage_error("SETTINGS_QUERY_FAILED"))
    }

    pub fn write_app_setting(&self, key: &str, value: &str) -> Result<(), AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        connection
            .execute(
                r#"INSERT INTO app_settings (key, json_value, updated_at)
                   VALUES (?1, ?2, CURRENT_TIMESTAMP)
                   ON CONFLICT(key) DO UPDATE SET
                       json_value = excluded.json_value,
                       updated_at = CURRENT_TIMESTAMP"#,
                params![key, value],
            )
            .map_err(|_| storage_error("SETTINGS_WRITE_FAILED"))?;
        Ok(())
    }

    pub fn delete_app_setting(&self, key: &str) -> Result<(), AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        connection
            .execute("DELETE FROM app_settings WHERE key = ?1", [key])
            .map_err(|_| storage_error("SETTINGS_WRITE_FAILED"))?;
        Ok(())
    }
}

impl SettingsRepository for SqliteProfileRepository {
    fn load(&self) -> Result<Option<SafeSettings>, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        let value = connection
            .query_row(
                "SELECT json_value FROM app_settings WHERE key = 'safe_settings'",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(|_| storage_error("SETTINGS_QUERY_FAILED"))?;
        value
            .map(|json| {
                serde_json::from_str(&json).map_err(|_| storage_error("SETTINGS_DECODE_FAILED"))
            })
            .transpose()
    }

    fn save(&self, settings: &SafeSettings) -> Result<(), AppError> {
        let json =
            serde_json::to_string(settings).map_err(|_| storage_error("SETTINGS_ENCODE_FAILED"))?;
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        connection
            .execute(
                r#"INSERT INTO app_settings (key, json_value, updated_at)
                   VALUES ('safe_settings', ?1, CURRENT_TIMESTAMP)
                   ON CONFLICT(key) DO UPDATE SET
                       json_value = excluded.json_value,
                       updated_at = CURRENT_TIMESTAMP"#,
                [json],
            )
            .map_err(|_| storage_error("SETTINGS_WRITE_FAILED"))?;
        Ok(())
    }
}

impl ProfileRepository for SqliteProfileRepository {
    fn list(&self) -> Result<Vec<ConnectionProfile>, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        let mut statement = connection
            .prepare(
                r#"SELECT id, name, group_name, host, port, username, environment, favorite,
                          credential_ref, last_used_at, authentication_method, identity_file,
                          proxy_jump, key_id, proxy_profile_id, x11_forwarding_json
                   FROM connection_profiles
                   WHERE workspace_id = ?1
                   ORDER BY favorite DESC, name COLLATE NOCASE"#,
            )
            .map_err(|_| storage_error("PROFILE_QUERY_FAILED"))?;

        let rows = statement
            .query_map([DEFAULT_WORKSPACE_ID], |row| {
                let environment: String = row.get(6)?;
                let x11_json: Option<String> = row.get(15)?;
                let x11_forwarding = x11_json
                    .map(|raw| {
                        serde_json::from_str::<X11ForwardingConfig>(&raw).map_err(|error| {
                            rusqlite::Error::FromSqlConversionFailure(
                                15,
                                Type::Text,
                                Box::new(error),
                            )
                        })
                    })
                    .transpose()?;
                Ok(ConnectionProfile {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    group: row.get(2)?,
                    host: row.get(3)?,
                    port: row.get(4)?,
                    username: row.get(5)?,
                    environment: parse_environment(6, environment)?,
                    favorite: row.get(7)?,
                    tags: Vec::new(),
                    authentication_method: parse_authentication_method(10, row.get(10)?)?,
                    identity_file: row.get(11)?,
                    key_id: row.get(13)?,
                    proxy_jump: row.get(12)?,
                    proxy_jump_profile_ids: Vec::new(),
                    proxy_profile_id: row.get(14)?,
                    x11_forwarding,
                    credential_ref: row.get(8)?,
                    state: ConnectionState::Idle,
                    latency_ms: None,
                    last_used_at: row.get(9)?,
                })
            })
            .map_err(|_| storage_error("PROFILE_QUERY_FAILED"))?;

        let mut profiles = rows
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|_| storage_error("PROFILE_QUERY_FAILED"))?;
        drop(statement);

        let mut tags_by_profile: HashMap<String, Vec<String>> = HashMap::new();
        let mut tag_statement = connection
            .prepare("SELECT profile_id, tag FROM profile_tags ORDER BY tag COLLATE NOCASE")
            .map_err(|_| storage_error("PROFILE_QUERY_FAILED"))?;
        let tag_rows = tag_statement
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(|_| storage_error("PROFILE_QUERY_FAILED"))?;
        for tag_row in tag_rows {
            let (profile_id, tag) = tag_row.map_err(|_| storage_error("PROFILE_QUERY_FAILED"))?;
            tags_by_profile.entry(profile_id).or_default().push(tag);
        }
        for profile in &mut profiles {
            profile.tags = tags_by_profile.remove(&profile.id).unwrap_or_default();
        }

        let mut jump_statement = connection
            .prepare(
                "SELECT profile_id, jump_profile_id FROM connection_profile_jumps ORDER BY profile_id, hop_index",
            )
            .map_err(|_| storage_error("PROFILE_QUERY_FAILED"))?;
        let jump_rows = jump_statement
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(|_| storage_error("PROFILE_QUERY_FAILED"))?;
        let mut jumps_by_profile: HashMap<String, Vec<String>> = HashMap::new();
        for jump_row in jump_rows {
            let (profile_id, jump_profile_id) =
                jump_row.map_err(|_| storage_error("PROFILE_QUERY_FAILED"))?;
            jumps_by_profile
                .entry(profile_id)
                .or_default()
                .push(jump_profile_id);
        }
        for profile in &mut profiles {
            profile.proxy_jump_profile_ids =
                jumps_by_profile.remove(&profile.id).unwrap_or_default();
        }
        Ok(profiles)
    }

    fn get(&self, id: &str) -> Result<Option<ConnectionProfile>, AppError> {
        Ok(ProfileRepository::list(self)?
            .into_iter()
            .find(|profile| profile.id == id))
    }

    fn insert(&self, profile: &ConnectionProfile) -> Result<(), AppError> {
        let mut connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))?;
        let x11_forwarding_json = profile
            .x11_forwarding
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))?;
        transaction
            .execute(
                r#"INSERT INTO connection_profiles (
                       id, workspace_id, name, group_name, host, port, username, environment,
                       favorite, credential_ref, last_used_at, authentication_method,
                       identity_file, proxy_jump, key_id, proxy_profile_id, x11_forwarding_json
                   ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)"#,
                params![
                    profile.id,
                    DEFAULT_WORKSPACE_ID,
                    profile.name,
                    profile.group,
                    profile.host,
                    profile.port,
                    profile.username,
                    environment_name(&profile.environment),
                    profile.favorite,
                    profile.credential_ref,
                    profile.last_used_at,
                    authentication_method_name(&profile.authentication_method),
                    profile.identity_file,
                    profile.proxy_jump,
                    profile.key_id,
                    profile.proxy_profile_id,
                    x11_forwarding_json,
                ],
            )
            .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))?;
        for tag in &profile.tags {
            transaction
                .execute(
                    "INSERT INTO profile_tags (profile_id, tag) VALUES (?1, ?2)",
                    params![profile.id, tag],
                )
                .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))?;
        }
        for (hop_index, jump_profile_id) in profile.proxy_jump_profile_ids.iter().enumerate() {
            transaction
                .execute(
                    "INSERT INTO connection_profile_jumps (profile_id, hop_index, jump_profile_id) VALUES (?1, ?2, ?3)",
                    params![profile.id, hop_index as i64, jump_profile_id],
                )
                .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))?;
        }
        transaction
            .commit()
            .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))
    }

    fn update(&self, profile: &ConnectionProfile) -> Result<(), AppError> {
        let mut connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))?;
        let x11_forwarding_json = profile
            .x11_forwarding
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))?;
        let changed = transaction
            .execute(
                r#"UPDATE connection_profiles SET
                       name = ?2, group_name = ?3, host = ?4, port = ?5, username = ?6,
                       environment = ?7, favorite = ?8, credential_ref = ?9,
                       authentication_method = ?10, identity_file = ?11, proxy_jump = ?12,
                       key_id = ?13, proxy_profile_id = ?14, x11_forwarding_json = ?15,
                       updated_at = CURRENT_TIMESTAMP
                   WHERE id = ?1"#,
                params![
                    profile.id,
                    profile.name,
                    profile.group,
                    profile.host,
                    profile.port,
                    profile.username,
                    environment_name(&profile.environment),
                    profile.favorite,
                    profile.credential_ref,
                    authentication_method_name(&profile.authentication_method),
                    profile.identity_file,
                    profile.proxy_jump,
                    profile.key_id,
                    profile.proxy_profile_id,
                    x11_forwarding_json,
                ],
            )
            .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))?;
        if changed == 0 {
            return Ok(());
        }
        transaction
            .execute(
                "DELETE FROM profile_tags WHERE profile_id = ?1",
                [&profile.id],
            )
            .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))?;
        for tag in &profile.tags {
            transaction
                .execute(
                    "INSERT INTO profile_tags (profile_id, tag) VALUES (?1, ?2)",
                    params![profile.id, tag],
                )
                .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))?;
        }
        transaction
            .execute(
                "DELETE FROM connection_profile_jumps WHERE profile_id = ?1",
                [&profile.id],
            )
            .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))?;
        for (hop_index, jump_profile_id) in profile.proxy_jump_profile_ids.iter().enumerate() {
            transaction
                .execute(
                    "INSERT INTO connection_profile_jumps (profile_id, hop_index, jump_profile_id) VALUES (?1, ?2, ?3)",
                    params![profile.id, hop_index as i64, jump_profile_id],
                )
                .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))?;
        }
        transaction
            .commit()
            .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))
    }

    fn delete(&self, id: &str) -> Result<bool, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        connection
            .execute("DELETE FROM connection_profiles WHERE id = ?1", [id])
            .map(|changed| changed > 0)
            .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))
    }

    fn set_credential_ref(&self, id: &str, credential_ref: Option<&str>) -> Result<bool, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        connection
            .execute(
                "UPDATE connection_profiles SET credential_ref = ?2, updated_at = CURRENT_TIMESTAMP WHERE id = ?1",
                params![id, credential_ref],
            )
            .map(|changed| changed > 0)
            .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))
    }

    fn mark_used(&self, id: &str) -> Result<bool, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        connection
            .execute(
                "UPDATE connection_profiles SET last_used_at = CURRENT_TIMESTAMP WHERE id = ?1",
                [id],
            )
            .map(|changed| changed > 0)
            .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))
    }
}

impl HostTrustRepository for SqliteProfileRepository {
    fn list(&self) -> Result<Vec<HostTrustRecord>, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        let mut statement = connection
            .prepare(
                r#"SELECT id, protocol, host, port, algorithm, fingerprint_sha256,
                          previous_fingerprint_sha256, cert_subject, cert_not_after,
                          source, first_seen_at, last_seen_at
                   FROM host_trust_records
                   ORDER BY last_seen_at DESC, rowid DESC"#,
            )
            .map_err(|_| storage_error("TRUST_QUERY_FAILED"))?;
        statement
            .query_map([], map_trust_record)
            .map_err(|_| storage_error("TRUST_QUERY_FAILED"))?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|_| storage_error("TRUST_QUERY_FAILED"))
    }

    fn latest(
        &self,
        host: &str,
        port: u16,
        algorithm: &str,
    ) -> Result<Option<HostTrustRecord>, AppError> {
        self.latest_for_protocol(TrustProtocol::Ssh, host, port, algorithm)
    }

    fn latest_for_protocol(
        &self,
        protocol: TrustProtocol,
        host: &str,
        port: u16,
        algorithm: &str,
    ) -> Result<Option<HostTrustRecord>, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        let mut statement = connection
            .prepare(
                r#"SELECT id, protocol, host, port, algorithm, fingerprint_sha256,
                          previous_fingerprint_sha256, cert_subject, cert_not_after,
                          source, first_seen_at, last_seen_at
                   FROM host_trust_records
                   WHERE protocol = ?1 AND host = ?2 COLLATE NOCASE AND port = ?3 AND algorithm = ?4
                   ORDER BY last_seen_at DESC, rowid DESC
                   LIMIT 1"#,
            )
            .map_err(|_| storage_error("TRUST_QUERY_FAILED"))?;
        let mut rows = statement
            .query(params![
                trust_protocol_name(protocol),
                host,
                port,
                algorithm
            ])
            .map_err(|_| storage_error("TRUST_QUERY_FAILED"))?;
        match rows
            .next()
            .map_err(|_| storage_error("TRUST_QUERY_FAILED"))?
        {
            Some(row) => map_trust_record(row)
                .map(Some)
                .map_err(|_| storage_error("TRUST_QUERY_FAILED")),
            None => Ok(None),
        }
    }

    fn insert(&self, record: &HostTrustRecord) -> Result<(), AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        connection
            .execute(
                r#"INSERT INTO host_trust_records (
                       id, protocol, host, port, algorithm, fingerprint_sha256,
                       previous_fingerprint_sha256, cert_subject, cert_not_after,
                       source, first_seen_at, last_seen_at
                   ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)"#,
                params![
                    record.id,
                    trust_protocol_name(record.protocol),
                    record.host,
                    record.port,
                    record.algorithm,
                    record.fingerprint_sha256,
                    record.previous_fingerprint_sha256,
                    record.cert_subject,
                    record.cert_not_after,
                    trust_source_name(&record.source),
                    record.first_seen_at,
                    record.last_seen_at,
                ],
            )
            .map(|_| ())
            .map_err(|_| storage_error("TRUST_WRITE_FAILED"))
    }

    fn import_many_if_current(
        &self,
        expected: &[HostTrustImportExpectation],
        records: &[HostTrustRecord],
    ) -> Result<bool, AppError> {
        let mut connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| storage_error("TRUST_WRITE_FAILED"))?;
        let mut statement = transaction
            .prepare(
                r#"SELECT fingerprint_sha256
                   FROM host_trust_records
                   WHERE protocol = 'ssh' AND host = ?1 COLLATE NOCASE AND port = ?2 AND algorithm = ?3
                   ORDER BY last_seen_at DESC, rowid DESC
                   LIMIT 1"#,
            )
            .map_err(|_| storage_error("TRUST_QUERY_FAILED"))?;
        for expectation in expected {
            let current = statement
                .query_row(
                    params![expectation.host, expectation.port, expectation.algorithm,],
                    |row| row.get::<_, String>(0),
                )
                .optional()
                .map_err(|_| storage_error("TRUST_QUERY_FAILED"))?;
            if current != expectation.current_fingerprint_sha256 {
                return Ok(false);
            }
        }
        drop(statement);

        for record in records {
            transaction
                .execute(
                    r#"INSERT INTO host_trust_records (
                           id, protocol, host, port, algorithm, fingerprint_sha256,
                           previous_fingerprint_sha256, cert_subject, cert_not_after,
                           source, first_seen_at, last_seen_at
                       ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)"#,
                    params![
                        record.id,
                        trust_protocol_name(record.protocol),
                        record.host,
                        record.port,
                        record.algorithm,
                        record.fingerprint_sha256,
                        record.previous_fingerprint_sha256,
                        record.cert_subject,
                        record.cert_not_after,
                        trust_source_name(&record.source),
                        record.first_seen_at,
                        record.last_seen_at,
                    ],
                )
                .map_err(|_| storage_error("TRUST_WRITE_FAILED"))?;
        }
        transaction
            .commit()
            .map_err(|_| storage_error("TRUST_WRITE_FAILED"))?;
        Ok(true)
    }
}

impl TransferRepository for SqliteProfileRepository {
    fn list(&self) -> Result<Vec<TransferTask>, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        let mut statement = connection
            .prepare(
                r#"SELECT id, profile_id, session_id, direction, local_path, remote_path, state,
                          bytes_transferred, total_bytes, conflict_policy, error_json,
                          created_at_ms, updated_at_ms, remote_size_bytes, remote_mtime_ms,
                          staging_path, resume_state, destination_profile_id,
                          destination_session_id, destination_remote_path
                   FROM transfer_tasks
                   ORDER BY created_at_ms DESC"#,
            )
            .map_err(|_| storage_error("TRANSFER_QUERY_FAILED"))?;
        statement
            .query_map([], map_transfer_task)
            .map_err(|_| storage_error("TRANSFER_QUERY_FAILED"))?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|_| storage_error("TRANSFER_QUERY_FAILED"))
    }

    fn get(&self, id: &str) -> Result<Option<TransferTask>, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        let mut statement = connection
            .prepare(
                r#"SELECT id, profile_id, session_id, direction, local_path, remote_path, state,
                          bytes_transferred, total_bytes, conflict_policy, error_json,
                          created_at_ms, updated_at_ms, remote_size_bytes, remote_mtime_ms,
                          staging_path, resume_state, destination_profile_id,
                          destination_session_id, destination_remote_path
                   FROM transfer_tasks WHERE id = ?1"#,
            )
            .map_err(|_| storage_error("TRANSFER_QUERY_FAILED"))?;
        match statement
            .query_row([id], map_transfer_task)
            .optional()
            .map_err(|_| storage_error("TRANSFER_QUERY_FAILED"))?
        {
            Some(task) => Ok(Some(task)),
            None => Ok(None),
        }
    }

    fn insert(&self, task: &TransferTask) -> Result<(), AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        let bytes_transferred = to_i64(task.bytes_transferred)?;
        let total_bytes = task.total_bytes.map(to_i64).transpose()?;
        let remote_size_bytes = task.remote_size_bytes.map(to_i64).transpose()?;
        let remote_mtime_ms = task.remote_mtime_ms.map(to_i64).transpose()?;
        let created_at_ms = to_i64(task.created_at_ms)?;
        let updated_at_ms = to_i64(task.updated_at_ms)?;
        let error_json = task
            .error
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|_| storage_error("TRANSFER_WRITE_FAILED"))?;
        connection
            .execute(
                r#"INSERT INTO transfer_tasks (
                       id, profile_id, session_id, direction, local_path, remote_path, state,
                       bytes_transferred, total_bytes, conflict_policy, error_json,
                       created_at_ms, updated_at_ms, remote_size_bytes, remote_mtime_ms,
                       staging_path, resume_state, destination_profile_id,
                       destination_session_id, destination_remote_path
                   ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)"#,
                params![
                    task.id,
                    task.profile_id,
                    task.session_id,
                    transfer_direction_name(&task.direction),
                    task.local_path,
                    task.remote_path,
                    transfer_state_name(&task.state),
                    bytes_transferred,
                    total_bytes,
                    conflict_policy_name(&task.conflict_policy),
                    error_json,
                    created_at_ms,
                    updated_at_ms,
                    remote_size_bytes,
                    remote_mtime_ms,
                    task.staging_path,
                    transfer_resume_state_name(&task.resume_state),
                    task.destination_profile_id,
                    task.destination_session_id,
                    task.destination_remote_path,
                ],
            )
            .map(|_| ())
            .map_err(|_| storage_error("TRANSFER_WRITE_FAILED"))
    }

    fn update(&self, task: &TransferTask) -> Result<(), AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        let bytes_transferred = to_i64(task.bytes_transferred)?;
        let total_bytes = task.total_bytes.map(to_i64).transpose()?;
        let remote_size_bytes = task.remote_size_bytes.map(to_i64).transpose()?;
        let remote_mtime_ms = task.remote_mtime_ms.map(to_i64).transpose()?;
        let created_at_ms = to_i64(task.created_at_ms)?;
        let updated_at_ms = to_i64(task.updated_at_ms)?;
        let error_json = task
            .error
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|_| storage_error("TRANSFER_WRITE_FAILED"))?;
        connection
            .execute(
                r#"UPDATE transfer_tasks SET
                       profile_id = ?2, session_id = ?3, direction = ?4, local_path = ?5,
                       remote_path = ?6, state = ?7, bytes_transferred = ?8, total_bytes = ?9,
                       conflict_policy = ?10, error_json = ?11, created_at_ms = ?12,
                       updated_at_ms = ?13, remote_size_bytes = ?14, remote_mtime_ms = ?15,
                       staging_path = ?16, resume_state = ?17, destination_profile_id = ?18,
                       destination_session_id = ?19, destination_remote_path = ?20
                   WHERE id = ?1"#,
                params![
                    task.id,
                    task.profile_id,
                    task.session_id,
                    transfer_direction_name(&task.direction),
                    task.local_path,
                    task.remote_path,
                    transfer_state_name(&task.state),
                    bytes_transferred,
                    total_bytes,
                    conflict_policy_name(&task.conflict_policy),
                    error_json,
                    created_at_ms,
                    updated_at_ms,
                    remote_size_bytes,
                    remote_mtime_ms,
                    task.staging_path,
                    transfer_resume_state_name(&task.resume_state),
                    task.destination_profile_id,
                    task.destination_session_id,
                    task.destination_remote_path,
                ],
            )
            .map(|_| ())
            .map_err(|_| storage_error("TRANSFER_WRITE_FAILED"))
    }

    fn delete_terminal_transfers(&self) -> Result<u64, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        let deleted = connection
            .execute(
                "DELETE FROM transfer_tasks WHERE state IN ('completed', 'failed', 'cancelled')",
                [],
            )
            .map_err(|_| storage_error("TRANSFER_WRITE_FAILED"))?;
        u64::try_from(deleted).map_err(|_| storage_error("TRANSFER_WRITE_FAILED"))
    }
}

impl TunnelRuleRepository for SqliteProfileRepository {
    fn list_tunnel_rules(&self) -> Result<Vec<TunnelRule>, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        let mut statement = connection.prepare(
            "SELECT id, profile_id, name, kind, bind_host, bind_port, target_host, target_port, auto_start FROM tunnel_rules ORDER BY name COLLATE NOCASE",
        ).map_err(|_| storage_error("TUNNEL_RULE_QUERY_FAILED"))?;
        statement
            .query_map([], map_tunnel_rule)
            .map_err(|_| storage_error("TUNNEL_RULE_QUERY_FAILED"))?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|_| storage_error("TUNNEL_RULE_QUERY_FAILED"))
    }

    fn get_tunnel_rule(&self, id: &str) -> Result<Option<TunnelRule>, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        connection.query_row(
            "SELECT id, profile_id, name, kind, bind_host, bind_port, target_host, target_port, auto_start FROM tunnel_rules WHERE id = ?1",
            [id], map_tunnel_rule,
        ).optional().map_err(|_| storage_error("TUNNEL_RULE_QUERY_FAILED"))
    }

    fn insert_tunnel_rule(&self, rule: &TunnelRule) -> Result<(), AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        connection.execute(
            "INSERT INTO tunnel_rules (id, profile_id, name, kind, bind_host, bind_port, target_host, target_port, auto_start) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![rule.id, rule.profile_id, rule.name, tunnel_kind_name(&rule.kind), rule.bind_host, rule.bind_port, rule.target_host, rule.target_port, rule.auto_start],
        ).map(|_| ()).map_err(|_| storage_error("TUNNEL_RULE_WRITE_FAILED"))
    }

    fn update_tunnel_rule(&self, rule: &TunnelRule) -> Result<(), AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        let changed = connection.execute(
            "UPDATE tunnel_rules SET profile_id = ?2, name = ?3, kind = ?4, bind_host = ?5, bind_port = ?6, target_host = ?7, target_port = ?8, auto_start = ?9 WHERE id = ?1",
            params![rule.id, rule.profile_id, rule.name, tunnel_kind_name(&rule.kind), rule.bind_host, rule.bind_port, rule.target_host, rule.target_port, rule.auto_start],
        ).map_err(|_| storage_error("TUNNEL_RULE_WRITE_FAILED"))?;
        if changed == 0 {
            return Err(storage_error("TUNNEL_RULE_NOT_FOUND"));
        }
        Ok(())
    }

    fn delete_tunnel_rule(&self, id: &str) -> Result<bool, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        connection
            .execute("DELETE FROM tunnel_rules WHERE id = ?1", [id])
            .map(|changed| changed > 0)
            .map_err(|_| storage_error("TUNNEL_RULE_WRITE_FAILED"))
    }
}

fn map_tunnel_rule(row: &rusqlite::Row<'_>) -> rusqlite::Result<TunnelRule> {
    Ok(TunnelRule {
        id: row.get(0)?,
        profile_id: row.get(1)?,
        name: row.get(2)?,
        kind: parse_tunnel_kind(3, row.get(3)?)?,
        bind_host: row.get(4)?,
        bind_port: row.get(5)?,
        target_host: row.get(6)?,
        target_port: row.get(7)?,
        auto_start: row.get(8)?,
    })
}

fn tunnel_kind_name(kind: &TunnelKind) -> &'static str {
    match kind {
        TunnelKind::Local => "local",
        TunnelKind::Dynamic => "dynamic",
        TunnelKind::HttpConnect => "http_connect",
        TunnelKind::Remote => "remote",
    }
}

fn parse_tunnel_kind(index: usize, value: String) -> rusqlite::Result<TunnelKind> {
    match value.as_str() {
        "local" => Ok(TunnelKind::Local),
        "dynamic" => Ok(TunnelKind::Dynamic),
        "http_connect" => Ok(TunnelKind::HttpConnect),
        "remote" => Ok(TunnelKind::Remote),
        _ => Err(rusqlite::Error::InvalidColumnType(index, value, Type::Text)),
    }
}

fn trust_protocol_name(protocol: TrustProtocol) -> &'static str {
    match protocol {
        TrustProtocol::Ssh => "ssh",
        TrustProtocol::VncTls => "vnc_tls",
        TrustProtocol::RdpTls => "rdp_tls",
        TrustProtocol::FtpsTls => "ftps_tls",
    }
}

fn parse_trust_protocol(index: usize, value: String) -> rusqlite::Result<TrustProtocol> {
    match value.as_str() {
        "ssh" => Ok(TrustProtocol::Ssh),
        "vnc_tls" => Ok(TrustProtocol::VncTls),
        "rdp_tls" => Ok(TrustProtocol::RdpTls),
        "ftps_tls" => Ok(TrustProtocol::FtpsTls),
        _ => Err(rusqlite::Error::InvalidColumnType(index, value, Type::Text)),
    }
}

fn map_trust_record(row: &rusqlite::Row<'_>) -> rusqlite::Result<HostTrustRecord> {
    Ok(HostTrustRecord {
        id: row.get(0)?,
        protocol: parse_trust_protocol(1, row.get(1)?)?,
        host: row.get(2)?,
        port: row.get(3)?,
        algorithm: row.get(4)?,
        fingerprint_sha256: row.get(5)?,
        previous_fingerprint_sha256: row.get(6)?,
        cert_subject: row.get(7)?,
        cert_not_after: row.get(8)?,
        source: parse_trust_source(9, row.get(9)?)?,
        first_seen_at: row.get(10)?,
        last_seen_at: row.get(11)?,
    })
}

fn map_transfer_task(row: &rusqlite::Row<'_>) -> rusqlite::Result<TransferTask> {
    let error_json: Option<String> = row.get(10)?;
    let error = error_json
        .map(|json| {
            serde_json::from_str(&json).map_err(|error| {
                rusqlite::Error::FromSqlConversionFailure(10, Type::Text, Box::new(error))
            })
        })
        .transpose()?;
    Ok(TransferTask {
        id: row.get(0)?,
        profile_id: row.get(1)?,
        session_id: row.get(2)?,
        direction: parse_transfer_direction(3, row.get(3)?)?,
        local_path: row.get(4)?,
        remote_path: row.get(5)?,
        state: parse_transfer_state(6, row.get(6)?)?,
        bytes_transferred: from_i64(7, row.get(7)?)?,
        total_bytes: row
            .get::<_, Option<i64>>(8)?
            .map(|value| from_i64(8, value))
            .transpose()?,
        conflict_policy: parse_conflict_policy(9, row.get(9)?)?,
        error,
        created_at_ms: from_i64(11, row.get(11)?)?,
        updated_at_ms: from_i64(12, row.get(12)?)?,
        remote_size_bytes: row
            .get::<_, Option<i64>>(13)?
            .map(|value| from_i64(13, value))
            .transpose()?,
        remote_mtime_ms: row
            .get::<_, Option<i64>>(14)?
            .map(|value| from_i64(14, value))
            .transpose()?,
        staging_path: row.get(15)?,
        resume_state: parse_transfer_resume_state(16, row.get(16)?)?,
        destination_profile_id: row.get(17)?,
        destination_session_id: row.get(18)?,
        destination_remote_path: row.get(19)?,
    })
}

fn transfer_resume_state_name(state: &TransferResumeState) -> &'static str {
    match state {
        TransferResumeState::NotApplicable => "not_applicable",
        TransferResumeState::SafeToResume => "safe_to_resume",
        TransferResumeState::RestartFromBeginning => "restart_from_beginning",
        TransferResumeState::IdentityChanged => "identity_changed",
    }
}

fn parse_transfer_resume_state(
    index: usize,
    value: String,
) -> rusqlite::Result<TransferResumeState> {
    match value.as_str() {
        "not_applicable" => Ok(TransferResumeState::NotApplicable),
        "safe_to_resume" => Ok(TransferResumeState::SafeToResume),
        "restart_from_beginning" => Ok(TransferResumeState::RestartFromBeginning),
        "identity_changed" => Ok(TransferResumeState::IdentityChanged),
        _ => Err(rusqlite::Error::InvalidColumnType(index, value, Type::Text)),
    }
}

fn transfer_direction_name(direction: &TransferDirection) -> &'static str {
    match direction {
        TransferDirection::Upload => "upload",
        TransferDirection::Download => "download",
        TransferDirection::RemoteToRemote => "remote_to_remote",
    }
}

fn parse_transfer_direction(index: usize, value: String) -> rusqlite::Result<TransferDirection> {
    match value.as_str() {
        "upload" => Ok(TransferDirection::Upload),
        "download" => Ok(TransferDirection::Download),
        "remote_to_remote" => Ok(TransferDirection::RemoteToRemote),
        _ => Err(rusqlite::Error::InvalidColumnType(index, value, Type::Text)),
    }
}

fn transfer_state_name(state: &TransferState) -> &'static str {
    match state {
        TransferState::Queued => "queued",
        TransferState::Running => "running",
        TransferState::Paused => "paused",
        TransferState::Completed => "completed",
        TransferState::Failed => "failed",
        TransferState::Cancelled => "cancelled",
    }
}

fn parse_transfer_state(index: usize, value: String) -> rusqlite::Result<TransferState> {
    match value.as_str() {
        "queued" => Ok(TransferState::Queued),
        "running" => Ok(TransferState::Running),
        "paused" => Ok(TransferState::Paused),
        "completed" => Ok(TransferState::Completed),
        "failed" => Ok(TransferState::Failed),
        "cancelled" => Ok(TransferState::Cancelled),
        _ => Err(rusqlite::Error::InvalidColumnType(index, value, Type::Text)),
    }
}

fn conflict_policy_name(policy: &ConflictPolicy) -> &'static str {
    match policy {
        ConflictPolicy::Ask => "ask",
        ConflictPolicy::Overwrite => "overwrite",
        ConflictPolicy::Skip => "skip",
        ConflictPolicy::Rename => "rename",
    }
}

fn parse_conflict_policy(index: usize, value: String) -> rusqlite::Result<ConflictPolicy> {
    match value.as_str() {
        "ask" => Ok(ConflictPolicy::Ask),
        "overwrite" => Ok(ConflictPolicy::Overwrite),
        "skip" => Ok(ConflictPolicy::Skip),
        "rename" => Ok(ConflictPolicy::Rename),
        _ => Err(rusqlite::Error::InvalidColumnType(index, value, Type::Text)),
    }
}

fn to_i64(value: u64) -> Result<i64, AppError> {
    i64::try_from(value).map_err(|_| storage_error("TRANSFER_NUMBER_OUT_OF_RANGE"))
}

fn from_i64(index: usize, value: i64) -> rusqlite::Result<u64> {
    u64::try_from(value).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(index, Type::Integer, Box::new(error))
    })
}

fn restore_database(source: &Connection, destination: &mut Connection) -> Result<(), AppError> {
    let restore =
        rusqlite::backup::Backup::new(source, destination).map_err(|_| backup_restore_error())?;
    restore
        .run_to_completion(128, Duration::from_millis(10), None)
        .map_err(|_| backup_restore_error())
}

fn validate_database_integrity(connection: &Connection) -> Result<(), AppError> {
    let integrity: String = connection
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .map_err(|_| backup_invalid_error())?;
    if integrity != "ok" {
        return Err(backup_invalid_error());
    }
    let mut statement = connection
        .prepare("PRAGMA foreign_key_check")
        .map_err(|_| backup_invalid_error())?;
    let mut rows = statement.query([]).map_err(|_| backup_invalid_error())?;
    if rows.next().map_err(|_| backup_invalid_error())?.is_some() {
        return Err(backup_invalid_error());
    }
    Ok(())
}

fn diagnostics_integrity_status(connection: &Connection) -> &'static str {
    match connection.query_row("PRAGMA quick_check(1)", [], |row| row.get::<_, String>(0)) {
        Ok(result) if result == "ok" => "ok",
        Ok(_) => "issue_detected",
        Err(_) => "unavailable",
    }
}

fn diagnostics_foreign_key_status(connection: &Connection) -> &'static str {
    let mut statement = match connection.prepare("PRAGMA foreign_key_check") {
        Ok(statement) => statement,
        Err(_) => return "unavailable",
    };
    let mut rows = match statement.query([]) {
        Ok(rows) => rows,
        Err(_) => return "unavailable",
    };
    match rows.next() {
        Ok(Some(_)) => "issue_detected",
        Ok(None) => "ok",
        Err(_) => "unavailable",
    }
}

fn migrate(connection: &mut Connection) -> Result<(), AppError> {
    connection
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (\
                version INTEGER PRIMARY KEY NOT NULL,\
                applied_at TEXT NOT NULL\
            );",
        )
        .map_err(|_| storage_error("DATABASE_MIGRATION_FAILED"))?;
    let current = current_schema_version(connection)?;
    for migration in MIGRATIONS
        .iter()
        .filter(|migration| migration.version > current)
    {
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| storage_error("DATABASE_MIGRATION_FAILED"))?;
        transaction
            .execute_batch(migration.sql)
            .map_err(|_| storage_error("DATABASE_MIGRATION_FAILED"))?;
        transaction
            .execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, CURRENT_TIMESTAMP)",
                [migration.version],
            )
            .map_err(|_| storage_error("DATABASE_MIGRATION_FAILED"))?;
        transaction
            .commit()
            .map_err(|_| storage_error("DATABASE_MIGRATION_FAILED"))?;
    }
    Ok(())
}

fn current_schema_version(connection: &Connection) -> Result<i64, AppError> {
    connection
        .query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |row| row.get(0),
        )
        .map_err(|_| storage_error("DATABASE_VERSION_QUERY_FAILED"))
}

fn environment_name(environment: &EnvironmentKind) -> &'static str {
    match environment {
        EnvironmentKind::Production => "production",
        EnvironmentKind::Staging => "staging",
        EnvironmentKind::Development => "development",
    }
}

fn authentication_method_name(method: &AuthenticationMethod) -> &'static str {
    match method {
        AuthenticationMethod::Password => "password",
        AuthenticationMethod::PrivateKey => "private_key",
        AuthenticationMethod::Agent => "agent",
    }
}

fn parse_authentication_method(
    index: usize,
    value: String,
) -> rusqlite::Result<AuthenticationMethod> {
    match value.as_str() {
        "password" => Ok(AuthenticationMethod::Password),
        "private_key" => Ok(AuthenticationMethod::PrivateKey),
        "agent" => Ok(AuthenticationMethod::Agent),
        _ => Err(rusqlite::Error::InvalidColumnType(index, value, Type::Text)),
    }
}

fn trust_source_name(source: &HostTrustSource) -> &'static str {
    match source {
        HostTrustSource::ImportedKnownHosts => "imported_known_hosts",
        HostTrustSource::FilexDecision => "filex_decision",
    }
}

fn parse_trust_source(index: usize, value: String) -> rusqlite::Result<HostTrustSource> {
    match value.as_str() {
        "imported_known_hosts" => Ok(HostTrustSource::ImportedKnownHosts),
        "filex_decision" => Ok(HostTrustSource::FilexDecision),
        _ => Err(rusqlite::Error::InvalidColumnType(index, value, Type::Text)),
    }
}

fn parse_environment(index: usize, value: String) -> rusqlite::Result<EnvironmentKind> {
    match value.as_str() {
        "production" => Ok(EnvironmentKind::Production),
        "staging" => Ok(EnvironmentKind::Staging),
        "development" => Ok(EnvironmentKind::Development),
        _ => Err(rusqlite::Error::InvalidColumnType(index, value, Type::Text)),
    }
}

pub(crate) fn storage_error(code: &str) -> AppError {
    AppError {
        code: code.to_owned(),
        message_key: "errors.profileStorageUnavailable".to_owned(),
        retryable: true,
        remote_state: RemoteState::NotApplicable,
        field: None,
    }
}

fn backup_invalid_error() -> AppError {
    AppError {
        code: "BACKUP_INVALID".to_owned(),
        message_key: "errors.backupInvalid".to_owned(),
        retryable: false,
        remote_state: RemoteState::NotApplicable,
        field: Some("backupPath".to_owned()),
    }
}

fn backup_restore_error() -> AppError {
    AppError {
        code: "BACKUP_RESTORE_FAILED".to_owned(),
        message_key: "errors.backupRestoreFailed".to_owned(),
        retryable: true,
        remote_state: RemoteState::Unknown,
        field: None,
    }
}

fn backup_rollback_error() -> AppError {
    AppError {
        code: "BACKUP_ROLLBACK_FAILED".to_owned(),
        message_key: "errors.backupRollbackFailed".to_owned(),
        retryable: false,
        remote_state: RemoteState::Unknown,
        field: None,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use filex_contracts::{
        AuthenticationMethod, ConflictPolicy, CreateConnectionProfileInput, CreateTransferInput,
        EnvironmentKind, HostTrustEvaluation, HostTrustSource, RecordHostTrustInput,
        TransferDirection, TransferState, UpdateConnectionProfileInput,
    };
    use filex_core::{HostTrustService, ProfileService, TransferService};

    use super::{MIGRATIONS, SqliteProfileRepository};

    fn input() -> CreateConnectionProfileInput {
        CreateConnectionProfileInput {
            name: "Persistent host".to_owned(),
            group: "Lab".to_owned(),
            host: "192.0.2.10".to_owned(),
            port: 22,
            username: "operator".to_owned(),
            environment: EnvironmentKind::Development,
            tags: vec!["linux".to_owned(), "edge".to_owned()],
            authentication_method: AuthenticationMethod::Password,
            identity_file: None,
            key_id: None,
            proxy_jump: None,
            proxy_jump_profile_ids: Vec::new(),
            proxy_profile_id: None,
            x11_forwarding: None,
        }
    }

    #[test]
    fn applies_schema_migrations_once() {
        let repository = SqliteProfileRepository::open_in_memory().expect("database opens");
        assert_eq!(
            repository.schema_version().expect("version reads"),
            MIGRATIONS.len() as i64
        );
    }

    #[test]
    fn safe_settings_survive_database_reopen() {
        use filex_core::{SettingsService, default_safe_settings};

        let directory = tempfile::tempdir().expect("temporary directory");
        let database_path = directory.path().join("settings.sqlite3");
        {
            let repository =
                Arc::new(SqliteProfileRepository::open(&database_path).expect("database opens"));
            let settings = SettingsService::new(repository);
            let mut value = default_safe_settings();
            value.theme = "light".to_owned();
            value.connections_pane_width = 300;
            settings.save(value).expect("settings save");
        }
        let repository =
            Arc::new(SqliteProfileRepository::open(&database_path).expect("database reopens"));
        let settings = SettingsService::new(repository);
        let value = settings.load().expect("settings load");
        assert_eq!(value.theme, "light");
        assert_eq!(value.connections_pane_width, 300);
    }

    #[test]
    fn transfer_queue_survives_database_reopen() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let database_path = directory.path().join("filex.sqlite3");
        let profile_id;
        {
            let repository =
                Arc::new(SqliteProfileRepository::open(&database_path).expect("database opens"));
            let profiles = ProfileService::new(repository.clone());
            profile_id = profiles.create(input()).expect("profile is stored").id;
            let transfers = TransferService::new(repository);
            let task = transfers
                .enqueue(CreateTransferInput {
                    profile_id: profile_id.clone(),
                    direction: TransferDirection::Upload,
                    local_path: "C:/fixtures/archive.tar".to_owned(),
                    remote_path: "/tmp/archive.tar".to_owned(),
                    conflict_policy: ConflictPolicy::Ask,
                    total_bytes: Some(4096),
                    destination_profile_id: None,
                    destination_remote_path: None,
                })
                .expect("transfer is queued");
            assert_eq!(task.state, TransferState::Queued);
        }
        let repository =
            Arc::new(SqliteProfileRepository::open(&database_path).expect("database reopens"));
        let transfers = TransferService::new(repository);
        let tasks = transfers.list().expect("queue loads");
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].profile_id, profile_id);
        assert_eq!(tasks[0].total_bytes, Some(4096));
    }

    #[test]
    fn profiles_survive_database_reopen() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let database_path = directory.path().join("filex.sqlite3");
        {
            let repository = SqliteProfileRepository::open(&database_path).expect("database opens");
            let service = ProfileService::new(Arc::new(repository));
            service.create(input()).expect("profile is stored");
        }
        let repository = SqliteProfileRepository::open(&database_path).expect("database reopens");
        let service = ProfileService::new(Arc::new(repository));
        let profiles = service.list().expect("profiles load");
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].name, "Persistent host");
        assert_eq!(profiles[0].tags, vec!["edge", "linux"]);
        assert!(profiles[0].credential_ref.is_none());
    }

    #[test]
    fn trust_ledger_detects_changed_fingerprint() {
        let repository =
            Arc::new(SqliteProfileRepository::open_in_memory().expect("database opens"));
        let trust = HostTrustService::new(repository);
        assert_eq!(
            trust
                .evaluate("example.internal", 22, "ssh-ed25519", "SHA256:first")
                .expect("evaluation works"),
            HostTrustEvaluation::Unknown
        );
        trust
            .record(RecordHostTrustInput {
                protocol: filex_contracts::TrustProtocol::Ssh,
                host: "example.internal".to_owned(),
                port: 22,
                algorithm: "ssh-ed25519".to_owned(),
                fingerprint_sha256: "SHA256:first".to_owned(),
                cert_subject: None,
                cert_not_after: None,
                source: HostTrustSource::FilexDecision,
                observed_at: "2026-11-01T13:00:00Z".to_owned(),
            })
            .expect("trust is recorded");
        assert_eq!(
            trust
                .evaluate("example.internal", 22, "ssh-ed25519", "SHA256:second")
                .expect("evaluation works"),
            HostTrustEvaluation::Changed
        );
        trust
            .record(RecordHostTrustInput {
                protocol: filex_contracts::TrustProtocol::Ssh,
                host: "example.internal".to_owned(),
                port: 22,
                algorithm: "ssh-ed25519".to_owned(),
                fingerprint_sha256: "SHA256:second".to_owned(),
                cert_subject: None,
                cert_not_after: None,
                source: HostTrustSource::FilexDecision,
                observed_at: "2026-11-02T13:00:00Z".to_owned(),
            })
            .expect("replacement is appended");
        let records = trust.list().expect("ledger loads");
        assert_eq!(records.len(), 2);
        assert_eq!(
            records[0].previous_fingerprint_sha256.as_deref(),
            Some("SHA256:first")
        );
    }

    #[test]
    fn profile_crud_and_duplicate_are_durable() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let database_path = directory.path().join("crud.sqlite3");
        let repository = SqliteProfileRepository::open(&database_path).expect("database opens");
        let service = ProfileService::new(Arc::new(repository));
        let created = service.create(input()).expect("profile is created");
        let updated = service
            .update(
                &created.id,
                UpdateConnectionProfileInput {
                    name: "Renamed host".to_owned(),
                    group: "Production".to_owned(),
                    host: created.host.clone(),
                    port: 2222,
                    username: created.username.clone(),
                    environment: EnvironmentKind::Production,
                    favorite: true,
                    tags: vec!["updated".to_owned()],
                    authentication_method: AuthenticationMethod::Agent,
                    identity_file: None,
                    key_id: None,
                    proxy_jump: Some("bastion".to_owned()),
                    proxy_jump_profile_ids: Vec::new(),
                    proxy_profile_id: None,
                    x11_forwarding: None,
                },
            )
            .expect("profile is updated");
        assert_eq!(updated.port, 2222);
        assert!(updated.favorite);
        let duplicate = service
            .duplicate(&created.id)
            .expect("profile is duplicated");
        assert_ne!(duplicate.id, created.id);
        assert!(duplicate.credential_ref.is_none());
        service.delete(&created.id).expect("source is deleted");
        drop(service);

        let reopened = ProfileService::new(Arc::new(
            SqliteProfileRepository::open(&database_path).expect("database reopens"),
        ));
        let profiles = reopened.list().expect("profiles load");
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].id, duplicate.id);
        assert_eq!(profiles[0].proxy_jump.as_deref(), Some("bastion"));
    }

    #[test]
    fn central_keys_and_proxy_profiles_persist_and_null_references_on_delete() {
        use filex_contracts::{
            CreateProxyProfileInput, ProxyKind, RotateSshKeyInput, SshKeyMetadataInspection,
        };
        use filex_core::{ProxyProfileService, SshKeyService};

        let directory = tempfile::tempdir().expect("temporary directory");
        let database_path = directory.path().join("key_proxy.sqlite3");
        let repo = Arc::new(SqliteProfileRepository::open(&database_path).expect("database opens"));
        let profiles = ProfileService::new(repo.clone());
        let keys = SshKeyService::new(repo.clone());
        let proxies = ProxyProfileService::new(repo.clone());

        let key = keys
            .register(
                "Primary Deploy Key",
                "/keys/deploy_ed25519",
                &SshKeyMetadataInspection {
                    algorithm: "ssh-ed25519".to_owned(),
                    fingerprint_sha256: "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
                        .to_owned(),
                    encrypted: false,
                    supported: true,
                },
                None,
            )
            .expect("key is registered");
        let proxy = proxies
            .create(
                &CreateProxyProfileInput {
                    label: "Bastion SOCKS5".to_owned(),
                    kind: ProxyKind::Socks5,
                    host: "127.0.0.1".to_owned(),
                    port: 1080,
                    username: Some("operator".to_owned()),
                    password: Some("secret".to_owned()),
                    save_password: true,
                },
                Some("filex-proxy-cred-test".to_owned()),
            )
            .expect("proxy profile created");

        let mut profile_input = input();
        profile_input.authentication_method = AuthenticationMethod::PrivateKey;
        profile_input.key_id = Some(key.id.clone());
        profile_input.proxy_profile_id = Some(proxy.id.clone());
        let profile = profiles
            .create(profile_input)
            .expect("profile references key and proxy");

        assert_eq!(keys.count_references(&key.id).expect("key ref count"), 1);
        assert_eq!(
            proxies
                .count_references(&proxy.id)
                .expect("proxy ref count"),
            1
        );

        let rotated = keys
            .rotate(
                &RotateSshKeyInput {
                    key_id: key.id.clone(),
                    label: None,
                    new_key_path: "/keys/deploy_ed25519_next".to_owned(),
                    passphrase: None,
                    save_passphrase: false,
                },
                &SshKeyMetadataInspection {
                    algorithm: "ssh-ed25519".to_owned(),
                    fingerprint_sha256: "SHA256:BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB"
                        .to_owned(),
                    encrypted: false,
                    supported: true,
                },
                None,
            )
            .expect("key rotates");
        assert_eq!(rotated.key_path, "/keys/deploy_ed25519_next");

        keys.delete(&key.id).expect("key deletes");
        proxies.delete(&proxy.id).expect("proxy deletes");
        drop(profiles);
        drop(keys);
        drop(proxies);
        drop(repo);

        let reopened = Arc::new(
            SqliteProfileRepository::open(&database_path).expect("database reopens after delete"),
        );
        let loaded_profile = ProfileService::new(reopened)
            .get(&profile.id)
            .expect("profile survives parent deletion");
        assert!(loaded_profile.key_id.is_none());
        assert!(loaded_profile.proxy_profile_id.is_none());
    }

    #[test]
    fn clear_completed_transfers_preserves_active_and_paused() {
        let repo = Arc::new(SqliteProfileRepository::open_in_memory().expect("in-memory db"));
        let profiles = ProfileService::new(repo.clone());
        let profile = profiles.create(input()).expect("profile creates");
        let transfers = TransferService::new(repo);

        let queued = transfers
            .enqueue(CreateTransferInput {
                profile_id: profile.id.clone(),
                direction: TransferDirection::Download,
                local_path: "C:\\tmp\\queued.bin".to_owned(),
                remote_path: "/tmp/queued.bin".to_owned(),
                total_bytes: Some(100),
                conflict_policy: ConflictPolicy::Ask,
                destination_profile_id: None,
                destination_remote_path: None,
            })
            .expect("queued");
        let paused = transfers
            .enqueue(CreateTransferInput {
                profile_id: profile.id.clone(),
                direction: TransferDirection::Upload,
                local_path: "C:\\tmp\\paused.bin".to_owned(),
                remote_path: "/tmp/paused.bin".to_owned(),
                total_bytes: Some(200),
                conflict_policy: ConflictPolicy::Overwrite,
                destination_profile_id: None,
                destination_remote_path: None,
            })
            .expect("paused enqueued");
        transfers.pause(&paused.id, 64).expect("paused");

        let done = transfers
            .enqueue(CreateTransferInput {
                profile_id: profile.id.clone(),
                direction: TransferDirection::Download,
                local_path: "C:\\tmp\\done.bin".to_owned(),
                remote_path: "/tmp/done.bin".to_owned(),
                total_bytes: Some(50),
                conflict_policy: ConflictPolicy::Rename,
                destination_profile_id: None,
                destination_remote_path: None,
            })
            .expect("done");
        transfers.start(&done.id, "sess-1").expect("done started");
        transfers.complete(&done.id, 50).expect("done completed");

        let cancelled = transfers
            .enqueue(CreateTransferInput {
                profile_id: profile.id,
                direction: TransferDirection::Download,
                local_path: "C:\\tmp\\cancel.bin".to_owned(),
                remote_path: "/tmp/cancel.bin".to_owned(),
                total_bytes: None,
                conflict_policy: ConflictPolicy::Skip,
                destination_profile_id: None,
                destination_remote_path: None,
            })
            .expect("cancel");
        transfers.cancel(&cancelled.id).expect("cancelled");

        let remaining = transfers.clear_completed().expect("clears terminal rows");
        let remaining_ids: Vec<&str> = remaining.iter().map(|item| item.id.as_str()).collect();
        assert!(remaining_ids.contains(&queued.id.as_str()));
        assert!(remaining_ids.contains(&paused.id.as_str()));
        assert!(!remaining_ids.contains(&done.id.as_str()));
        assert!(!remaining_ids.contains(&cancelled.id.as_str()));
        assert_eq!(remaining.len(), 2);
    }

    #[test]
    fn transfer_checkpoint_identity_persists_across_reopen_and_blocks_changed_resume() {
        use filex_contracts::TransferResumeState;

        let directory = tempfile::tempdir().expect("temporary directory");
        let database_path = directory.path().join("transfer_resume.sqlite3");
        let repo = Arc::new(SqliteProfileRepository::open(&database_path).expect("database opens"));
        let profile = ProfileService::new(repo.clone())
            .create(input())
            .expect("profile created");
        let transfers = TransferService::new(repo.clone());

        let task = transfers
            .enqueue(CreateTransferInput {
                profile_id: profile.id,
                direction: TransferDirection::Download,
                local_path: "C:\\tmp\\dump.tar.zst".to_owned(),
                remote_path: "/var/backups/dump.tar.zst".to_owned(),
                conflict_policy: ConflictPolicy::Overwrite,
                total_bytes: Some(4096),
                destination_profile_id: None,
                destination_remote_path: None,
            })
            .expect("transfer queued");
        transfers
            .start(&task.id, "sess-active")
            .expect("transfer starts");
        transfers
            .record_resume_metadata(
                &task.id,
                Some(4096),
                Some(1_700_000_000_000),
                Some("C:\\tmp\\.filex-part-1".to_owned()),
                TransferResumeState::SafeToResume,
            )
            .expect("checkpoint recorded");
        transfers
            .progress(&task.id, 1536)
            .expect("progress updated");
        drop(transfers);
        drop(repo);

        let reopened =
            Arc::new(SqliteProfileRepository::open(&database_path).expect("database reopens"));
        let recovered_service = TransferService::new(reopened);
        let recovered = recovered_service
            .recover_interrupted()
            .expect("recovers interrupted running transfer");
        assert_eq!(recovered.len(), 1);
        assert_eq!(recovered[0].state, TransferState::Paused);
        assert_eq!(recovered[0].bytes_transferred, 1536);
        assert_eq!(recovered[0].remote_size_bytes, Some(4096));
        assert_eq!(recovered[0].remote_mtime_ms, Some(1_700_000_000_000));
        assert_eq!(
            recovered[0].staging_path.as_deref(),
            Some("C:\\tmp\\.filex-part-1")
        );
        assert_eq!(recovered[0].resume_state, TransferResumeState::SafeToResume);

        let resumed = recovered_service
            .prepare_checkpoint_resume(&task.id, "sess-next", None)
            .expect("safe_to_resume preserves progress");
        assert_eq!(resumed.bytes_transferred, 1536);
        assert_eq!(
            resumed.staging_path.as_deref(),
            Some("C:\\tmp\\.filex-part-1")
        );

        let changed = recovered_service
            .mark_identity_changed(
                &task.id,
                filex_contracts::AppError {
                    code: "TRANSFER_IDENTITY_CHANGED".to_owned(),
                    message_key: "errors.transferIdentityChanged".to_owned(),
                    retryable: false,
                    remote_state: filex_contracts::RemoteState::Unchanged,
                    field: None,
                },
            )
            .expect("identity changed marks task paused");
        assert_eq!(changed.resume_state, TransferResumeState::IdentityChanged);
        assert!(
            recovered_service
                .prepare_checkpoint_resume(&task.id, "sess-next-2", None)
                .is_err()
        );

        let reset = recovered_service
            .reset_staging(&task.id)
            .expect("explicit reset re-queues task");
        assert_eq!(reset.state, TransferState::Queued);
        assert_eq!(reset.bytes_transferred, 0);
        assert!(reset.staging_path.is_none());
        assert_eq!(reset.resume_state, TransferResumeState::NotApplicable);
    }

    #[test]
    fn remote_to_remote_transfer_persists_two_endpoints_and_reopens() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let database_path = directory.path().join("remote_relay.sqlite3");
        let repo = Arc::new(SqliteProfileRepository::open(&database_path).expect("database opens"));
        let source_profile = ProfileService::new(repo.clone())
            .create(input())
            .expect("source profile created");
        let mut destination_input = input();
        destination_input.name = "Staging Box".to_owned();
        destination_input.host = "staging.example.net".to_owned();
        let destination_profile = ProfileService::new(repo.clone())
            .create(destination_input)
            .expect("destination profile created");

        let transfers = TransferService::new(repo.clone());
        let queued = transfers
            .enqueue(CreateTransferInput {
                profile_id: source_profile.id.clone(),
                direction: TransferDirection::RemoteToRemote,
                local_path: String::new(),
                remote_path: "/var/log/app.tar.zst".to_owned(),
                conflict_policy: ConflictPolicy::Overwrite,
                total_bytes: Some(8192),
                destination_profile_id: Some(destination_profile.id.clone()),
                destination_remote_path: Some("/backups/app.tar.zst".to_owned()),
            })
            .expect("remote-to-remote transfer queued");
        assert_eq!(queued.direction, TransferDirection::RemoteToRemote);
        assert!(queued.local_path.is_empty());
        assert_eq!(
            queued.destination_profile_id.as_deref(),
            Some(destination_profile.id.as_str())
        );
        assert_eq!(
            queued.destination_remote_path.as_deref(),
            Some("/backups/app.tar.zst")
        );

        let started = transfers
            .start_with_destination(&queued.id, "sess-src", Some("sess-dst"))
            .expect("relay starts");
        assert_eq!(started.session_id.as_deref(), Some("sess-src"));
        assert_eq!(started.destination_session_id.as_deref(), Some("sess-dst"));
        drop(transfers);
        drop(repo);

        let reopened =
            Arc::new(SqliteProfileRepository::open(&database_path).expect("database reopens"));
        let recovered = TransferService::new(reopened)
            .recover_interrupted()
            .expect("recovers interrupted relay");
        assert_eq!(recovered.len(), 1);
        assert_eq!(recovered[0].direction, TransferDirection::RemoteToRemote);
        assert!(recovered[0].session_id.is_none());
        assert!(recovered[0].destination_session_id.is_none());
        assert_eq!(
            recovered[0].destination_profile_id.as_deref(),
            Some(destination_profile.id.as_str())
        );
        assert_eq!(
            recovered[0].destination_remote_path.as_deref(),
            Some("/backups/app.tar.zst")
        );
    }

    #[test]
    fn phase7_and_phase8_schema_persists_tunnels_x11_multi_protocol_trust_and_profiles() {
        use filex_contracts::{
            CreateFtpProfileInput, CreateRemoteDesktopProfileInput, CreateSerialProfileInput,
            CreateTelnetProfileInput, CreateTunnelRuleInput, FtpSecurityMode,
            RemoteDesktopProtocol, SerialDataBits, SerialFlowControl, SerialParity, SerialStopBits,
            TrustProtocol, TunnelKind, X11ForwardingConfig,
        };
        use filex_core::{
            FtpProfileService, RemoteDesktopProfileService, SerialProfileService,
            TelnetProfileService, TunnelRuleService,
        };

        let directory = tempfile::tempdir().expect("tempdir");
        let database_path = directory.path().join("phase78.sqlite3");

        let ssh_id;
        {
            let repo =
                Arc::new(SqliteProfileRepository::open(&database_path).expect("database opens"));
            let profiles = ProfileService::new(repo.clone());
            let mut ssh_in = input();
            ssh_in.x11_forwarding = Some(X11ForwardingConfig {
                enabled: true,
                display: Some(":1".to_owned()),
                single_connection: true,
            });
            let ssh = profiles.create(ssh_in).expect("ssh profile with x11");
            ssh_id = ssh.id.clone();

            let tunnels = TunnelRuleService::new(repo.clone());
            let rule = tunnels
                .create(CreateTunnelRuleInput {
                    profile_id: ssh_id.clone(),
                    name: "Local HTTP CONNECT".to_owned(),
                    kind: TunnelKind::HttpConnect,
                    bind_host: "127.0.0.1".to_owned(),
                    bind_port: 8118,
                    target_host: None,
                    target_port: None,
                    auto_start: true,
                })
                .expect("http_connect tunnel rule created");
            assert_eq!(rule.kind, TunnelKind::HttpConnect);

            let trust = HostTrustService::new(repo.clone());
            for (proto, port, fp) in [
                (TrustProtocol::VncTls, 5900, "SHA256:vnc1"),
                (TrustProtocol::RdpTls, 3389, "SHA256:rdp1"),
                (TrustProtocol::FtpsTls, 21, "SHA256:ftps1"),
            ] {
                assert_eq!(
                    trust
                        .evaluate_for_protocol(proto, "desk.internal", port, "x509-rsa", fp)
                        .expect("eval unknown"),
                    HostTrustEvaluation::Unknown
                );
                trust
                    .record(RecordHostTrustInput {
                        protocol: proto,
                        host: "desk.internal".to_owned(),
                        port,
                        algorithm: "x509-rsa".to_owned(),
                        fingerprint_sha256: fp.to_owned(),
                        cert_subject: Some("desk.internal".to_owned()),
                        cert_not_after: Some("2028-01-01T00:00:00Z".to_owned()),
                        source: HostTrustSource::FilexDecision,
                        observed_at: "2026-12-06T00:00:00Z".to_owned(),
                    })
                    .expect("trust recorded");
                assert_eq!(
                    trust
                        .evaluate_for_protocol(proto, "desk.internal", port, "x509-rsa", fp)
                        .expect("eval trusted"),
                    HostTrustEvaluation::Trusted
                );
            }

            let rd = RemoteDesktopProfileService::new(repo.clone());
            rd.create(CreateRemoteDesktopProfileInput {
                name: "Loopback VNC".to_owned(),
                group: "Lab".to_owned(),
                protocol: RemoteDesktopProtocol::Vnc,
                host: "127.0.0.1".to_owned(),
                port: 5900,
                username: String::new(),
                domain: None,
                ssh_relay_profile_id: Some(ssh_id.clone()),
                proxy_profile_id: None,
                allow_insecure_direct: false,
                clipboard_sync: true,
                width: 1280,
                height: 800,
                tags: vec!["vnc".to_owned()],
            })
            .expect("vnc profile created");
            rd.create(CreateRemoteDesktopProfileInput {
                name: "Win RDP".to_owned(),
                group: "Lab".to_owned(),
                protocol: RemoteDesktopProtocol::Rdp,
                host: "win.internal".to_owned(),
                port: 3389,
                username: "Administrator".to_owned(),
                domain: Some("CORP".to_owned()),
                ssh_relay_profile_id: None,
                proxy_profile_id: None,
                allow_insecure_direct: false,
                clipboard_sync: false,
                width: 1920,
                height: 1080,
                tags: vec!["rdp".to_owned()],
            })
            .expect("rdp profile created");

            let ftp = FtpProfileService::new(repo.clone());
            ftp.create(CreateFtpProfileInput {
                name: "Files FTPS".to_owned(),
                group: "Lab".to_owned(),
                host: "ftp.internal".to_owned(),
                port: 21,
                username: "uploader".to_owned(),
                security_mode: FtpSecurityMode::ExplicitTls,
                passive_mode: true,
                proxy_profile_id: None,
                tags: vec!["ftps".to_owned()],
            })
            .expect("ftp profile created");

            let telnet = TelnetProfileService::new(repo.clone());
            telnet
                .create(CreateTelnetProfileInput {
                    name: "Switch Console".to_owned(),
                    group: "Network".to_owned(),
                    host: "10.0.0.1".to_owned(),
                    port: 23,
                    proxy_profile_id: None,
                    terminal_type: "xterm-256color".to_owned(),
                    encoding: "utf-8".to_owned(),
                    tags: vec!["switch".to_owned()],
                })
                .expect("telnet profile created");

            let serial = SerialProfileService::new(repo.clone());
            serial
                .create(CreateSerialProfileInput {
                    name: "USB Console".to_owned(),
                    group: "Hardware".to_owned(),
                    port_name: "COM3".to_owned(),
                    baud_rate: 115200,
                    data_bits: SerialDataBits::Eight,
                    stop_bits: SerialStopBits::One,
                    parity: SerialParity::None,
                    flow_control: SerialFlowControl::None,
                    encoding: "utf-8".to_owned(),
                    tags: vec!["serial".to_owned()],
                })
                .expect("serial profile created");
        }

        let reopened =
            Arc::new(SqliteProfileRepository::open(&database_path).expect("database reopens"));
        let loaded_ssh = ProfileService::new(reopened.clone())
            .get(&ssh_id)
            .expect("ssh profile reloads");
        assert_eq!(
            loaded_ssh.x11_forwarding.as_ref().map(|x| x.enabled),
            Some(true)
        );
        assert_eq!(
            TunnelRuleService::new(reopened.clone())
                .list()
                .expect("rules reload")[0]
                .kind,
            TunnelKind::HttpConnect
        );
        assert_eq!(
            RemoteDesktopProfileService::new(reopened.clone())
                .list()
                .expect("rd reloads")
                .len(),
            2
        );
        assert_eq!(
            FtpProfileService::new(reopened.clone())
                .list()
                .expect("ftp reloads")
                .len(),
            1
        );
        assert_eq!(
            TelnetProfileService::new(reopened.clone())
                .list()
                .expect("telnet reloads")
                .len(),
            1
        );
        assert_eq!(
            SerialProfileService::new(reopened.clone())
                .list()
                .expect("serial reloads")
                .len(),
            1
        );
        let trust = HostTrustService::new(reopened);
        assert_eq!(
            trust
                .evaluate_for_protocol(
                    TrustProtocol::RdpTls,
                    "desk.internal",
                    3389,
                    "x509-rsa",
                    "SHA256:rdp-changed",
                )
                .expect("changed cert detected"),
            HostTrustEvaluation::Changed
        );
    }
}
