use std::sync::Arc;

use filex_contracts::{
    AppError, CreateFtpProfileInput, CreateRemoteDesktopProfileInput, CreateSerialProfileInput,
    CreateTelnetProfileInput, FtpProfile, RemoteDesktopProfile, SerialProfile, TelnetProfile,
    UpdateFtpProfileInput, UpdateRemoteDesktopProfileInput, UpdateSerialProfileInput,
    UpdateTelnetProfileInput,
};

use crate::{
    normalize_optional, normalize_tags, normalized_group, not_found_error, valid_host,
    validation_error,
};

pub trait RemoteDesktopProfileRepository: Send + Sync {
    fn list_remote_desktop_profiles(&self) -> Result<Vec<RemoteDesktopProfile>, AppError>;
    fn get_remote_desktop_profile(
        &self,
        id: &str,
    ) -> Result<Option<RemoteDesktopProfile>, AppError>;
    fn insert_remote_desktop_profile(&self, profile: &RemoteDesktopProfile)
    -> Result<(), AppError>;
    fn update_remote_desktop_profile(&self, profile: &RemoteDesktopProfile)
    -> Result<(), AppError>;
    fn delete_remote_desktop_profile(&self, id: &str) -> Result<bool, AppError>;
    fn set_remote_desktop_credential_ref(
        &self,
        id: &str,
        credential_ref: Option<&str>,
    ) -> Result<bool, AppError>;
    fn mark_remote_desktop_used(&self, id: &str) -> Result<bool, AppError>;
}

pub struct RemoteDesktopProfileService {
    repository: Arc<dyn RemoteDesktopProfileRepository>,
}

impl RemoteDesktopProfileService {
    pub fn new(repository: Arc<dyn RemoteDesktopProfileRepository>) -> Self {
        Self { repository }
    }

    pub fn list(&self) -> Result<Vec<RemoteDesktopProfile>, AppError> {
        self.repository.list_remote_desktop_profiles()
    }

    pub fn get(&self, id: &str) -> Result<RemoteDesktopProfile, AppError> {
        self.repository
            .get_remote_desktop_profile(id)?
            .ok_or_else(|| not_found_error("REMOTE_DESKTOP_NOT_FOUND", "errors.profileNotFound"))
    }

    pub fn create(
        &self,
        input: CreateRemoteDesktopProfileInput,
    ) -> Result<RemoteDesktopProfile, AppError> {
        validate_remote_desktop_fields(
            &input.name,
            &input.host,
            input.port,
            input.width,
            input.height,
        )?;
        let profile = RemoteDesktopProfile {
            id: uuid::Uuid::new_v4().to_string(),
            name: input.name.trim().to_owned(),
            group: normalized_group(&input.group),
            protocol: input.protocol,
            host: input.host.trim().to_owned(),
            port: input.port,
            username: input.username.trim().to_owned(),
            domain: normalize_optional(input.domain),
            ssh_relay_profile_id: normalize_optional(input.ssh_relay_profile_id),
            proxy_profile_id: normalize_optional(input.proxy_profile_id),
            allow_insecure_direct: input.allow_insecure_direct,
            clipboard_sync: input.clipboard_sync,
            width: input.width,
            height: input.height,
            credential_ref: None,
            favorite: false,
            tags: normalize_tags(input.tags),
            last_used_at: None,
        };
        self.repository.insert_remote_desktop_profile(&profile)?;
        Ok(profile)
    }

    pub fn update(
        &self,
        id: &str,
        input: UpdateRemoteDesktopProfileInput,
    ) -> Result<RemoteDesktopProfile, AppError> {
        validate_remote_desktop_fields(
            &input.name,
            &input.host,
            input.port,
            input.width,
            input.height,
        )?;
        let existing = self.get(id)?;
        let updated = RemoteDesktopProfile {
            id: existing.id,
            name: input.name.trim().to_owned(),
            group: normalized_group(&input.group),
            protocol: input.protocol,
            host: input.host.trim().to_owned(),
            port: input.port,
            username: input.username.trim().to_owned(),
            domain: normalize_optional(input.domain),
            ssh_relay_profile_id: normalize_optional(input.ssh_relay_profile_id),
            proxy_profile_id: normalize_optional(input.proxy_profile_id),
            allow_insecure_direct: input.allow_insecure_direct,
            clipboard_sync: input.clipboard_sync,
            width: input.width,
            height: input.height,
            credential_ref: existing.credential_ref,
            favorite: input.favorite,
            tags: normalize_tags(input.tags),
            last_used_at: existing.last_used_at,
        };
        self.repository.update_remote_desktop_profile(&updated)?;
        Ok(updated)
    }

    pub fn delete(&self, id: &str) -> Result<(), AppError> {
        if self.repository.delete_remote_desktop_profile(id)? {
            Ok(())
        } else {
            Err(not_found_error(
                "REMOTE_DESKTOP_NOT_FOUND",
                "errors.profileNotFound",
            ))
        }
    }

    pub fn bind_credential(&self, id: &str, credential_ref: Option<&str>) -> Result<(), AppError> {
        if self
            .repository
            .set_remote_desktop_credential_ref(id, credential_ref)?
        {
            Ok(())
        } else {
            Err(not_found_error(
                "REMOTE_DESKTOP_NOT_FOUND",
                "errors.profileNotFound",
            ))
        }
    }

    pub fn mark_used(&self, id: &str) -> Result<(), AppError> {
        let _ = self.repository.mark_remote_desktop_used(id)?;
        Ok(())
    }
}

fn validate_remote_desktop_fields(
    name: &str,
    host: &str,
    port: u16,
    width: u16,
    height: u16,
) -> Result<(), AppError> {
    if name.trim().chars().count() < 2 || name.chars().count() > 120 {
        return Err(validation_error("profile.nameTooShort", "name"));
    }
    if !valid_host(host.trim()) {
        return Err(validation_error("profile.hostInvalid", "host"));
    }
    if port == 0 {
        return Err(validation_error("profile.portInvalid", "port"));
    }
    if !(320..=4096).contains(&width) || !(240..=4096).contains(&height) {
        return Err(validation_error("remoteDesktop.invalidResolution", "width"));
    }
    Ok(())
}

pub trait FtpProfileRepository: Send + Sync {
    fn list_ftp_profiles(&self) -> Result<Vec<FtpProfile>, AppError>;
    fn get_ftp_profile(&self, id: &str) -> Result<Option<FtpProfile>, AppError>;
    fn insert_ftp_profile(&self, profile: &FtpProfile) -> Result<(), AppError>;
    fn update_ftp_profile(&self, profile: &FtpProfile) -> Result<(), AppError>;
    fn delete_ftp_profile(&self, id: &str) -> Result<bool, AppError>;
    fn set_ftp_credential_ref(
        &self,
        id: &str,
        credential_ref: Option<&str>,
    ) -> Result<bool, AppError>;
    fn mark_ftp_used(&self, id: &str) -> Result<bool, AppError>;
}

pub struct FtpProfileService {
    repository: Arc<dyn FtpProfileRepository>,
}

impl FtpProfileService {
    pub fn new(repository: Arc<dyn FtpProfileRepository>) -> Self {
        Self { repository }
    }

    pub fn list(&self) -> Result<Vec<FtpProfile>, AppError> {
        self.repository.list_ftp_profiles()
    }

    pub fn get(&self, id: &str) -> Result<FtpProfile, AppError> {
        self.repository
            .get_ftp_profile(id)?
            .ok_or_else(|| not_found_error("FTP_PROFILE_NOT_FOUND", "errors.profileNotFound"))
    }

    pub fn create(&self, input: CreateFtpProfileInput) -> Result<FtpProfile, AppError> {
        validate_ftp_fields(&input.name, &input.host, input.port, &input.username)?;
        let profile = FtpProfile {
            id: uuid::Uuid::new_v4().to_string(),
            name: input.name.trim().to_owned(),
            group: normalized_group(&input.group),
            host: input.host.trim().to_owned(),
            port: input.port,
            username: input.username.trim().to_owned(),
            security_mode: input.security_mode,
            passive_mode: input.passive_mode,
            proxy_profile_id: normalize_optional(input.proxy_profile_id),
            credential_ref: None,
            favorite: false,
            tags: normalize_tags(input.tags),
            last_used_at: None,
        };
        self.repository.insert_ftp_profile(&profile)?;
        Ok(profile)
    }

    pub fn update(&self, id: &str, input: UpdateFtpProfileInput) -> Result<FtpProfile, AppError> {
        validate_ftp_fields(&input.name, &input.host, input.port, &input.username)?;
        let existing = self.get(id)?;
        let updated = FtpProfile {
            id: existing.id,
            name: input.name.trim().to_owned(),
            group: normalized_group(&input.group),
            host: input.host.trim().to_owned(),
            port: input.port,
            username: input.username.trim().to_owned(),
            security_mode: input.security_mode,
            passive_mode: input.passive_mode,
            proxy_profile_id: normalize_optional(input.proxy_profile_id),
            credential_ref: existing.credential_ref,
            favorite: input.favorite,
            tags: normalize_tags(input.tags),
            last_used_at: existing.last_used_at,
        };
        self.repository.update_ftp_profile(&updated)?;
        Ok(updated)
    }

    pub fn delete(&self, id: &str) -> Result<(), AppError> {
        if self.repository.delete_ftp_profile(id)? {
            Ok(())
        } else {
            Err(not_found_error(
                "FTP_PROFILE_NOT_FOUND",
                "errors.profileNotFound",
            ))
        }
    }

    pub fn bind_credential(&self, id: &str, credential_ref: Option<&str>) -> Result<(), AppError> {
        if self.repository.set_ftp_credential_ref(id, credential_ref)? {
            Ok(())
        } else {
            Err(not_found_error(
                "FTP_PROFILE_NOT_FOUND",
                "errors.profileNotFound",
            ))
        }
    }

    pub fn mark_used(&self, id: &str) -> Result<(), AppError> {
        let _ = self.repository.mark_ftp_used(id)?;
        Ok(())
    }
}

fn validate_ftp_fields(name: &str, host: &str, port: u16, username: &str) -> Result<(), AppError> {
    if name.trim().chars().count() < 2 || name.chars().count() > 120 {
        return Err(validation_error("profile.nameTooShort", "name"));
    }
    if !valid_host(host.trim()) {
        return Err(validation_error("profile.hostInvalid", "host"));
    }
    if port == 0 {
        return Err(validation_error("profile.portInvalid", "port"));
    }
    if username.trim().is_empty() || username.chars().count() > 128 {
        return Err(validation_error("profile.usernameRequired", "username"));
    }
    Ok(())
}

pub trait TelnetProfileRepository: Send + Sync {
    fn list_telnet_profiles(&self) -> Result<Vec<TelnetProfile>, AppError>;
    fn get_telnet_profile(&self, id: &str) -> Result<Option<TelnetProfile>, AppError>;
    fn insert_telnet_profile(&self, profile: &TelnetProfile) -> Result<(), AppError>;
    fn update_telnet_profile(&self, profile: &TelnetProfile) -> Result<(), AppError>;
    fn delete_telnet_profile(&self, id: &str) -> Result<bool, AppError>;
    fn mark_telnet_used(&self, id: &str) -> Result<bool, AppError>;
}

pub struct TelnetProfileService {
    repository: Arc<dyn TelnetProfileRepository>,
}

impl TelnetProfileService {
    pub fn new(repository: Arc<dyn TelnetProfileRepository>) -> Self {
        Self { repository }
    }

    pub fn list(&self) -> Result<Vec<TelnetProfile>, AppError> {
        self.repository.list_telnet_profiles()
    }

    pub fn get(&self, id: &str) -> Result<TelnetProfile, AppError> {
        self.repository
            .get_telnet_profile(id)?
            .ok_or_else(|| not_found_error("TELNET_PROFILE_NOT_FOUND", "errors.profileNotFound"))
    }

    pub fn create(&self, input: CreateTelnetProfileInput) -> Result<TelnetProfile, AppError> {
        validate_telnet_fields(&input.name, &input.host, input.port, &input.terminal_type)?;
        let profile = TelnetProfile {
            id: uuid::Uuid::new_v4().to_string(),
            name: input.name.trim().to_owned(),
            group: normalized_group(&input.group),
            host: input.host.trim().to_owned(),
            port: input.port,
            proxy_profile_id: normalize_optional(input.proxy_profile_id),
            terminal_type: normalize_terminal_type(&input.terminal_type),
            encoding: normalize_encoding(&input.encoding),
            favorite: false,
            tags: normalize_tags(input.tags),
            last_used_at: None,
        };
        self.repository.insert_telnet_profile(&profile)?;
        Ok(profile)
    }

    pub fn update(
        &self,
        id: &str,
        input: UpdateTelnetProfileInput,
    ) -> Result<TelnetProfile, AppError> {
        validate_telnet_fields(&input.name, &input.host, input.port, &input.terminal_type)?;
        let existing = self.get(id)?;
        let updated = TelnetProfile {
            id: existing.id,
            name: input.name.trim().to_owned(),
            group: normalized_group(&input.group),
            host: input.host.trim().to_owned(),
            port: input.port,
            proxy_profile_id: normalize_optional(input.proxy_profile_id),
            terminal_type: normalize_terminal_type(&input.terminal_type),
            encoding: normalize_encoding(&input.encoding),
            favorite: input.favorite,
            tags: normalize_tags(input.tags),
            last_used_at: existing.last_used_at,
        };
        self.repository.update_telnet_profile(&updated)?;
        Ok(updated)
    }

    pub fn delete(&self, id: &str) -> Result<(), AppError> {
        if self.repository.delete_telnet_profile(id)? {
            Ok(())
        } else {
            Err(not_found_error(
                "TELNET_PROFILE_NOT_FOUND",
                "errors.profileNotFound",
            ))
        }
    }

    pub fn mark_used(&self, id: &str) -> Result<(), AppError> {
        let _ = self.repository.mark_telnet_used(id)?;
        Ok(())
    }
}

fn validate_telnet_fields(
    name: &str,
    host: &str,
    port: u16,
    terminal_type: &str,
) -> Result<(), AppError> {
    if name.trim().chars().count() < 2 || name.chars().count() > 120 {
        return Err(validation_error("profile.nameTooShort", "name"));
    }
    if !valid_host(host.trim()) {
        return Err(validation_error("profile.hostInvalid", "host"));
    }
    if port == 0 {
        return Err(validation_error("profile.portInvalid", "port"));
    }
    if terminal_type.len() > 64 || terminal_type.chars().any(char::is_control) {
        return Err(validation_error("profile.invalidField", "terminalType"));
    }
    Ok(())
}

pub trait SerialProfileRepository: Send + Sync {
    fn list_serial_profiles(&self) -> Result<Vec<SerialProfile>, AppError>;
    fn get_serial_profile(&self, id: &str) -> Result<Option<SerialProfile>, AppError>;
    fn insert_serial_profile(&self, profile: &SerialProfile) -> Result<(), AppError>;
    fn update_serial_profile(&self, profile: &SerialProfile) -> Result<(), AppError>;
    fn delete_serial_profile(&self, id: &str) -> Result<bool, AppError>;
    fn mark_serial_used(&self, id: &str) -> Result<bool, AppError>;
}

pub struct SerialProfileService {
    repository: Arc<dyn SerialProfileRepository>,
}

impl SerialProfileService {
    pub fn new(repository: Arc<dyn SerialProfileRepository>) -> Self {
        Self { repository }
    }

    pub fn list(&self) -> Result<Vec<SerialProfile>, AppError> {
        self.repository.list_serial_profiles()
    }

    pub fn get(&self, id: &str) -> Result<SerialProfile, AppError> {
        self.repository
            .get_serial_profile(id)?
            .ok_or_else(|| not_found_error("SERIAL_PROFILE_NOT_FOUND", "errors.profileNotFound"))
    }

    pub fn create(&self, input: CreateSerialProfileInput) -> Result<SerialProfile, AppError> {
        validate_serial_fields(&input.name, &input.port_name, input.baud_rate)?;
        let profile = SerialProfile {
            id: uuid::Uuid::new_v4().to_string(),
            name: input.name.trim().to_owned(),
            group: normalized_group(&input.group),
            port_name: input.port_name.trim().to_owned(),
            baud_rate: input.baud_rate,
            data_bits: input.data_bits,
            stop_bits: input.stop_bits,
            parity: input.parity,
            flow_control: input.flow_control,
            encoding: normalize_encoding(&input.encoding),
            favorite: false,
            tags: normalize_tags(input.tags),
            last_used_at: None,
        };
        self.repository.insert_serial_profile(&profile)?;
        Ok(profile)
    }

    pub fn update(
        &self,
        id: &str,
        input: UpdateSerialProfileInput,
    ) -> Result<SerialProfile, AppError> {
        validate_serial_fields(&input.name, &input.port_name, input.baud_rate)?;
        let existing = self.get(id)?;
        let updated = SerialProfile {
            id: existing.id,
            name: input.name.trim().to_owned(),
            group: normalized_group(&input.group),
            port_name: input.port_name.trim().to_owned(),
            baud_rate: input.baud_rate,
            data_bits: input.data_bits,
            stop_bits: input.stop_bits,
            parity: input.parity,
            flow_control: input.flow_control,
            encoding: normalize_encoding(&input.encoding),
            favorite: input.favorite,
            tags: normalize_tags(input.tags),
            last_used_at: existing.last_used_at,
        };
        self.repository.update_serial_profile(&updated)?;
        Ok(updated)
    }

    pub fn delete(&self, id: &str) -> Result<(), AppError> {
        if self.repository.delete_serial_profile(id)? {
            Ok(())
        } else {
            Err(not_found_error(
                "SERIAL_PROFILE_NOT_FOUND",
                "errors.profileNotFound",
            ))
        }
    }

    pub fn mark_used(&self, id: &str) -> Result<(), AppError> {
        let _ = self.repository.mark_serial_used(id)?;
        Ok(())
    }
}

fn validate_serial_fields(name: &str, port_name: &str, baud_rate: u32) -> Result<(), AppError> {
    if name.trim().chars().count() < 2 || name.chars().count() > 120 {
        return Err(validation_error("profile.nameTooShort", "name"));
    }
    let trimmed_port = port_name.trim();
    if trimmed_port.is_empty()
        || trimmed_port.len() > 256
        || trimmed_port.chars().any(char::is_control)
    {
        return Err(validation_error("serial.portRequired", "portName"));
    }
    if !(300..=4_000_000).contains(&baud_rate) {
        return Err(validation_error("serial.invalidBaudRate", "baudRate"));
    }
    Ok(())
}

fn normalize_terminal_type(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        "xterm-256color".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn normalize_encoding(raw: &str) -> String {
    let trimmed = raw.trim().to_ascii_lowercase();
    if matches!(
        trimmed.as_str(),
        "utf-8"
            | "utf-16le"
            | "utf-16be"
            | "gbk"
            | "gb18030"
            | "big5"
            | "shift_jis"
            | "euc-jp"
            | "euc-kr"
            | "windows-1252"
    ) {
        trimmed
    } else {
        "utf-8".to_owned()
    }
}
