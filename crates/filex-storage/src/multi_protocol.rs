use filex_contracts::{
    AppError, FtpProfile, FtpSecurityMode, RemoteDesktopProfile, RemoteDesktopProtocol,
    SerialDataBits, SerialFlowControl, SerialParity, SerialProfile, SerialStopBits, TelnetProfile,
};
use filex_core::{
    FtpProfileRepository, RemoteDesktopProfileRepository, SerialProfileRepository,
    TelnetProfileRepository,
};
use rusqlite::{OptionalExtension, params, types::Type};

use crate::{SqliteProfileRepository, storage_error};

fn parse_tags_json(index: usize, raw: String) -> rusqlite::Result<Vec<String>> {
    serde_json::from_str(&raw).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(index, Type::Text, Box::new(error))
    })
}

fn serialize_tags_json(tags: &[String]) -> Result<String, AppError> {
    serde_json::to_string(tags).map_err(|_| storage_error("PROFILE_WRITE_FAILED"))
}

fn remote_desktop_protocol_name(protocol: RemoteDesktopProtocol) -> &'static str {
    match protocol {
        RemoteDesktopProtocol::Vnc => "vnc",
        RemoteDesktopProtocol::Rdp => "rdp",
    }
}

fn parse_remote_desktop_protocol(
    index: usize,
    value: String,
) -> rusqlite::Result<RemoteDesktopProtocol> {
    match value.as_str() {
        "vnc" => Ok(RemoteDesktopProtocol::Vnc),
        "rdp" => Ok(RemoteDesktopProtocol::Rdp),
        _ => Err(rusqlite::Error::InvalidColumnType(index, value, Type::Text)),
    }
}

fn map_remote_desktop_profile(row: &rusqlite::Row<'_>) -> rusqlite::Result<RemoteDesktopProfile> {
    Ok(RemoteDesktopProfile {
        id: row.get(0)?,
        name: row.get(1)?,
        group: row.get(2)?,
        protocol: parse_remote_desktop_protocol(3, row.get(3)?)?,
        host: row.get(4)?,
        port: row.get(5)?,
        username: row.get(6)?,
        domain: row.get(7)?,
        ssh_relay_profile_id: row.get(8)?,
        proxy_profile_id: row.get(9)?,
        allow_insecure_direct: row.get(10)?,
        clipboard_sync: row.get(11)?,
        width: row.get(12)?,
        height: row.get(13)?,
        credential_ref: row.get(14)?,
        favorite: row.get(15)?,
        tags: parse_tags_json(16, row.get(16)?)?,
        last_used_at: row.get(17)?,
    })
}

impl RemoteDesktopProfileRepository for SqliteProfileRepository {
    fn list_remote_desktop_profiles(&self) -> Result<Vec<RemoteDesktopProfile>, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        let mut statement = connection
            .prepare(
                r#"SELECT id, name, group_name, protocol, host, port, username, domain,
                          ssh_relay_profile_id, proxy_profile_id, allow_insecure_direct,
                          clipboard_sync, width, height, credential_ref, favorite, tags_json,
                          last_used_at
                   FROM remote_desktop_profiles
                   ORDER BY favorite DESC, name COLLATE NOCASE"#,
            )
            .map_err(|_| storage_error("PROFILE_QUERY_FAILED"))?;
        statement
            .query_map([], map_remote_desktop_profile)
            .map_err(|_| storage_error("PROFILE_QUERY_FAILED"))?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|_| storage_error("PROFILE_QUERY_FAILED"))
    }

    fn get_remote_desktop_profile(
        &self,
        id: &str,
    ) -> Result<Option<RemoteDesktopProfile>, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        connection
            .query_row(
                r#"SELECT id, name, group_name, protocol, host, port, username, domain,
                          ssh_relay_profile_id, proxy_profile_id, allow_insecure_direct,
                          clipboard_sync, width, height, credential_ref, favorite, tags_json,
                          last_used_at
                   FROM remote_desktop_profiles WHERE id = ?1"#,
                [id],
                map_remote_desktop_profile,
            )
            .optional()
            .map_err(|_| storage_error("PROFILE_QUERY_FAILED"))
    }

    fn insert_remote_desktop_profile(
        &self,
        profile: &RemoteDesktopProfile,
    ) -> Result<(), AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        let tags_json = serialize_tags_json(&profile.tags)?;
        connection
            .execute(
                r#"INSERT INTO remote_desktop_profiles (
                       id, name, group_name, protocol, host, port, username, domain,
                       ssh_relay_profile_id, proxy_profile_id, allow_insecure_direct,
                       clipboard_sync, width, height, credential_ref, favorite, tags_json,
                       last_used_at
                   ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)"#,
                params![
                    profile.id,
                    profile.name,
                    profile.group,
                    remote_desktop_protocol_name(profile.protocol),
                    profile.host,
                    profile.port,
                    profile.username,
                    profile.domain,
                    profile.ssh_relay_profile_id,
                    profile.proxy_profile_id,
                    profile.allow_insecure_direct,
                    profile.clipboard_sync,
                    profile.width,
                    profile.height,
                    profile.credential_ref,
                    profile.favorite,
                    tags_json,
                    profile.last_used_at,
                ],
            )
            .map(|_| ())
            .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))
    }

    fn update_remote_desktop_profile(
        &self,
        profile: &RemoteDesktopProfile,
    ) -> Result<(), AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        let tags_json = serialize_tags_json(&profile.tags)?;
        let changed = connection
            .execute(
                r#"UPDATE remote_desktop_profiles SET
                       name = ?2, group_name = ?3, protocol = ?4, host = ?5, port = ?6,
                       username = ?7, domain = ?8, ssh_relay_profile_id = ?9,
                       proxy_profile_id = ?10, allow_insecure_direct = ?11,
                       clipboard_sync = ?12, width = ?13, height = ?14,
                       credential_ref = ?15, favorite = ?16, tags_json = ?17,
                       updated_at = CURRENT_TIMESTAMP
                   WHERE id = ?1"#,
                params![
                    profile.id,
                    profile.name,
                    profile.group,
                    remote_desktop_protocol_name(profile.protocol),
                    profile.host,
                    profile.port,
                    profile.username,
                    profile.domain,
                    profile.ssh_relay_profile_id,
                    profile.proxy_profile_id,
                    profile.allow_insecure_direct,
                    profile.clipboard_sync,
                    profile.width,
                    profile.height,
                    profile.credential_ref,
                    profile.favorite,
                    tags_json,
                ],
            )
            .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))?;
        if changed == 0 {
            return Err(storage_error("REMOTE_DESKTOP_NOT_FOUND"));
        }
        Ok(())
    }

    fn delete_remote_desktop_profile(&self, id: &str) -> Result<bool, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        connection
            .execute("DELETE FROM remote_desktop_profiles WHERE id = ?1", [id])
            .map(|changed| changed > 0)
            .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))
    }

    fn set_remote_desktop_credential_ref(
        &self,
        id: &str,
        credential_ref: Option<&str>,
    ) -> Result<bool, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        connection
            .execute(
                "UPDATE remote_desktop_profiles SET credential_ref = ?2, updated_at = CURRENT_TIMESTAMP WHERE id = ?1",
                params![id, credential_ref],
            )
            .map(|changed| changed > 0)
            .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))
    }

    fn mark_remote_desktop_used(&self, id: &str) -> Result<bool, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        connection
            .execute(
                "UPDATE remote_desktop_profiles SET last_used_at = CURRENT_TIMESTAMP WHERE id = ?1",
                [id],
            )
            .map(|changed| changed > 0)
            .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))
    }
}

fn ftp_security_mode_name(mode: FtpSecurityMode) -> &'static str {
    match mode {
        FtpSecurityMode::ExplicitTls => "explicit_tls",
        FtpSecurityMode::ImplicitTls => "implicit_tls",
        FtpSecurityMode::PlainInsecure => "plain_insecure",
    }
}

fn parse_ftp_security_mode(index: usize, value: String) -> rusqlite::Result<FtpSecurityMode> {
    match value.as_str() {
        "explicit_tls" => Ok(FtpSecurityMode::ExplicitTls),
        "implicit_tls" => Ok(FtpSecurityMode::ImplicitTls),
        "plain_insecure" => Ok(FtpSecurityMode::PlainInsecure),
        _ => Err(rusqlite::Error::InvalidColumnType(index, value, Type::Text)),
    }
}

fn map_ftp_profile(row: &rusqlite::Row<'_>) -> rusqlite::Result<FtpProfile> {
    Ok(FtpProfile {
        id: row.get(0)?,
        name: row.get(1)?,
        group: row.get(2)?,
        host: row.get(3)?,
        port: row.get(4)?,
        username: row.get(5)?,
        security_mode: parse_ftp_security_mode(6, row.get(6)?)?,
        passive_mode: row.get(7)?,
        proxy_profile_id: row.get(8)?,
        credential_ref: row.get(9)?,
        favorite: row.get(10)?,
        tags: parse_tags_json(11, row.get(11)?)?,
        last_used_at: row.get(12)?,
    })
}

impl FtpProfileRepository for SqliteProfileRepository {
    fn list_ftp_profiles(&self) -> Result<Vec<FtpProfile>, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        let mut statement = connection
            .prepare(
                r#"SELECT id, name, group_name, host, port, username, security_mode, passive_mode,
                          proxy_profile_id, credential_ref, favorite, tags_json, last_used_at
                   FROM ftp_profiles
                   ORDER BY favorite DESC, name COLLATE NOCASE"#,
            )
            .map_err(|_| storage_error("PROFILE_QUERY_FAILED"))?;
        statement
            .query_map([], map_ftp_profile)
            .map_err(|_| storage_error("PROFILE_QUERY_FAILED"))?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|_| storage_error("PROFILE_QUERY_FAILED"))
    }

    fn get_ftp_profile(&self, id: &str) -> Result<Option<FtpProfile>, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        connection
            .query_row(
                r#"SELECT id, name, group_name, host, port, username, security_mode, passive_mode,
                          proxy_profile_id, credential_ref, favorite, tags_json, last_used_at
                   FROM ftp_profiles WHERE id = ?1"#,
                [id],
                map_ftp_profile,
            )
            .optional()
            .map_err(|_| storage_error("PROFILE_QUERY_FAILED"))
    }

    fn insert_ftp_profile(&self, profile: &FtpProfile) -> Result<(), AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        let tags_json = serialize_tags_json(&profile.tags)?;
        connection
            .execute(
                r#"INSERT INTO ftp_profiles (
                       id, name, group_name, host, port, username, security_mode, passive_mode,
                       proxy_profile_id, credential_ref, favorite, tags_json, last_used_at
                   ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)"#,
                params![
                    profile.id,
                    profile.name,
                    profile.group,
                    profile.host,
                    profile.port,
                    profile.username,
                    ftp_security_mode_name(profile.security_mode),
                    profile.passive_mode,
                    profile.proxy_profile_id,
                    profile.credential_ref,
                    profile.favorite,
                    tags_json,
                    profile.last_used_at,
                ],
            )
            .map(|_| ())
            .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))
    }

    fn update_ftp_profile(&self, profile: &FtpProfile) -> Result<(), AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        let tags_json = serialize_tags_json(&profile.tags)?;
        let changed = connection
            .execute(
                r#"UPDATE ftp_profiles SET
                       name = ?2, group_name = ?3, host = ?4, port = ?5, username = ?6,
                       security_mode = ?7, passive_mode = ?8, proxy_profile_id = ?9,
                       credential_ref = ?10, favorite = ?11, tags_json = ?12,
                       updated_at = CURRENT_TIMESTAMP
                   WHERE id = ?1"#,
                params![
                    profile.id,
                    profile.name,
                    profile.group,
                    profile.host,
                    profile.port,
                    profile.username,
                    ftp_security_mode_name(profile.security_mode),
                    profile.passive_mode,
                    profile.proxy_profile_id,
                    profile.credential_ref,
                    profile.favorite,
                    tags_json,
                ],
            )
            .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))?;
        if changed == 0 {
            return Err(storage_error("FTP_PROFILE_NOT_FOUND"));
        }
        Ok(())
    }

    fn delete_ftp_profile(&self, id: &str) -> Result<bool, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        connection
            .execute("DELETE FROM ftp_profiles WHERE id = ?1", [id])
            .map(|changed| changed > 0)
            .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))
    }

    fn set_ftp_credential_ref(
        &self,
        id: &str,
        credential_ref: Option<&str>,
    ) -> Result<bool, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        connection
            .execute(
                "UPDATE ftp_profiles SET credential_ref = ?2, updated_at = CURRENT_TIMESTAMP WHERE id = ?1",
                params![id, credential_ref],
            )
            .map(|changed| changed > 0)
            .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))
    }

    fn mark_ftp_used(&self, id: &str) -> Result<bool, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        connection
            .execute(
                "UPDATE ftp_profiles SET last_used_at = CURRENT_TIMESTAMP WHERE id = ?1",
                [id],
            )
            .map(|changed| changed > 0)
            .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))
    }
}

fn map_telnet_profile(row: &rusqlite::Row<'_>) -> rusqlite::Result<TelnetProfile> {
    Ok(TelnetProfile {
        id: row.get(0)?,
        name: row.get(1)?,
        group: row.get(2)?,
        host: row.get(3)?,
        port: row.get(4)?,
        proxy_profile_id: row.get(5)?,
        terminal_type: row.get(6)?,
        encoding: row.get(7)?,
        favorite: row.get(8)?,
        tags: parse_tags_json(9, row.get(9)?)?,
        last_used_at: row.get(10)?,
    })
}

impl TelnetProfileRepository for SqliteProfileRepository {
    fn list_telnet_profiles(&self) -> Result<Vec<TelnetProfile>, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        let mut statement = connection
            .prepare(
                r#"SELECT id, name, group_name, host, port, proxy_profile_id, terminal_type,
                          encoding, favorite, tags_json, last_used_at
                   FROM telnet_profiles
                   ORDER BY favorite DESC, name COLLATE NOCASE"#,
            )
            .map_err(|_| storage_error("PROFILE_QUERY_FAILED"))?;
        statement
            .query_map([], map_telnet_profile)
            .map_err(|_| storage_error("PROFILE_QUERY_FAILED"))?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|_| storage_error("PROFILE_QUERY_FAILED"))
    }

    fn get_telnet_profile(&self, id: &str) -> Result<Option<TelnetProfile>, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        connection
            .query_row(
                r#"SELECT id, name, group_name, host, port, proxy_profile_id, terminal_type,
                          encoding, favorite, tags_json, last_used_at
                   FROM telnet_profiles WHERE id = ?1"#,
                [id],
                map_telnet_profile,
            )
            .optional()
            .map_err(|_| storage_error("PROFILE_QUERY_FAILED"))
    }

    fn insert_telnet_profile(&self, profile: &TelnetProfile) -> Result<(), AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        let tags_json = serialize_tags_json(&profile.tags)?;
        connection
            .execute(
                r#"INSERT INTO telnet_profiles (
                       id, name, group_name, host, port, proxy_profile_id, terminal_type,
                       encoding, favorite, tags_json, last_used_at
                   ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)"#,
                params![
                    profile.id,
                    profile.name,
                    profile.group,
                    profile.host,
                    profile.port,
                    profile.proxy_profile_id,
                    profile.terminal_type,
                    profile.encoding,
                    profile.favorite,
                    tags_json,
                    profile.last_used_at,
                ],
            )
            .map(|_| ())
            .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))
    }

    fn update_telnet_profile(&self, profile: &TelnetProfile) -> Result<(), AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        let tags_json = serialize_tags_json(&profile.tags)?;
        let changed = connection
            .execute(
                r#"UPDATE telnet_profiles SET
                       name = ?2, group_name = ?3, host = ?4, port = ?5, proxy_profile_id = ?6,
                       terminal_type = ?7, encoding = ?8, favorite = ?9, tags_json = ?10,
                       updated_at = CURRENT_TIMESTAMP
                   WHERE id = ?1"#,
                params![
                    profile.id,
                    profile.name,
                    profile.group,
                    profile.host,
                    profile.port,
                    profile.proxy_profile_id,
                    profile.terminal_type,
                    profile.encoding,
                    profile.favorite,
                    tags_json,
                ],
            )
            .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))?;
        if changed == 0 {
            return Err(storage_error("TELNET_PROFILE_NOT_FOUND"));
        }
        Ok(())
    }

    fn delete_telnet_profile(&self, id: &str) -> Result<bool, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        connection
            .execute("DELETE FROM telnet_profiles WHERE id = ?1", [id])
            .map(|changed| changed > 0)
            .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))
    }

    fn mark_telnet_used(&self, id: &str) -> Result<bool, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        connection
            .execute(
                "UPDATE telnet_profiles SET last_used_at = CURRENT_TIMESTAMP WHERE id = ?1",
                [id],
            )
            .map(|changed| changed > 0)
            .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))
    }
}

fn data_bits_name(bits: SerialDataBits) -> &'static str {
    match bits {
        SerialDataBits::Five => "five",
        SerialDataBits::Six => "six",
        SerialDataBits::Seven => "seven",
        SerialDataBits::Eight => "eight",
    }
}

fn parse_data_bits(index: usize, value: String) -> rusqlite::Result<SerialDataBits> {
    match value.as_str() {
        "five" => Ok(SerialDataBits::Five),
        "six" => Ok(SerialDataBits::Six),
        "seven" => Ok(SerialDataBits::Seven),
        "eight" => Ok(SerialDataBits::Eight),
        _ => Err(rusqlite::Error::InvalidColumnType(index, value, Type::Text)),
    }
}

fn stop_bits_name(bits: SerialStopBits) -> &'static str {
    match bits {
        SerialStopBits::One => "one",
        SerialStopBits::Two => "two",
    }
}

fn parse_stop_bits(index: usize, value: String) -> rusqlite::Result<SerialStopBits> {
    match value.as_str() {
        "one" => Ok(SerialStopBits::One),
        "two" => Ok(SerialStopBits::Two),
        _ => Err(rusqlite::Error::InvalidColumnType(index, value, Type::Text)),
    }
}

fn parity_name(parity: SerialParity) -> &'static str {
    match parity {
        SerialParity::None => "none",
        SerialParity::Odd => "odd",
        SerialParity::Even => "even",
    }
}

fn parse_parity(index: usize, value: String) -> rusqlite::Result<SerialParity> {
    match value.as_str() {
        "none" => Ok(SerialParity::None),
        "odd" => Ok(SerialParity::Odd),
        "even" => Ok(SerialParity::Even),
        _ => Err(rusqlite::Error::InvalidColumnType(index, value, Type::Text)),
    }
}

fn flow_control_name(flow: SerialFlowControl) -> &'static str {
    match flow {
        SerialFlowControl::None => "none",
        SerialFlowControl::Hardware => "hardware",
        SerialFlowControl::Software => "software",
    }
}

fn parse_flow_control(index: usize, value: String) -> rusqlite::Result<SerialFlowControl> {
    match value.as_str() {
        "none" => Ok(SerialFlowControl::None),
        "hardware" => Ok(SerialFlowControl::Hardware),
        "software" => Ok(SerialFlowControl::Software),
        _ => Err(rusqlite::Error::InvalidColumnType(index, value, Type::Text)),
    }
}

fn map_serial_profile(row: &rusqlite::Row<'_>) -> rusqlite::Result<SerialProfile> {
    Ok(SerialProfile {
        id: row.get(0)?,
        name: row.get(1)?,
        group: row.get(2)?,
        port_name: row.get(3)?,
        baud_rate: row.get(4)?,
        data_bits: parse_data_bits(5, row.get(5)?)?,
        stop_bits: parse_stop_bits(6, row.get(6)?)?,
        parity: parse_parity(7, row.get(7)?)?,
        flow_control: parse_flow_control(8, row.get(8)?)?,
        encoding: row.get(9)?,
        favorite: row.get(10)?,
        tags: parse_tags_json(11, row.get(11)?)?,
        last_used_at: row.get(12)?,
    })
}

impl SerialProfileRepository for SqliteProfileRepository {
    fn list_serial_profiles(&self) -> Result<Vec<SerialProfile>, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        let mut statement = connection
            .prepare(
                r#"SELECT id, name, group_name, port_name, baud_rate, data_bits, stop_bits,
                          parity, flow_control, encoding, favorite, tags_json, last_used_at
                   FROM serial_profiles
                   ORDER BY favorite DESC, name COLLATE NOCASE"#,
            )
            .map_err(|_| storage_error("PROFILE_QUERY_FAILED"))?;
        statement
            .query_map([], map_serial_profile)
            .map_err(|_| storage_error("PROFILE_QUERY_FAILED"))?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|_| storage_error("PROFILE_QUERY_FAILED"))
    }

    fn get_serial_profile(&self, id: &str) -> Result<Option<SerialProfile>, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        connection
            .query_row(
                r#"SELECT id, name, group_name, port_name, baud_rate, data_bits, stop_bits,
                          parity, flow_control, encoding, favorite, tags_json, last_used_at
                   FROM serial_profiles WHERE id = ?1"#,
                [id],
                map_serial_profile,
            )
            .optional()
            .map_err(|_| storage_error("PROFILE_QUERY_FAILED"))
    }

    fn insert_serial_profile(&self, profile: &SerialProfile) -> Result<(), AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        let tags_json = serialize_tags_json(&profile.tags)?;
        connection
            .execute(
                r#"INSERT INTO serial_profiles (
                       id, name, group_name, port_name, baud_rate, data_bits, stop_bits,
                       parity, flow_control, encoding, favorite, tags_json, last_used_at
                   ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)"#,
                params![
                    profile.id,
                    profile.name,
                    profile.group,
                    profile.port_name,
                    profile.baud_rate,
                    data_bits_name(profile.data_bits),
                    stop_bits_name(profile.stop_bits),
                    parity_name(profile.parity),
                    flow_control_name(profile.flow_control),
                    profile.encoding,
                    profile.favorite,
                    tags_json,
                    profile.last_used_at,
                ],
            )
            .map(|_| ())
            .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))
    }

    fn update_serial_profile(&self, profile: &SerialProfile) -> Result<(), AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        let tags_json = serialize_tags_json(&profile.tags)?;
        let changed = connection
            .execute(
                r#"UPDATE serial_profiles SET
                       name = ?2, group_name = ?3, port_name = ?4, baud_rate = ?5,
                       data_bits = ?6, stop_bits = ?7, parity = ?8, flow_control = ?9,
                       encoding = ?10, favorite = ?11, tags_json = ?12,
                       updated_at = CURRENT_TIMESTAMP
                   WHERE id = ?1"#,
                params![
                    profile.id,
                    profile.name,
                    profile.group,
                    profile.port_name,
                    profile.baud_rate,
                    data_bits_name(profile.data_bits),
                    stop_bits_name(profile.stop_bits),
                    parity_name(profile.parity),
                    flow_control_name(profile.flow_control),
                    profile.encoding,
                    profile.favorite,
                    tags_json,
                ],
            )
            .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))?;
        if changed == 0 {
            return Err(storage_error("SERIAL_PROFILE_NOT_FOUND"));
        }
        Ok(())
    }

    fn delete_serial_profile(&self, id: &str) -> Result<bool, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        connection
            .execute("DELETE FROM serial_profiles WHERE id = ?1", [id])
            .map(|changed| changed > 0)
            .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))
    }

    fn mark_serial_used(&self, id: &str) -> Result<bool, AppError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| storage_error("DATABASE_LOCK_FAILED"))?;
        connection
            .execute(
                "UPDATE serial_profiles SET last_used_at = CURRENT_TIMESTAMP WHERE id = ?1",
                [id],
            )
            .map(|changed| changed > 0)
            .map_err(|_| storage_error("PROFILE_WRITE_FAILED"))
    }
}
