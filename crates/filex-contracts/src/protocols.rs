use serde::{Deserialize, Serialize};

use crate::HostTrustEvaluation;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum FtpSecurityMode {
    #[default]
    ExplicitTls,
    ImplicitTls,
    PlainInsecure,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FtpProfile {
    pub id: String,
    pub name: String,
    pub group: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    #[serde(default)]
    pub security_mode: FtpSecurityMode,
    #[serde(default = "default_true")]
    pub passive_mode: bool,
    #[serde(default)]
    pub proxy_profile_id: Option<String>,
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
pub struct CreateFtpProfileInput {
    pub name: String,
    pub group: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    #[serde(default)]
    pub security_mode: FtpSecurityMode,
    #[serde(default = "default_true")]
    pub passive_mode: bool,
    #[serde(default)]
    pub proxy_profile_id: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateFtpProfileInput {
    pub name: String,
    pub group: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    #[serde(default)]
    pub security_mode: FtpSecurityMode,
    #[serde(default = "default_true")]
    pub passive_mode: bool,
    #[serde(default)]
    pub proxy_profile_id: Option<String>,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FtpProbeResult {
    pub profile_id: String,
    pub host: String,
    pub port: u16,
    pub security_mode: FtpSecurityMode,
    #[serde(default)]
    pub presented_fingerprint_sha256: Option<String>,
    #[serde(default)]
    pub presented_algorithm: Option<String>,
    #[serde(default)]
    pub cert_subject: Option<String>,
    #[serde(default)]
    pub cert_not_after: Option<String>,
    #[serde(default)]
    pub trust_evaluation: Option<HostTrustEvaluation>,
    #[serde(default)]
    pub previous_fingerprint_sha256: Option<String>,
    pub requires_insecure_confirmation: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TelnetProfile {
    pub id: String,
    pub name: String,
    pub group: String,
    pub host: String,
    pub port: u16,
    #[serde(default)]
    pub proxy_profile_id: Option<String>,
    #[serde(default = "default_terminal_type")]
    pub terminal_type: String,
    #[serde(default = "default_encoding")]
    pub encoding: String,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub last_used_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CreateTelnetProfileInput {
    pub name: String,
    pub group: String,
    pub host: String,
    pub port: u16,
    #[serde(default)]
    pub proxy_profile_id: Option<String>,
    #[serde(default = "default_terminal_type")]
    pub terminal_type: String,
    #[serde(default = "default_encoding")]
    pub encoding: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateTelnetProfileInput {
    pub name: String,
    pub group: String,
    pub host: String,
    pub port: u16,
    #[serde(default)]
    pub proxy_profile_id: Option<String>,
    #[serde(default = "default_terminal_type")]
    pub terminal_type: String,
    #[serde(default = "default_encoding")]
    pub encoding: String,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum SerialDataBits {
    Five,
    Six,
    Seven,
    #[default]
    Eight,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum SerialStopBits {
    #[default]
    One,
    Two,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum SerialParity {
    #[default]
    None,
    Odd,
    Even,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum SerialFlowControl {
    #[default]
    None,
    Hardware,
    Software,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SerialPortInfo {
    pub port_name: String,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SerialProfile {
    pub id: String,
    pub name: String,
    pub group: String,
    pub port_name: String,
    pub baud_rate: u32,
    #[serde(default)]
    pub data_bits: SerialDataBits,
    #[serde(default)]
    pub stop_bits: SerialStopBits,
    #[serde(default)]
    pub parity: SerialParity,
    #[serde(default)]
    pub flow_control: SerialFlowControl,
    #[serde(default = "default_encoding")]
    pub encoding: String,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub last_used_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CreateSerialProfileInput {
    pub name: String,
    pub group: String,
    pub port_name: String,
    pub baud_rate: u32,
    #[serde(default)]
    pub data_bits: SerialDataBits,
    #[serde(default)]
    pub stop_bits: SerialStopBits,
    #[serde(default)]
    pub parity: SerialParity,
    #[serde(default)]
    pub flow_control: SerialFlowControl,
    #[serde(default = "default_encoding")]
    pub encoding: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSerialProfileInput {
    pub name: String,
    pub group: String,
    pub port_name: String,
    pub baud_rate: u32,
    #[serde(default)]
    pub data_bits: SerialDataBits,
    #[serde(default)]
    pub stop_bits: SerialStopBits,
    #[serde(default)]
    pub parity: SerialParity,
    #[serde(default)]
    pub flow_control: SerialFlowControl,
    #[serde(default = "default_encoding")]
    pub encoding: String,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub tags: Vec<String>,
}

const fn default_true() -> bool {
    true
}

fn default_terminal_type() -> String {
    "xterm-256color".to_owned()
}

fn default_encoding() -> String {
    "utf-8".to_owned()
}
