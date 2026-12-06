use std::time::Duration;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use filex_tls::{PresentedTlsCertificate, TlsTrustError, upgrade_tls_with_pin};
use thiserror::Error;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    sync::mpsc,
};

pub const MAX_RDP_WIDTH: u16 = 4096;
pub const MAX_RDP_HEIGHT: u16 = 4096;

const PROTOCOL_RDP: u32 = 0x0000_0000;
const PROTOCOL_SSL: u32 = 0x0000_0001;
const PROTOCOL_HYBRID: u32 = 0x0000_0002;

const MCS_GLOBAL_CHANNEL: u16 = 1003;

#[derive(Debug, Error)]
pub enum RdpError {
    #[error("RDP operation timed out")]
    Timeout,
    #[error("RDP protocol error: {0}")]
    Protocol(String),
    #[error("RDP server rejected negotiation (code {0:#x})")]
    NegotiationFailed(u32),
    #[error(
        "RDP server requires Network Level Authentication (CredSSP) which is unsupported for this host policy"
    )]
    NlaRequired,
    #[error("RDP TLS security required")]
    TlsRequired,
    #[error("RDP TLS error: {0}")]
    Tls(#[from] TlsTrustError),
    #[error("RDP I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RdpProbeInfo {
    pub tls_encrypted: bool,
    pub selected_protocol: u32,
    pub presented_cert: Option<PresentedTlsCertificate>,
}

#[derive(Debug, Clone)]
pub struct RdpConnectOptions {
    pub server_host: String,
    pub username: String,
    pub password: Option<String>,
    pub domain: Option<String>,
    pub width: u16,
    pub height: u16,
    pub expected_fingerprint_sha256: Option<String>,
    pub timeout: Duration,
}

#[derive(Debug, Clone)]
pub struct RdpFrameTile {
    pub desktop_width: u16,
    pub desktop_height: u16,
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
    pub png_base64: String,
}

#[derive(Debug, Clone)]
pub enum RdpEvent {
    Frame(RdpFrameTile),
    Clipboard(String),
    Closed(Option<String>),
}

#[derive(Debug, Clone)]
pub enum RdpCommand {
    Key {
        scancode: u16,
        extended: bool,
        pressed: bool,
    },
    Pointer {
        x: u16,
        y: u16,
        flags: u16,
    },
    Resize {
        width: u16,
        height: u16,
    },
    Clipboard(String),
    Close,
}

pub async fn probe_rdp_stream<S>(
    mut stream: S,
    server_host: &str,
    username: &str,
    timeout: Duration,
) -> Result<RdpProbeInfo, RdpError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let selected_protocol = perform_x224_negotiation(
        &mut stream,
        username,
        PROTOCOL_SSL | PROTOCOL_HYBRID,
        timeout,
    )
    .await?;
    if selected_protocol == PROTOCOL_RDP {
        return Ok(RdpProbeInfo {
            tls_encrypted: false,
            selected_protocol,
            presented_cert: None,
        });
    }
    let (_tls, cert) = upgrade_tls_with_pin(stream, server_host, None, timeout).await?;
    Ok(RdpProbeInfo {
        tls_encrypted: true,
        selected_protocol,
        presented_cert: Some(cert),
    })
}

pub async fn connect_rdp_stream<S>(
    mut stream: S,
    options: RdpConnectOptions,
) -> Result<
    (
        mpsc::Sender<RdpCommand>,
        mpsc::Receiver<RdpEvent>,
        PresentedTlsCertificate,
    ),
    RdpError,
>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let timeout = options.timeout;
    let width = options.width.clamp(640, MAX_RDP_WIDTH);
    let height = options.height.clamp(480, MAX_RDP_HEIGHT);

    // Prefer TLS (PROTOCOL_SSL) so TLS certificate verification happens identically to SSH before credentials.
    let selected =
        perform_x224_negotiation(&mut stream, &options.username, PROTOCOL_SSL, timeout).await?;
    if selected == PROTOCOL_RDP {
        return Err(RdpError::TlsRequired);
    }
    if selected == PROTOCOL_HYBRID {
        return Err(RdpError::NlaRequired);
    }

    let (mut tls, cert) = upgrade_tls_with_pin(
        stream,
        &options.server_host,
        options.expected_fingerprint_sha256.as_deref(),
        timeout,
    )
    .await?;

    // MCS Connect-Initial with GCC Core + Security + Network
    let mcs_ci = build_mcs_connect_initial(width, height, selected);
    write_tpkt_x224_data(&mut tls, &mcs_ci, timeout).await?;
    let mcs_cr = read_tpkt_x224_data(&mut tls, timeout).await?;
    if mcs_cr.len() < 4 {
        return Err(RdpError::Protocol(
            "truncated MCS Connect-Response".to_owned(),
        ));
    }

    // ErectDomainRequest (0x04) + AttachUserRequest (0x28)
    write_tpkt_x224_data(&mut tls, &[0x04, 0x01, 0x00, 0x01, 0x00], timeout).await?;
    write_tpkt_x224_data(&mut tls, &[0x28], timeout).await?;
    let attach_confirm = read_tpkt_x224_data(&mut tls, timeout).await?;
    let user_channel_id = parse_mcs_attach_user_confirm(&attach_confirm)?;

    // Join user channel and global I/O channel (1003)
    for channel_id in [user_channel_id, MCS_GLOBAL_CHANNEL] {
        let join = build_mcs_channel_join_request(user_channel_id, channel_id);
        write_tpkt_x224_data(&mut tls, &join, timeout).await?;
        let _confirm = read_tpkt_x224_data(&mut tls, timeout).await?;
    }

    // Client Info PDU (auto-logon over verified TLS stream)
    let client_info = build_client_info_pdu(
        &options.username,
        options.password.as_deref().unwrap_or(""),
        options.domain.as_deref().unwrap_or(""),
    );
    let send_data = build_mcs_send_data_request(user_channel_id, MCS_GLOBAL_CHANNEL, &client_info);
    write_tpkt_x224_data(&mut tls, &send_data, timeout).await?;

    let (cmd_tx, mut cmd_rx) = mpsc::channel::<RdpCommand>(128);
    let (evt_tx, evt_rx) = mpsc::channel::<RdpEvent>(16);

    tokio::spawn(async move {
        let mut fb_width = width;
        let mut fb_height = height;
        let mut framebuffer = vec![0_u8; usize::from(fb_width) * usize::from(fb_height) * 4];

        let close_reason: Option<String> = loop {
            let mut first = [0_u8; 1];
            tokio::select! {
                cmd = cmd_rx.recv() => {
                    match cmd {
                        Some(RdpCommand::Key { scancode, extended, pressed }) => {
                            let pdu = build_fastpath_key_input(scancode, extended, pressed);
                            if tls.write_all(&pdu).await.is_err() {
                                break Some("write_failed".to_owned());
                            }
                        }
                        Some(RdpCommand::Pointer { x, y, flags }) => {
                            let pdu = build_fastpath_mouse_input(x, y, flags);
                            if tls.write_all(&pdu).await.is_err() {
                                break Some("write_failed".to_owned());
                            }
                        }
                        Some(RdpCommand::Resize { width: next_w, height: next_h }) => {
                            let clamped_w = next_w.clamp(640, MAX_RDP_WIDTH);
                            let clamped_h = next_h.clamp(480, MAX_RDP_HEIGHT);
                            if clamped_w != fb_width || clamped_h != fb_height {
                                fb_width = clamped_w;
                                fb_height = clamped_h;
                                framebuffer = vec![0_u8; usize::from(fb_width) * usize::from(fb_height) * 4];
                            }
                        }
                        Some(RdpCommand::Clipboard(_)) => {
                            // Text clipboard channel integration hook
                        }
                        Some(RdpCommand::Close) | None => {
                            break None;
                        }
                    }
                }
                res = tls.read_exact(&mut first) => {
                    if let Err(err) = res {
                        break Some(err.to_string());
                    }
                    if first[0] == 0x03 {
                        // Slow-path TPKT PDU
                        let mut hdr = [0_u8; 3];
                        if let Err(err) = tls.read_exact(&mut hdr).await {
                            break Some(err.to_string());
                        }
                        let total_len = usize::from(u16::from_be_bytes([hdr[1], hdr[2]]));
                        if !(4..=65_535).contains(&total_len) {
                            break Some("invalid_tpkt_len".to_owned());
                        }
                        let mut body = vec![0_u8; total_len - 4];
                        if let Err(err) = tls.read_exact(&mut body).await {
                            break Some(err.to_string());
                        }
                        if let Some(mcs_payload) = strip_x224_and_mcs_send_data(&body) {
                            if let Some(share_id) = try_parse_demand_active(mcs_payload) {
                                let confirm = build_confirm_active_pdu(share_id, user_channel_id, fb_width, fb_height);
                                let mcs_confirm = build_mcs_send_data_request(user_channel_id, MCS_GLOBAL_CHANNEL, &confirm);
                                if write_tpkt_x224_data(&mut tls, &mcs_confirm, Duration::from_secs(5)).await.is_err() {
                                    break Some("confirm_active_failed".to_owned());
                                }
                                for ctrl_pdu in build_post_confirm_pdus(share_id, user_channel_id) {
                                    let mcs_pdu = build_mcs_send_data_request(user_channel_id, MCS_GLOBAL_CHANNEL, &ctrl_pdu);
                                    if write_tpkt_x224_data(&mut tls, &mcs_pdu, Duration::from_secs(5)).await.is_err() {
                                        break;
                                    }
                                }
                            } else if let Some(tile) = handle_slowpath_bitmap_update(
                                mcs_payload,
                                &mut framebuffer,
                                fb_width,
                                fb_height,
                            ) {
                                let _ = evt_tx.try_send(RdpEvent::Frame(tile));
                            }
                        }
                    } else {
                        // Fast-Path Output PDU (MS-RDPBCGR 2.2.9.1.2)
                        let mut len_b1 = [0_u8; 1];
                        if let Err(err) = tls.read_exact(&mut len_b1).await {
                            break Some(err.to_string());
                        }
                        let total_len = if len_b1[0] & 0x80 != 0 {
                            let mut len_b2 = [0_u8; 1];
                            if let Err(err) = tls.read_exact(&mut len_b2).await {
                                break Some(err.to_string());
                            }
                            usize::from(u16::from_be_bytes([len_b1[0] & 0x7f, len_b2[0]]))
                        } else {
                            usize::from(len_b1[0])
                        };
                        let header_len = if len_b1[0] & 0x80 != 0 { 3 } else { 2 };
                        if total_len < header_len || total_len > 65_535 {
                            break Some("invalid_fastpath_len".to_owned());
                        }
                        let mut payload = vec![0_u8; total_len - header_len];
                        if let Err(err) = tls.read_exact(&mut payload).await {
                            break Some(err.to_string());
                        }
                        if let Some(tile) = handle_fastpath_updates(
                            &payload,
                            &mut framebuffer,
                            fb_width,
                            fb_height,
                        ) {
                            let _ = evt_tx.try_send(RdpEvent::Frame(tile));
                        }
                    }
                }
            }
        };
        let _ = evt_tx.send(RdpEvent::Closed(close_reason)).await;
    });

    Ok((cmd_tx, evt_rx, cert))
}

async fn perform_x224_negotiation<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    username: &str,
    requested_protocols: u32,
    timeout: Duration,
) -> Result<u32, RdpError> {
    let cookie_user: String = username
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        .take(9)
        .collect();
    let cookie = if cookie_user.is_empty() {
        String::new()
    } else {
        format!("Cookie: mstshash={cookie_user}\r\n")
    };
    let mut x224 = Vec::with_capacity(64);
    let li = (6 + cookie.len() + 8) as u8;
    x224.push(li);
    x224.push(0xE0); // CR-TPDU
    x224.extend_from_slice(&[0x00, 0x00, 0x00, 0x00, 0x00]);
    x224.extend_from_slice(cookie.as_bytes());
    // RDP_NEG_REQ
    x224.push(0x01); // TYPE_RDP_NEG_REQ
    x224.push(0x00); // flags
    x224.extend_from_slice(&8_u16.to_le_bytes());
    x224.extend_from_slice(&requested_protocols.to_le_bytes());

    let tpkt_len = (4 + x224.len()) as u16;
    let mut packet = Vec::with_capacity(usize::from(tpkt_len));
    packet.extend_from_slice(&[0x03, 0x00]);
    packet.extend_from_slice(&tpkt_len.to_be_bytes());
    packet.extend_from_slice(&x224);

    tokio::time::timeout(timeout, stream.write_all(&packet))
        .await
        .map_err(|_| RdpError::Timeout)?
        .map_err(RdpError::Io)?;

    let mut hdr = [0_u8; 4];
    tokio::time::timeout(timeout, stream.read_exact(&mut hdr))
        .await
        .map_err(|_| RdpError::Timeout)?
        .map_err(RdpError::Io)?;
    if hdr[0] != 0x03 {
        return Err(RdpError::Protocol("invalid TPKT version".to_owned()));
    }
    let resp_len = usize::from(u16::from_be_bytes([hdr[2], hdr[3]]));
    if !(11..=4096).contains(&resp_len) {
        return Err(RdpError::Protocol(
            "invalid X.224 response length".to_owned(),
        ));
    }
    let mut body = vec![0_u8; resp_len - 4];
    tokio::time::timeout(timeout, stream.read_exact(&mut body))
        .await
        .map_err(|_| RdpError::Timeout)?
        .map_err(RdpError::Io)?;
    if body.len() < 7 || (body[1] & 0xF0) != 0xD0 {
        return Err(RdpError::Protocol("expected X.224 CC-TPDU".to_owned()));
    }
    if body.len() >= 15 {
        let neg_type = body[7];
        let code = u32::from_le_bytes([body[11], body[12], body[13], body[14]]);
        if neg_type == 0x03 {
            return Err(RdpError::NegotiationFailed(code));
        }
        if neg_type == 0x02 {
            return Ok(code);
        }
    }
    Ok(PROTOCOL_RDP)
}

async fn write_tpkt_x224_data<S: AsyncWrite + Unpin>(
    stream: &mut S,
    payload: &[u8],
    timeout: Duration,
) -> Result<(), RdpError> {
    let total_len = (7 + payload.len()) as u16;
    let mut packet = Vec::with_capacity(usize::from(total_len));
    packet.extend_from_slice(&[0x03, 0x00]);
    packet.extend_from_slice(&total_len.to_be_bytes());
    packet.extend_from_slice(&[0x02, 0xF0, 0x80]); // X.224 Data TPDU
    packet.extend_from_slice(payload);
    tokio::time::timeout(timeout, stream.write_all(&packet))
        .await
        .map_err(|_| RdpError::Timeout)?
        .map_err(RdpError::Io)
}

async fn read_tpkt_x224_data<S: AsyncRead + Unpin>(
    stream: &mut S,
    timeout: Duration,
) -> Result<Vec<u8>, RdpError> {
    let mut hdr = [0_u8; 4];
    tokio::time::timeout(timeout, stream.read_exact(&mut hdr))
        .await
        .map_err(|_| RdpError::Timeout)?
        .map_err(RdpError::Io)?;
    if hdr[0] != 0x03 {
        return Err(RdpError::Protocol("expected TPKT frame".to_owned()));
    }
    let total_len = usize::from(u16::from_be_bytes([hdr[2], hdr[3]]));
    if !(7..=65_535).contains(&total_len) {
        return Err(RdpError::Protocol("invalid TPKT data length".to_owned()));
    }
    let mut body = vec![0_u8; total_len - 4];
    tokio::time::timeout(timeout, stream.read_exact(&mut body))
        .await
        .map_err(|_| RdpError::Timeout)?
        .map_err(RdpError::Io)?;
    if body.len() < 3 {
        return Err(RdpError::Protocol("truncated X.224 data".to_owned()));
    }
    Ok(body[3..].to_vec())
}

fn ber_encode_len(buf: &mut Vec<u8>, len: usize) {
    if len < 0x80 {
        buf.push(len as u8);
    } else if len <= 0xFF {
        buf.push(0x81);
        buf.push(len as u8);
    } else {
        buf.push(0x82);
        buf.extend_from_slice(&(len as u16).to_be_bytes());
    }
}

fn ber_octet_string(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x04];
    ber_encode_len(&mut out, data.len());
    out.extend_from_slice(data);
    out
}

fn ber_domain_params(max_channels: u16, max_users: u16, max_pdu: u16) -> Vec<u8> {
    let mut inner = Vec::new();
    let push_int = |buf: &mut Vec<u8>, val: u32| {
        buf.push(0x02);
        if val <= 0x7F {
            buf.push(1);
            buf.push(val as u8);
        } else if val <= 0x7FFF {
            buf.push(2);
            buf.extend_from_slice(&(val as u16).to_be_bytes());
        } else {
            buf.push(3);
            buf.push(((val >> 16) & 0xFF) as u8);
            buf.push(((val >> 8) & 0xFF) as u8);
            buf.push((val & 0xFF) as u8);
        }
    };
    push_int(&mut inner, u32::from(max_channels));
    push_int(&mut inner, u32::from(max_users));
    push_int(&mut inner, 0);
    push_int(&mut inner, 1);
    push_int(&mut inner, 0);
    push_int(&mut inner, 1);
    push_int(&mut inner, u32::from(max_pdu));
    push_int(&mut inner, 2);

    let mut out = vec![0x30];
    ber_encode_len(&mut out, inner.len());
    out.extend_from_slice(&inner);
    out
}

fn build_mcs_connect_initial(width: u16, height: u16, selected_protocol: u32) -> Vec<u8> {
    // GCC Client Core Data (CS_CORE 0xC001)
    let mut cs_core = Vec::with_capacity(216);
    cs_core.extend_from_slice(&0xC001_u16.to_le_bytes());
    cs_core.extend_from_slice(&216_u16.to_le_bytes());
    cs_core.extend_from_slice(&0x0008_0004_u32.to_le_bytes()); // RDP 5.0+
    cs_core.extend_from_slice(&width.to_le_bytes());
    cs_core.extend_from_slice(&height.to_le_bytes());
    cs_core.extend_from_slice(&0xCA01_u16.to_le_bytes()); // RNS_UD_COLOR_8BPP
    cs_core.extend_from_slice(&0xAA03_u16.to_le_bytes()); // SASSequence
    cs_core.extend_from_slice(&0x0000_0409_u32.to_le_bytes()); // US keyboard
    cs_core.extend_from_slice(&2600_u32.to_le_bytes()); // clientBuild
    let mut client_name = [0_u8; 32];
    for (idx, ch) in "FILEX".encode_utf16().enumerate() {
        let bytes = ch.to_le_bytes();
        client_name[idx * 2] = bytes[0];
        client_name[idx * 2 + 1] = bytes[1];
    }
    cs_core.extend_from_slice(&client_name);
    cs_core.extend_from_slice(&4_u32.to_le_bytes()); // keyboardType
    cs_core.extend_from_slice(&0_u32.to_le_bytes()); // keyboardSubType
    cs_core.extend_from_slice(&12_u32.to_le_bytes()); // keyboardFunctionKey
    cs_core.extend_from_slice(&[0_u8; 64]); // imeFileName
    cs_core.extend_from_slice(&0xCA01_u16.to_le_bytes()); // postBeta2ColorDepth
    cs_core.extend_from_slice(&1_u16.to_le_bytes()); // clientProductId
    cs_core.extend_from_slice(&0_u32.to_le_bytes()); // serialNumber
    cs_core.extend_from_slice(&24_u16.to_le_bytes()); // highColorDepth (24bpp)
    cs_core.extend_from_slice(&0x000F_u16.to_le_bytes()); // supportedColorDepths
    cs_core.extend_from_slice(&0x0001_u16.to_le_bytes()); // earlyCapabilityFlags (SUPPORT_ERRINFO_PDU)
    cs_core.extend_from_slice(&[0_u8; 64]); // clientDigProductId
    cs_core.push(0); // connectionType
    cs_core.push(0); // pad1octet
    cs_core.extend_from_slice(&selected_protocol.to_le_bytes());

    // GCC Client Security Data (CS_SECURITY 0xC002)
    let mut cs_sec = Vec::with_capacity(12);
    cs_sec.extend_from_slice(&0xC002_u16.to_le_bytes());
    cs_sec.extend_from_slice(&12_u16.to_le_bytes());
    cs_sec.extend_from_slice(&0_u32.to_le_bytes()); // TLS handles encryption
    cs_sec.extend_from_slice(&0_u32.to_le_bytes());

    // GCC Client Network Data (CS_NET 0xC003, 0 extra static channels)
    let mut cs_net = Vec::with_capacity(8);
    cs_net.extend_from_slice(&0xC003_u16.to_le_bytes());
    cs_net.extend_from_slice(&8_u16.to_le_bytes());
    cs_net.extend_from_slice(&0_u32.to_le_bytes());

    let mut gcc_blocks = Vec::new();
    gcc_blocks.extend_from_slice(&cs_core);
    gcc_blocks.extend_from_slice(&cs_sec);
    gcc_blocks.extend_from_slice(&cs_net);

    // T.124 GCC ConferenceCreateRequest wrapper
    let mut gcc = vec![
        0x00, 0x05, 0x00, 0x14, 0x7C, 0x00, 0x01, // PER header
    ];
    let remain = (14 + gcc_blocks.len()) as u16;
    gcc.push(((remain >> 8) as u8) | 0x80);
    gcc.push((remain & 0xFF) as u8);
    gcc.extend_from_slice(&[
        0x00, 0x08, 0x00, 0x10, 0x00, 0x01, 0xC0, 0x00, 0x44, 0x75, 0x63, 0x61, // "Duca"
    ]);
    let blocks_len = gcc_blocks.len() as u16;
    gcc.push(((blocks_len >> 8) as u8) | 0x80);
    gcc.push((blocks_len & 0xFF) as u8);
    gcc.extend_from_slice(&gcc_blocks);

    let mut mcs_body = Vec::new();
    mcs_body.extend_from_slice(&ber_octet_string(&[0x01])); // callingDomainSelector
    mcs_body.extend_from_slice(&ber_octet_string(&[0x01])); // calledDomainSelector
    mcs_body.extend_from_slice(&[0x01, 0x01, 0xFF]); // upwardFlag = true
    mcs_body.extend_from_slice(&ber_domain_params(34, 2, 65535));
    mcs_body.extend_from_slice(&ber_domain_params(1, 1, 1056));
    mcs_body.extend_from_slice(&ber_domain_params(65535, 64535, 65535));
    mcs_body.extend_from_slice(&ber_octet_string(&gcc));

    let mut mcs = vec![0x7F, 0x65]; // APPLICATION 101 (Connect-Initial)
    ber_encode_len(&mut mcs, mcs_body.len());
    mcs.extend_from_slice(&mcs_body);
    mcs
}

fn parse_mcs_attach_user_confirm(data: &[u8]) -> Result<u16, RdpError> {
    if data.len() < 4 || (data[0] >> 2) != 11 {
        return Err(RdpError::Protocol(
            "invalid MCS AttachUserConfirm".to_owned(),
        ));
    }
    if data[1] != 0 {
        return Err(RdpError::Protocol(
            "MCS AttachUserConfirm rejected".to_owned(),
        ));
    }
    Ok(u16::from_be_bytes([data[2], data[3]]) + 1001)
}

fn build_mcs_channel_join_request(user_id: u16, channel_id: u16) -> Vec<u8> {
    let mut out = Vec::with_capacity(5);
    out.push(0x38); // ChannelJoinRequest (14 << 2)
    out.extend_from_slice(&(user_id.saturating_sub(1001)).to_be_bytes());
    out.extend_from_slice(&channel_id.to_be_bytes());
    out
}

fn build_mcs_send_data_request(user_id: u16, channel_id: u16, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + payload.len());
    out.push(0x64); // SendDataRequest (25 << 2)
    out.extend_from_slice(&(user_id.saturating_sub(1001)).to_be_bytes());
    out.extend_from_slice(&channel_id.to_be_bytes());
    out.push(0x70); // priority high + segmentation begin|end
    if payload.len() >= 0x80 {
        out.push(((payload.len() >> 8) as u8) | 0x80);
        out.push((payload.len() & 0xFF) as u8);
    } else {
        out.push(payload.len() as u8);
    }
    out.extend_from_slice(payload);
    out
}

fn encode_utf16le_nul(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity((text.len() + 1) * 2);
    for unit in text.encode_utf16() {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    out.extend_from_slice(&[0, 0]);
    out
}

fn build_client_info_pdu(username: &str, password: &str, domain: &str) -> Vec<u8> {
    let dom = encode_utf16le_nul(domain);
    let user = encode_utf16le_nul(username);
    let pass = encode_utf16le_nul(password);
    let shell = [0_u8; 2];
    let dir = [0_u8; 2];

    let mut flags: u32 = 0x0000_0001 | 0x0000_0010 | 0x0000_0020; // MOUSE | UNICODE | REFRESH
    if !password.is_empty() {
        flags |= 0x0000_0008; // INFO_AUTOLOGON
    }

    let mut pdu = Vec::with_capacity(64 + dom.len() + user.len() + pass.len());
    // Basic Security Header: SEC_INFO_PKT (0x0040)
    pdu.extend_from_slice(&0x0040_u16.to_le_bytes());
    pdu.extend_from_slice(&0x0000_u16.to_le_bytes());
    // TS_INFO_PACKET
    pdu.extend_from_slice(&0_u32.to_le_bytes()); // CodePage
    pdu.extend_from_slice(&flags.to_le_bytes());
    pdu.extend_from_slice(&((dom.len() - 2) as u16).to_le_bytes());
    pdu.extend_from_slice(&((user.len() - 2) as u16).to_le_bytes());
    pdu.extend_from_slice(&((pass.len() - 2) as u16).to_le_bytes());
    pdu.extend_from_slice(&0_u16.to_le_bytes());
    pdu.extend_from_slice(&0_u16.to_le_bytes());
    pdu.extend_from_slice(&dom);
    pdu.extend_from_slice(&user);
    pdu.extend_from_slice(&pass);
    pdu.extend_from_slice(&shell);
    pdu.extend_from_slice(&dir);
    pdu
}

fn strip_x224_and_mcs_send_data(body: &[u8]) -> Option<&[u8]> {
    if body.len() < 10 {
        return None;
    }
    let mcs = &body[3..];
    if (mcs[0] >> 2) != 26 {
        return None;
    }
    let len_offset = 6;
    if mcs.len() <= len_offset {
        return None;
    }
    let payload_offset = if mcs[len_offset] & 0x80 != 0 {
        len_offset + 2
    } else {
        len_offset + 1
    };
    mcs.get(payload_offset..)
}

fn try_parse_demand_active(pdu: &[u8]) -> Option<u32> {
    if pdu.len() < 10 {
        return None;
    }
    let pdu_type = u16::from_le_bytes([pdu[2], pdu[3]]) & 0x000F;
    if pdu_type == 1 {
        Some(u32::from_le_bytes([pdu[6], pdu[7], pdu[8], pdu[9]]))
    } else {
        None
    }
}

fn build_confirm_active_pdu(share_id: u32, user_id: u16, width: u16, height: u16) -> Vec<u8> {
    // Minimal capability sets: General (1), Bitmap (2), Input (13)
    let mut general = vec![0_u8; 24];
    general[0..2].copy_from_slice(&1_u16.to_le_bytes());
    general[2..4].copy_from_slice(&24_u16.to_le_bytes());
    general[4..6].copy_from_slice(&1_u16.to_le_bytes()); // OS Major
    general[6..8].copy_from_slice(&3_u16.to_le_bytes()); // OS Minor
    general[8..10].copy_from_slice(&0x0200_u16.to_le_bytes()); // ProtocolVersion
    general[16..18].copy_from_slice(&0x0001_u16.to_le_bytes()); // FASTPATH_OUTPUT_SUPPORTED

    let mut bitmap = vec![0_u8; 28];
    bitmap[0..2].copy_from_slice(&2_u16.to_le_bytes());
    bitmap[2..4].copy_from_slice(&28_u16.to_le_bytes());
    bitmap[4..6].copy_from_slice(&24_u16.to_le_bytes()); // preferredBitsPerPixel
    bitmap[6..8].copy_from_slice(&1_u16.to_le_bytes());
    bitmap[8..10].copy_from_slice(&1_u16.to_le_bytes());
    bitmap[10..12].copy_from_slice(&1_u16.to_le_bytes());
    bitmap[12..14].copy_from_slice(&width.to_le_bytes());
    bitmap[14..16].copy_from_slice(&height.to_le_bytes());
    bitmap[18..20].copy_from_slice(&1_u16.to_le_bytes()); // desktopResizeFlag
    bitmap[20..22].copy_from_slice(&1_u16.to_le_bytes()); // bitmapCompressionFlag

    let mut input = vec![0_u8; 88];
    input[0..2].copy_from_slice(&13_u16.to_le_bytes());
    input[2..4].copy_from_slice(&88_u16.to_le_bytes());
    input[4..6].copy_from_slice(&0x0001_u16.to_le_bytes()); // INPUT_FLAG_SCANCODES

    let mut caps = Vec::new();
    caps.extend_from_slice(&3_u16.to_le_bytes()); // numberCapabilities
    caps.extend_from_slice(&0_u16.to_le_bytes());
    caps.extend_from_slice(&general);
    caps.extend_from_slice(&bitmap);
    caps.extend_from_slice(&input);

    let source_desc = b"MSTSC\0";
    let mut body = Vec::with_capacity(32 + caps.len());
    body.extend_from_slice(&share_id.to_le_bytes());
    body.extend_from_slice(&0x03EA_u16.to_le_bytes()); // originatorId
    body.extend_from_slice(&(source_desc.len() as u16).to_le_bytes());
    body.extend_from_slice(&(caps.len() as u16).to_le_bytes());
    body.extend_from_slice(source_desc);
    body.extend_from_slice(&caps);

    let total_len = (6 + body.len()) as u16;
    let mut out = Vec::with_capacity(usize::from(total_len));
    out.extend_from_slice(&total_len.to_le_bytes());
    out.extend_from_slice(&0x0013_u16.to_le_bytes()); // PDUTYPE_CONFIRMACTIVEPDU | version 1
    out.extend_from_slice(&user_id.to_le_bytes());
    out.extend_from_slice(&body);
    out
}

fn build_share_data_pdu(share_id: u32, user_id: u16, pdu_type2: u8, payload: &[u8]) -> Vec<u8> {
    let total_len = (18 + payload.len()) as u16;
    let mut out = Vec::with_capacity(usize::from(total_len));
    out.extend_from_slice(&total_len.to_le_bytes());
    out.extend_from_slice(&0x0017_u16.to_le_bytes()); // PDUTYPE_DATAPDU
    out.extend_from_slice(&user_id.to_le_bytes());
    out.extend_from_slice(&share_id.to_le_bytes());
    out.push(0); // pad1
    out.push(1); // STREAM_LOW
    out.extend_from_slice(&((payload.len() + 4) as u16).to_le_bytes());
    out.push(pdu_type2);
    out.push(0); // compressedType
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(payload);
    out
}

fn build_post_confirm_pdus(share_id: u32, user_id: u16) -> Vec<Vec<u8>> {
    vec![
        // Synchronize (31)
        build_share_data_pdu(share_id, user_id, 31, &[1, 0, 0xEA, 0x03]),
        // Control Cooperate (20, action=4)
        build_share_data_pdu(share_id, user_id, 20, &[4, 0, 0, 0, 0, 0, 0, 0]),
        // Control RequestControl (20, action=1)
        build_share_data_pdu(share_id, user_id, 20, &[1, 0, 0, 0, 0, 0, 0, 0]),
        // FontList (39)
        build_share_data_pdu(share_id, user_id, 39, &[0, 0, 0, 0, 3, 0, 50, 0]),
    ]
}

pub fn build_fastpath_key_input(scancode: u16, extended: bool, pressed: bool) -> Vec<u8> {
    let mut event_flags: u8 = 0;
    if !pressed {
        event_flags |= 0x01; // FASTPATH_INPUT_KBDFLAGS_RELEASE
    }
    if extended {
        event_flags |= 0x02; // FASTPATH_INPUT_KBDFLAGS_EXTENDED
    }
    let event_header = event_flags; // FASTPATH_INPUT_EVENT_SCANCODE = 0 << 5
    // fpInputHeader: action=0 (fastpath), numEvents=1 (bits 2..5)
    let fp_header = 1_u8 << 2;
    vec![fp_header, 4, event_header, (scancode & 0xFF) as u8]
}

pub fn build_fastpath_mouse_input(x: u16, y: u16, flags: u16) -> Vec<u8> {
    let fp_header = 1_u8 << 2;
    let event_header = 1_u8 << 5; // FASTPATH_INPUT_EVENT_MOUSE
    let mut out = Vec::with_capacity(9);
    out.push(fp_header);
    out.push(9);
    out.push(event_header);
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&x.to_le_bytes());
    out.extend_from_slice(&y.to_le_bytes());
    out
}

fn handle_slowpath_bitmap_update(
    pdu: &[u8],
    fb: &mut [u8],
    fb_w: u16,
    fb_h: u16,
) -> Option<RdpFrameTile> {
    if pdu.len() < 22 {
        return None;
    }
    let pdu_type2 = pdu[14];
    if pdu_type2 != 2 {
        return None;
    }
    let update_type = u16::from_le_bytes([pdu[18], pdu[19]]);
    if update_type != 1 {
        return None;
    }
    decode_bitmap_update_data(&pdu[20..], fb, fb_w, fb_h)
}

fn handle_fastpath_updates(
    mut payload: &[u8],
    fb: &mut [u8],
    fb_w: u16,
    fb_h: u16,
) -> Option<RdpFrameTile> {
    let mut last_tile = None;
    while payload.len() >= 3 {
        let header = payload[0];
        let update_code = header & 0x0F;
        let compression = (header >> 6) & 0x03;
        let mut cursor = 1;
        if compression & 0x02 != 0 {
            cursor += 1;
        }
        if payload.len() < cursor + 2 {
            break;
        }
        let size = usize::from(u16::from_le_bytes([payload[cursor], payload[cursor + 1]]));
        cursor += 2;
        if payload.len() < cursor + size {
            break;
        }
        let chunk = &payload[cursor..cursor + size];
        payload = &payload[cursor + size..];
        if update_code == 0x01 && chunk.len() >= 4 {
            // FASTPATH_UPDATETYPE_BITMAP: updateType(2) + numberRectangles(2) + rects
            if let Some(tile) = decode_bitmap_update_data(&chunk[2..], fb, fb_w, fb_h) {
                last_tile = Some(tile);
            }
        }
    }
    last_tile
}

fn decode_bitmap_update_data(
    data: &[u8],
    fb: &mut [u8],
    fb_w: u16,
    fb_h: u16,
) -> Option<RdpFrameTile> {
    if data.len() < 2 {
        return None;
    }
    let count = usize::from(u16::from_le_bytes([data[0], data[1]]));
    let mut cursor = 2_usize;
    let mut dirty: Option<(u16, u16, u16, u16)> = None;
    for _ in 0..count.min(512) {
        if cursor + 18 > data.len() {
            break;
        }
        let left = u16::from_le_bytes([data[cursor], data[cursor + 1]]);
        let top = u16::from_le_bytes([data[cursor + 2], data[cursor + 3]]);
        let _right = u16::from_le_bytes([data[cursor + 4], data[cursor + 5]]);
        let _bottom = u16::from_le_bytes([data[cursor + 6], data[cursor + 7]]);
        let width = u16::from_le_bytes([data[cursor + 8], data[cursor + 9]]);
        let height = u16::from_le_bytes([data[cursor + 10], data[cursor + 11]]);
        let bpp = u16::from_le_bytes([data[cursor + 12], data[cursor + 13]]);
        let flags = u16::from_le_bytes([data[cursor + 14], data[cursor + 15]]);
        let buf_len = usize::from(u16::from_le_bytes([data[cursor + 16], data[cursor + 17]]));
        cursor += 18;
        if cursor + buf_len > data.len() {
            break;
        }
        let raw = &data[cursor..cursor + buf_len];
        cursor += buf_len;

        if flags & 0x0001 == 0
            && width > 0
            && height > 0
            && usize::from(left) + usize::from(width) <= usize::from(fb_w)
            && usize::from(top) + usize::from(height) <= usize::from(fb_h)
        {
            blit_rdp_uncompressed(fb, fb_w, left, top, width, height, bpp, raw);
            dirty = match dirty {
                None => Some((left, top, width, height)),
                Some((cx, cy, cw, ch)) => {
                    let x1 = cx.min(left);
                    let y1 = cy.min(top);
                    let x2 = cx.saturating_add(cw).max(left.saturating_add(width));
                    let y2 = cy.saturating_add(ch).max(top.saturating_add(height));
                    Some((x1, y1, x2.saturating_sub(x1), y2.saturating_sub(y1)))
                }
            };
        }
    }
    let (dx, dy, dw, dh) = dirty?;
    let png_bytes = encode_rgba_png(fb, fb_w, dx, dy, dw, dh).ok()?;
    Some(RdpFrameTile {
        desktop_width: fb_w,
        desktop_height: fb_h,
        x: dx,
        y: dy,
        width: dw,
        height: dh,
        png_base64: STANDARD.encode(png_bytes),
    })
}

#[allow(clippy::too_many_arguments)]
fn blit_rdp_uncompressed(
    fb: &mut [u8],
    fb_w: u16,
    left: u16,
    top: u16,
    w: u16,
    h: u16,
    bpp: u16,
    src: &[u8],
) {
    let bytes_per_pixel = match bpp {
        15 | 16 => 2,
        24 => 3,
        32 => 4,
        _ => return,
    };
    let row_len = usize::from(w) * bytes_per_pixel;
    if src.len() < row_len * usize::from(h) {
        return;
    }
    let stride = usize::from(fb_w) * 4;
    // RDP uncompressed bitmaps are bottom-up
    for row in 0..usize::from(h) {
        let src_row = usize::from(h) - 1 - row;
        let src_slice = &src[src_row * row_len..(src_row + 1) * row_len];
        let dst_row_off = (usize::from(top) + row) * stride + usize::from(left) * 4;
        for col in 0..usize::from(w) {
            let dst_off = dst_row_off + col * 4;
            let s_off = col * bytes_per_pixel;
            let (r, g, b) = match bytes_per_pixel {
                2 => {
                    let px = u16::from_le_bytes([src_slice[s_off], src_slice[s_off + 1]]);
                    (
                        (((px >> 11) & 0x1F) * 255 / 31) as u8,
                        (((px >> 5) & 0x3F) * 255 / 63) as u8,
                        ((px & 0x1F) * 255 / 31) as u8,
                    )
                }
                3 | 4 => (src_slice[s_off + 2], src_slice[s_off + 1], src_slice[s_off]),
                _ => (0, 0, 0),
            };
            fb[dst_off] = r;
            fb[dst_off + 1] = g;
            fb[dst_off + 2] = b;
            fb[dst_off + 3] = 255;
        }
    }
}

fn encode_rgba_png(
    fb: &[u8],
    fb_w: u16,
    x: u16,
    y: u16,
    w: u16,
    h: u16,
) -> Result<Vec<u8>, RdpError> {
    let mut out = Vec::with_capacity(usize::from(w) * usize::from(h));
    {
        let mut encoder = png::Encoder::new(&mut out, u32::from(w), u32::from(h));
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder
            .write_header()
            .map_err(|err| RdpError::Protocol(err.to_string()))?;
        let stride = usize::from(fb_w) * 4;
        let row_bytes = usize::from(w) * 4;
        let mut region = Vec::with_capacity(row_bytes * usize::from(h));
        for row in 0..usize::from(h) {
            let off = (usize::from(y) + row) * stride + usize::from(x) * 4;
            region.extend_from_slice(&fb[off..off + row_bytes]);
        }
        writer
            .write_image_data(&region)
            .map_err(|err| RdpError::Protocol(err.to_string()))?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::{
        PROTOCOL_RDP, PROTOCOL_SSL, build_fastpath_key_input, build_fastpath_mouse_input,
        decode_bitmap_update_data, perform_x224_negotiation,
    };

    #[tokio::test]
    async fn negotiates_x224_tls_protocol() {
        let (mut client, mut server) = tokio::io::duplex(4096);
        let srv = tokio::spawn(async move {
            let mut hdr = [0_u8; 4];
            server.read_exact(&mut hdr).await.unwrap();
            let len = usize::from(u16::from_be_bytes([hdr[2], hdr[3]]));
            let mut body = vec![0_u8; len - 4];
            server.read_exact(&mut body).await.unwrap();
            assert_eq!(body[1], 0xE0);

            // Reply with X.224 CC + RDP_NEG_RSP selecting PROTOCOL_SSL
            let mut resp = vec![0x03, 0x00, 0x00, 19, 14, 0xD0, 0, 0, 0, 0, 0];
            resp.extend_from_slice(&[0x02, 0x00, 0x08, 0x00]);
            resp.extend_from_slice(&PROTOCOL_SSL.to_le_bytes());
            server.write_all(&resp).await.unwrap();
        });
        let selected =
            perform_x224_negotiation(&mut client, "admin", PROTOCOL_SSL, Duration::from_secs(5))
                .await
                .expect("x224 succeeds");
        assert_eq!(selected, PROTOCOL_SSL);
        assert_ne!(selected, PROTOCOL_RDP);
        srv.await.unwrap();
    }

    #[test]
    fn encodes_fastpath_keyboard_and_mouse_inputs() {
        let key = build_fastpath_key_input(0x1E, false, true);
        assert_eq!(key, vec![0x04, 4, 0x00, 0x1E]);
        let mouse = build_fastpath_mouse_input(100, 200, 0x0800);
        assert_eq!(mouse.len(), 9);
        assert_eq!(mouse[2], 0x20);
    }

    #[test]
    fn decodes_uncompressed_24bpp_bitmap_update_to_png_tile() {
        let mut fb = vec![0_u8; 4 * 4 * 4];
        let mut data = Vec::new();
        data.extend_from_slice(&1_u16.to_le_bytes()); // 1 rect
        data.extend_from_slice(&0_u16.to_le_bytes()); // left
        data.extend_from_slice(&0_u16.to_le_bytes()); // top
        data.extend_from_slice(&1_u16.to_le_bytes()); // right
        data.extend_from_slice(&1_u16.to_le_bytes()); // bottom
        data.extend_from_slice(&2_u16.to_le_bytes()); // width
        data.extend_from_slice(&2_u16.to_le_bytes()); // height
        data.extend_from_slice(&24_u16.to_le_bytes()); // bpp
        data.extend_from_slice(&0_u16.to_le_bytes()); // uncompressed
        let pixels = vec![
            0x10_u8, 0x20, 0x30, 0x40, 0x50, 0x60, 0x70, 0x80, 0x90, 0xA0, 0xB0, 0xC0,
        ];
        data.extend_from_slice(&(pixels.len() as u16).to_le_bytes());
        data.extend_from_slice(&pixels);
        let tile = decode_bitmap_update_data(&data, &mut fb, 4, 4).expect("tile decoded");
        assert_eq!(tile.width, 2);
        assert_eq!(tile.height, 2);
        assert!(!tile.png_base64.is_empty());
    }
}
