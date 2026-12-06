use serde::{Deserialize, Serialize};

use crate::{HostTrustEvaluation, TrustProtocol};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum RemoteDesktopProtocol {
    Vnc,
    Rdp,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum RemoteDesktopScaleMode {
    #[default]
    Fit,
    Actual,
    Stretch,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RemoteDesktopProfile {
    pub id: String,
    pub name: String,
    pub group: String,
    pub protocol: RemoteDesktopProtocol,
    pub host: String,
    pub port: u16,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub domain: Option<String>,
    #[serde(default)]
    pub ssh_relay_profile_id: Option<String>,
    #[serde(default)]
    pub proxy_profile_id: Option<String>,
    #[serde(default)]
    pub allow_insecure_direct: bool,
    #[serde(default)]
    pub clipboard_sync: bool,
    #[serde(default = "default_desktop_width")]
    pub width: u16,
    #[serde(default = "default_desktop_height")]
    pub height: u16,
    #[serde(default)]
    pub credential_ref: Option<String>,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub last_used_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CreateRemoteDesktopProfileInput {
    pub name: String,
    pub group: String,
    pub protocol: RemoteDesktopProtocol,
    pub host: String,
    pub port: u16,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub domain: Option<String>,
    #[serde(default)]
    pub ssh_relay_profile_id: Option<String>,
    #[serde(default)]
    pub proxy_profile_id: Option<String>,
    #[serde(default)]
    pub allow_insecure_direct: bool,
    #[serde(default)]
    pub clipboard_sync: bool,
    #[serde(default = "default_desktop_width")]
    pub width: u16,
    #[serde(default = "default_desktop_height")]
    pub height: u16,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateRemoteDesktopProfileInput {
    pub name: String,
    pub group: String,
    pub protocol: RemoteDesktopProtocol,
    pub host: String,
    pub port: u16,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub domain: Option<String>,
    #[serde(default)]
    pub ssh_relay_profile_id: Option<String>,
    #[serde(default)]
    pub proxy_profile_id: Option<String>,
    #[serde(default)]
    pub allow_insecure_direct: bool,
    #[serde(default)]
    pub clipboard_sync: bool,
    #[serde(default = "default_desktop_width")]
    pub width: u16,
    #[serde(default = "default_desktop_height")]
    pub height: u16,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RemoteDesktopProbeResult {
    pub profile_id: String,
    pub protocol: RemoteDesktopProtocol,
    pub trust_protocol: TrustProtocol,
    pub host: String,
    pub port: u16,
    #[serde(default)]
    pub via_ssh_profile_id: Option<String>,
    pub tls_encrypted: bool,
    #[serde(default)]
    pub presented_fingerprint_sha256: Option<String>,
    #[serde(default)]
    pub presented_algorithm: Option<String>,
    #[serde(default)]
    pub cert_subject: Option<String>,
    #[serde(default)]
    pub cert_not_after: Option<String>,
    pub trust_evaluation: Option<HostTrustEvaluation>,
    #[serde(default)]
    pub previous_fingerprint_sha256: Option<String>,
    pub requires_insecure_confirmation: bool,
    pub requires_password: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RemoteDesktopConnectInput {
    pub profile_id: String,
    #[serde(default)]
    pub ssh_session_id: Option<String>,
    #[serde(default)]
    pub accept_trust: bool,
    #[serde(default)]
    pub allow_insecure_direct: bool,
    #[serde(default)]
    pub expected_fingerprint_sha256: Option<String>,
    #[serde(default)]
    pub expected_algorithm: Option<String>,
    #[serde(default)]
    pub cert_subject: Option<String>,
    #[serde(default)]
    pub cert_not_after: Option<String>,
    #[serde(default)]
    pub save_password: bool,
    #[serde(default)]
    pub width: Option<u16>,
    #[serde(default)]
    pub height: Option<u16>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RemoteDesktopFrameEncoding {
    Png,
    Rgba,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RemoteDesktopFrameEvent {
    pub session_id: String,
    pub generation: u64,
    pub desktop_width: u16,
    pub desktop_height: u16,
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
    pub encoding: RemoteDesktopFrameEncoding,
    pub data_base64: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desktop_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RemoteDesktopClipboardEvent {
    pub session_id: String,
    pub generation: u64,
    pub text: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RemoteDesktopSpecialCombo {
    CtrlAltDel,
    CtrlAltBackspace,
    SuperKey,
    AltTab,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum RemoteDesktopInputEvent {
    #[serde(rename_all = "camelCase")]
    Key {
        keysym: u32,
        scancode: u16,
        extended: bool,
        pressed: bool,
    },
    #[serde(rename_all = "camelCase")]
    Pointer { x: u16, y: u16, button_mask: u8 },
    #[serde(rename_all = "camelCase")]
    Wheel {
        x: u16,
        y: u16,
        delta_x: i16,
        delta_y: i16,
    },
    #[serde(rename_all = "camelCase")]
    Resize { width: u16, height: u16 },
    #[serde(rename_all = "camelCase")]
    Clipboard { text: String },
    #[serde(rename_all = "camelCase")]
    SpecialCombo { combo: RemoteDesktopSpecialCombo },
}

const fn default_desktop_width() -> u16 {
    1280
}

const fn default_desktop_height() -> u16 {
    800
}
