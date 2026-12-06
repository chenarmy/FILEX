use std::{io::Read, time::Duration};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use cipher::{BlockCipherEncrypt, KeyInit};
use des::Des;
use filex_tls::{PresentedTlsCertificate, TlsTrustError, upgrade_tls_with_pin};
use flate2::{Decompress, FlushDecompress};
use thiserror::Error;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    sync::mpsc,
};

pub const MAX_FRAMEBUFFER_WIDTH: u16 = 4096;
pub const MAX_FRAMEBUFFER_HEIGHT: u16 = 4096;
const MAX_RECTS_PER_UPDATE: u16 = 1024;
const MAX_CLIPBOARD_BYTES: usize = 256 * 1024;
const MAX_ZLIB_COMPRESSED_BYTES: usize = 16 * 1024 * 1024;

const SEC_NONE: u8 = 1;
const SEC_VNC_AUTH: u8 = 2;
const SEC_VENCRYPT: u8 = 19;

const VENCRYPT_TLS_NONE: u32 = 257;
const VENCRYPT_TLS_VNC: u32 = 258;
const VENCRYPT_TLS_PLAIN: u32 = 259;
const VENCRYPT_X509_NONE: u32 = 260;
const VENCRYPT_X509_VNC: u32 = 261;
const VENCRYPT_X509_PLAIN: u32 = 262;

const ENC_RAW: i32 = 0;
const ENC_COPY_RECT: i32 = 1;
const ENC_ZLIB: i32 = 6;
const ENC_DESKTOP_SIZE: i32 = -223;

#[derive(Debug, Error)]
pub enum VncError {
    #[error("VNC operation timed out")]
    Timeout,
    #[error("VNC protocol error: {0}")]
    Protocol(String),
    #[error("VNC authentication failed")]
    AuthenticationFailed,
    #[error("VNC security type unsupported")]
    UnsupportedSecurity,
    #[error("unencrypted direct VNC connection requires explicit confirmation")]
    InsecureDirectNotAllowed,
    #[error("VNC TLS error: {0}")]
    Tls(#[from] TlsTrustError),
    #[error("VNC I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VncProbeInfo {
    pub tls_encrypted: bool,
    pub presented_cert: Option<PresentedTlsCertificate>,
    pub requires_password: bool,
    pub security_label: String,
}

#[derive(Debug, Clone)]
pub struct VncConnectOptions {
    pub server_host: String,
    pub username: Option<String>,
    pub password: Option<String>,
    pub expected_fingerprint_sha256: Option<String>,
    pub allow_unencrypted: bool,
    pub timeout: Duration,
}

#[derive(Debug, Clone)]
pub struct VncFrameTile {
    pub desktop_width: u16,
    pub desktop_height: u16,
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
    pub png_base64: String,
    pub desktop_name: Option<String>,
}

#[derive(Debug, Clone)]
pub enum VncEvent {
    Frame(VncFrameTile),
    Clipboard(String),
    Closed(Option<String>),
}

#[derive(Debug, Clone)]
pub enum VncCommand {
    Key { keysym: u32, pressed: bool },
    Pointer { x: u16, y: u16, button_mask: u8 },
    Clipboard(String),
    RefreshFull,
    Close,
}

trait AsyncTransport: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> AsyncTransport for T {}

enum NegotiatedSecurity {
    None,
    VncAuth,
    VeNCrypt(u32),
}

pub async fn probe_vnc_stream<S>(
    mut stream: S,
    server_host: &str,
    timeout: Duration,
) -> Result<VncProbeInfo, VncError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    negotiate_rfb_version(&mut stream, timeout).await?;
    let chosen = negotiate_security_type(&mut stream, timeout).await?;
    match chosen {
        NegotiatedSecurity::None => Ok(VncProbeInfo {
            tls_encrypted: false,
            presented_cert: None,
            requires_password: false,
            security_label: "rfb-none".to_owned(),
        }),
        NegotiatedSecurity::VncAuth => Ok(VncProbeInfo {
            tls_encrypted: false,
            presented_cert: None,
            requires_password: true,
            security_label: "rfb-vncauth".to_owned(),
        }),
        NegotiatedSecurity::VeNCrypt(subtype) => {
            let (_tls, cert) = upgrade_tls_with_pin(stream, server_host, None, timeout).await?;
            let requires_password = matches!(
                subtype,
                VENCRYPT_TLS_VNC | VENCRYPT_TLS_PLAIN | VENCRYPT_X509_VNC | VENCRYPT_X509_PLAIN
            );
            Ok(VncProbeInfo {
                tls_encrypted: true,
                presented_cert: Some(cert),
                requires_password,
                security_label: format!("vencrypt-{subtype}"),
            })
        }
    }
}

pub async fn connect_vnc_stream<S>(
    mut stream: S,
    options: VncConnectOptions,
) -> Result<
    (
        mpsc::Sender<VncCommand>,
        mpsc::Receiver<VncEvent>,
        Option<PresentedTlsCertificate>,
    ),
    VncError,
>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let timeout = options.timeout;
    negotiate_rfb_version(&mut stream, timeout).await?;
    let chosen = negotiate_security_type(&mut stream, timeout).await?;

    let (mut transport, presented_cert): (
        Box<dyn AsyncTransport>,
        Option<PresentedTlsCertificate>,
    ) = match chosen {
        NegotiatedSecurity::None => {
            if !options.allow_unencrypted {
                return Err(VncError::InsecureDirectNotAllowed);
            }
            read_security_result(&mut stream, timeout).await?;
            (Box::new(stream), None)
        }
        NegotiatedSecurity::VncAuth => {
            if !options.allow_unencrypted {
                return Err(VncError::InsecureDirectNotAllowed);
            }
            perform_vnc_auth(
                &mut stream,
                options.password.as_deref().unwrap_or(""),
                timeout,
            )
            .await?;
            read_security_result(&mut stream, timeout).await?;
            (Box::new(stream), None)
        }
        NegotiatedSecurity::VeNCrypt(subtype) => {
            let (mut tls_stream, cert) = upgrade_tls_with_pin(
                stream,
                &options.server_host,
                options.expected_fingerprint_sha256.as_deref(),
                timeout,
            )
            .await?;
            match subtype {
                VENCRYPT_TLS_NONE | VENCRYPT_X509_NONE => {
                    read_security_result(&mut tls_stream, timeout).await?;
                }
                VENCRYPT_TLS_VNC | VENCRYPT_X509_VNC => {
                    perform_vnc_auth(
                        &mut tls_stream,
                        options.password.as_deref().unwrap_or(""),
                        timeout,
                    )
                    .await?;
                    read_security_result(&mut tls_stream, timeout).await?;
                }
                VENCRYPT_TLS_PLAIN | VENCRYPT_X509_PLAIN => {
                    perform_plain_auth(
                        &mut tls_stream,
                        options.username.as_deref().unwrap_or(""),
                        options.password.as_deref().unwrap_or(""),
                        timeout,
                    )
                    .await?;
                    read_security_result(&mut tls_stream, timeout).await?;
                }
                _ => return Err(VncError::UnsupportedSecurity),
            }
            (Box::new(tls_stream), Some(cert))
        }
    };

    // ClientInit: shared = 1
    write_all_timeout(&mut transport, &[1], timeout).await?;

    // ServerInit: width(2), height(2), pixel_format(16), name_len(4), name
    let mut init_hdr = [0_u8; 24];
    read_exact_timeout(&mut transport, &mut init_hdr, timeout).await?;
    let mut width = u16::from_be_bytes([init_hdr[0], init_hdr[1]]);
    let mut height = u16::from_be_bytes([init_hdr[2], init_hdr[3]]);
    if width == 0 || height == 0 || width > MAX_FRAMEBUFFER_WIDTH || height > MAX_FRAMEBUFFER_HEIGHT
    {
        return Err(VncError::Protocol(format!(
            "unsupported framebuffer dimensions {width}x{height}"
        )));
    }
    let name_len = u32::from_be_bytes([init_hdr[20], init_hdr[21], init_hdr[22], init_hdr[23]])
        .min(1024) as usize;
    let mut name_bytes = vec![0_u8; name_len];
    if name_len > 0 {
        read_exact_timeout(&mut transport, &mut name_bytes, timeout).await?;
    }
    let desktop_name = String::from_utf8_lossy(&name_bytes).trim().to_owned();
    let desktop_name_opt = (!desktop_name.is_empty()).then_some(desktop_name);

    // SetPixelFormat: 32bpp RGBA8888 (little-endian R at shift 0, G at 8, B at 16)
    let set_pf: [u8; 20] = [
        0, 0, 0, 0, // msg type 0 + 3 padding
        32, 24, 0, 1, // bpp=32, depth=24, big_endian=0, true_colour=1
        0, 255, 0, 255, 0, 255, // max R, G, B
        0, 8, 16, // shifts R=0, G=8, B=16
        0, 0, 0,
    ];
    write_all_timeout(&mut transport, &set_pf, timeout).await?;

    // SetEncodings: Zlib, CopyRect, Raw, DesktopSize
    let encodings: [i32; 4] = [ENC_ZLIB, ENC_COPY_RECT, ENC_RAW, ENC_DESKTOP_SIZE];
    let mut enc_msg = Vec::with_capacity(4 + encodings.len() * 4);
    enc_msg.extend_from_slice(&[2, 0]);
    enc_msg.extend_from_slice(&(encodings.len() as u16).to_be_bytes());
    for enc in encodings {
        enc_msg.extend_from_slice(&enc.to_be_bytes());
    }
    write_all_timeout(&mut transport, &enc_msg, timeout).await?;

    // Initial full FramebufferUpdateRequest
    send_fb_update_request(&mut transport, false, 0, 0, width, height, timeout).await?;

    let (cmd_tx, mut cmd_rx) = mpsc::channel::<VncCommand>(128);
    let (evt_tx, evt_rx) = mpsc::channel::<VncEvent>(16);

    tokio::spawn(async move {
        let mut framebuffer = vec![0_u8; usize::from(width) * usize::from(height) * 4];
        let mut zlib = Decompress::new(true);
        let mut sent_name = false;
        let mut first_msg_byte = [0_u8; 1];

        let close_reason: Option<String> = loop {
            tokio::select! {
                cmd = cmd_rx.recv() => {
                    match cmd {
                        Some(VncCommand::Key { keysym, pressed }) => {
                            let mut buf = [0_u8; 8];
                            buf[0] = 4;
                            buf[1] = u8::from(pressed);
                            buf[4..8].copy_from_slice(&keysym.to_be_bytes());
                            if transport.write_all(&buf).await.is_err() {
                                break Some("write_failed".to_owned());
                            }
                        }
                        Some(VncCommand::Pointer { x, y, button_mask }) => {
                            let mut buf = [0_u8; 6];
                            buf[0] = 5;
                            buf[1] = button_mask;
                            buf[2..4].copy_from_slice(&x.to_be_bytes());
                            buf[4..6].copy_from_slice(&y.to_be_bytes());
                            if transport.write_all(&buf).await.is_err() {
                                break Some("write_failed".to_owned());
                            }
                        }
                        Some(VncCommand::Clipboard(text)) => {
                            let bytes = text.as_bytes();
                            let clipped = &bytes[..bytes.len().min(MAX_CLIPBOARD_BYTES)];
                            let mut buf = Vec::with_capacity(8 + clipped.len());
                            buf.extend_from_slice(&[6, 0, 0, 0]);
                            buf.extend_from_slice(&(clipped.len() as u32).to_be_bytes());
                            buf.extend_from_slice(clipped);
                            if transport.write_all(&buf).await.is_err() {
                                break Some("write_failed".to_owned());
                            }
                        }
                        Some(VncCommand::RefreshFull) => {
                            if send_fb_update_request(&mut transport, false, 0, 0, width, height, Duration::from_secs(5)).await.is_err() {
                                break Some("write_failed".to_owned());
                            }
                        }
                        Some(VncCommand::Close) | None => {
                            break None;
                        }
                    }
                }
                read_res = transport.read_exact(&mut first_msg_byte) => {
                    if let Err(err) = read_res {
                        break Some(err.to_string());
                    }
                    match first_msg_byte[0] {
                        0 => {
                            // FramebufferUpdate
                            let mut hdr = [0_u8; 3];
                            if let Err(err) = transport.read_exact(&mut hdr).await {
                                break Some(err.to_string());
                            }
                            let num_rects = u16::from_be_bytes([hdr[1], hdr[2]]);
                            if num_rects > MAX_RECTS_PER_UPDATE {
                                break Some("too_many_rects".to_owned());
                            }
                            let mut dirty: Option<(u16, u16, u16, u16)> = None;
                            let mut failed: Option<String> = None;
                            for _ in 0..num_rects {
                                let mut rhdr = [0_u8; 12];
                                if let Err(err) = transport.read_exact(&mut rhdr).await {
                                    failed = Some(err.to_string());
                                    break;
                                }
                                let rx = u16::from_be_bytes([rhdr[0], rhdr[1]]);
                                let ry = u16::from_be_bytes([rhdr[2], rhdr[3]]);
                                let rw = u16::from_be_bytes([rhdr[4], rhdr[5]]);
                                let rh = u16::from_be_bytes([rhdr[6], rhdr[7]]);
                                let enc = i32::from_be_bytes([rhdr[8], rhdr[9], rhdr[10], rhdr[11]]);

                                if enc == ENC_DESKTOP_SIZE {
                                    if rw == 0 || rh == 0 || rw > MAX_FRAMEBUFFER_WIDTH || rh > MAX_FRAMEBUFFER_HEIGHT {
                                        failed = Some("invalid_desktop_size".to_owned());
                                        break;
                                    }
                                    width = rw;
                                    height = rh;
                                    framebuffer = vec![0_u8; usize::from(width) * usize::from(height) * 4];
                                    dirty = Some((0, 0, width, height));
                                    continue;
                                }

                                if usize::from(rx) + usize::from(rw) > usize::from(width)
                                    || usize::from(ry) + usize::from(rh) > usize::from(height)
                                {
                                    failed = Some("rect_out_of_bounds".to_owned());
                                    break;
                                }

                                match enc {
                                    ENC_RAW => {
                                        let byte_len = usize::from(rw) * usize::from(rh) * 4;
                                        let mut raw = vec![0_u8; byte_len];
                                        if let Err(err) = transport.read_exact(&mut raw).await {
                                            failed = Some(err.to_string());
                                            break;
                                        }
                                        blit_rgba_rect(&mut framebuffer, width, rx, ry, rw, rh, &raw);
                                        dirty = merge_dirty_rect(dirty, rx, ry, rw, rh);
                                    }
                                    ENC_COPY_RECT => {
                                        let mut src = [0_u8; 4];
                                        if let Err(err) = transport.read_exact(&mut src).await {
                                            failed = Some(err.to_string());
                                            break;
                                        }
                                        let sx = u16::from_be_bytes([src[0], src[1]]);
                                        let sy = u16::from_be_bytes([src[2], src[3]]);
                                        copy_rgba_rect(&mut framebuffer, width, height, sx, sy, rx, ry, rw, rh);
                                        dirty = merge_dirty_rect(dirty, rx, ry, rw, rh);
                                    }
                                    ENC_ZLIB => {
                                        let mut len_buf = [0_u8; 4];
                                        if let Err(err) = transport.read_exact(&mut len_buf).await {
                                            failed = Some(err.to_string());
                                            break;
                                        }
                                        let compressed_len = u32::from_be_bytes(len_buf) as usize;
                                        if compressed_len > MAX_ZLIB_COMPRESSED_BYTES {
                                            failed = Some("zlib_rect_too_large".to_owned());
                                            break;
                                        }
                                        let mut compressed = vec![0_u8; compressed_len];
                                        if let Err(err) = transport.read_exact(&mut compressed).await {
                                            failed = Some(err.to_string());
                                            break;
                                        }
                                        let expected = usize::from(rw) * usize::from(rh) * 4;
                                        let mut raw = vec![0_u8; expected];
                                        if decompress_zlib_chunk(&mut zlib, &compressed, &mut raw).is_err() {
                                            failed = Some("zlib_decode_failed".to_owned());
                                            break;
                                        }
                                        blit_rgba_rect(&mut framebuffer, width, rx, ry, rw, rh, &raw);
                                        dirty = merge_dirty_rect(dirty, rx, ry, rw, rh);
                                    }
                                    _ => {
                                        failed = Some(format!("unsupported_encoding_{enc}"));
                                        break;
                                    }
                                }
                            }
                            if let Some(reason) = failed {
                                break Some(reason);
                            }
                            if let Some((dx, dy, dw, dh)) = dirty
                                && dw > 0
                                && dh > 0
                                && let Ok(png_bytes) = encode_rgba_region_png(&framebuffer, width, dx, dy, dw, dh)
                            {
                                let tile = VncFrameTile {
                                    desktop_width: width,
                                    desktop_height: height,
                                    x: dx,
                                    y: dy,
                                    width: dw,
                                    height: dh,
                                    png_base64: STANDARD.encode(png_bytes),
                                    desktop_name: if !sent_name {
                                        sent_name = true;
                                        desktop_name_opt.clone()
                                    } else {
                                        None
                                    },
                                };
                                // Bounded non-blocking backpressure: drop frame if UI channel is full
                                let _ = evt_tx.try_send(VncEvent::Frame(tile));
                            }
                            if send_fb_update_request(&mut transport, true, 0, 0, width, height, Duration::from_secs(5)).await.is_err() {
                                break Some("write_failed".to_owned());
                            }
                        }
                        1 => {
                            // SetColourMapEntries: pad(1), first(2), count(2), count*6 bytes
                            let mut hdr = [0_u8; 5];
                            if let Err(err) = transport.read_exact(&mut hdr).await {
                                break Some(err.to_string());
                            }
                            let count = usize::from(u16::from_be_bytes([hdr[3], hdr[4]]));
                            let mut skip = vec![0_u8; count * 6];
                            if let Err(err) = transport.read_exact(&mut skip).await {
                                break Some(err.to_string());
                            }
                        }
                        2 => {
                            // Bell (no payload)
                        }
                        3 => {
                            // ServerCutText: pad(3), len(4), text
                            let mut hdr = [0_u8; 7];
                            if let Err(err) = transport.read_exact(&mut hdr).await {
                                break Some(err.to_string());
                            }
                            let len = u32::from_be_bytes([hdr[3], hdr[4], hdr[5], hdr[6]]) as usize;
                            if len > MAX_CLIPBOARD_BYTES * 4 {
                                break Some("clipboard_too_large".to_owned());
                            }
                            let mut text_bytes = vec![0_u8; len];
                            if let Err(err) = transport.read_exact(&mut text_bytes).await {
                                break Some(err.to_string());
                            }
                            let text = String::from_utf8_lossy(&text_bytes[..len.min(MAX_CLIPBOARD_BYTES)]).into_owned();
                            let _ = evt_tx.try_send(VncEvent::Clipboard(text));
                        }
                        other => {
                            break Some(format!("unknown_server_msg_{other}"));
                        }
                    }
                }
            }
        };
        let _ = evt_tx.send(VncEvent::Closed(close_reason)).await;
    });

    Ok((cmd_tx, evt_rx, presented_cert))
}

async fn read_exact_timeout<S: AsyncRead + Unpin>(
    stream: &mut S,
    buf: &mut [u8],
    timeout: Duration,
) -> Result<(), VncError> {
    tokio::time::timeout(timeout, stream.read_exact(buf))
        .await
        .map_err(|_| VncError::Timeout)?
        .map(|_| ())
        .map_err(VncError::Io)
}

async fn write_all_timeout<S: AsyncWrite + Unpin>(
    stream: &mut S,
    buf: &[u8],
    timeout: Duration,
) -> Result<(), VncError> {
    tokio::time::timeout(timeout, stream.write_all(buf))
        .await
        .map_err(|_| VncError::Timeout)?
        .map_err(VncError::Io)
}

async fn negotiate_rfb_version<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    timeout: Duration,
) -> Result<(), VncError> {
    let mut server_ver = [0_u8; 12];
    read_exact_timeout(stream, &mut server_ver, timeout).await?;
    if !server_ver.starts_with(b"RFB ") || server_ver[11] != b'\n' {
        return Err(VncError::Protocol("invalid RFB banner".to_owned()));
    }
    write_all_timeout(stream, b"RFB 003.008\n", timeout).await?;
    Ok(())
}

async fn negotiate_security_type<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    timeout: Duration,
) -> Result<NegotiatedSecurity, VncError> {
    let mut count_buf = [0_u8; 1];
    read_exact_timeout(stream, &mut count_buf, timeout).await?;
    let count = usize::from(count_buf[0]);
    if count == 0 {
        let reason = read_reason_string(stream, timeout)
            .await
            .unwrap_or_default();
        return Err(VncError::Protocol(format!(
            "server rejected connection: {reason}"
        )));
    }
    let mut types = vec![0_u8; count];
    read_exact_timeout(stream, &mut types, timeout).await?;

    if types.contains(&SEC_VENCRYPT) {
        write_all_timeout(stream, &[SEC_VENCRYPT], timeout).await?;
        let mut ver = [0_u8; 2];
        read_exact_timeout(stream, &mut ver, timeout).await?;
        write_all_timeout(stream, &[0, 2], timeout).await?;
        let mut status = [0_u8; 1];
        read_exact_timeout(stream, &mut status, timeout).await?;
        if status[0] != 0 {
            return Err(VncError::UnsupportedSecurity);
        }
        let mut sub_count = [0_u8; 1];
        read_exact_timeout(stream, &mut sub_count, timeout).await?;
        let mut sub_raw = vec![0_u8; usize::from(sub_count[0]) * 4];
        read_exact_timeout(stream, &mut sub_raw, timeout).await?;
        let subtypes: Vec<u32> = sub_raw
            .chunks_exact(4)
            .map(|c| u32::from_be_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        let preferred = [
            VENCRYPT_X509_VNC,
            VENCRYPT_X509_PLAIN,
            VENCRYPT_X509_NONE,
            VENCRYPT_TLS_VNC,
            VENCRYPT_TLS_PLAIN,
            VENCRYPT_TLS_NONE,
        ];
        let Some(&chosen) = preferred.iter().find(|cand| subtypes.contains(cand)) else {
            return Err(VncError::UnsupportedSecurity);
        };
        write_all_timeout(stream, &chosen.to_be_bytes(), timeout).await?;
        let mut ack = [0_u8; 1];
        read_exact_timeout(stream, &mut ack, timeout).await?;
        if ack[0] != 1 {
            return Err(VncError::UnsupportedSecurity);
        }
        return Ok(NegotiatedSecurity::VeNCrypt(chosen));
    }
    if types.contains(&SEC_VNC_AUTH) {
        write_all_timeout(stream, &[SEC_VNC_AUTH], timeout).await?;
        return Ok(NegotiatedSecurity::VncAuth);
    }
    if types.contains(&SEC_NONE) {
        write_all_timeout(stream, &[SEC_NONE], timeout).await?;
        return Ok(NegotiatedSecurity::None);
    }
    Err(VncError::UnsupportedSecurity)
}

pub fn encrypt_vnc_challenge(password: &str, challenge: &[u8; 16]) -> [u8; 16] {
    let mut key = [0_u8; 8];
    for (dst, src) in key.iter_mut().zip(password.as_bytes().iter()) {
        *dst = src.reverse_bits();
    }
    let cipher = Des::new_from_slice(&key).expect("8-byte DES key");
    let mut out = *challenge;
    let mut block1 = cipher::Array::try_from(&out[0..8]).expect("block 1");
    let mut block2 = cipher::Array::try_from(&out[8..16]).expect("block 2");
    cipher.encrypt_block(&mut block1);
    cipher.encrypt_block(&mut block2);
    out[0..8].copy_from_slice(&block1);
    out[8..16].copy_from_slice(&block2);
    out
}

async fn perform_vnc_auth<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    password: &str,
    timeout: Duration,
) -> Result<(), VncError> {
    let mut challenge = [0_u8; 16];
    read_exact_timeout(stream, &mut challenge, timeout).await?;
    let response = encrypt_vnc_challenge(password, &challenge);
    write_all_timeout(stream, &response, timeout).await?;
    Ok(())
}

async fn perform_plain_auth<S: AsyncWrite + Unpin>(
    stream: &mut S,
    username: &str,
    password: &str,
    timeout: Duration,
) -> Result<(), VncError> {
    let u = username.as_bytes();
    let p = password.as_bytes();
    let mut buf = Vec::with_capacity(8 + u.len() + p.len());
    buf.extend_from_slice(&(u.len() as u32).to_be_bytes());
    buf.extend_from_slice(&(p.len() as u32).to_be_bytes());
    buf.extend_from_slice(u);
    buf.extend_from_slice(p);
    write_all_timeout(stream, &buf, timeout).await
}

async fn read_security_result<S: AsyncRead + Unpin>(
    stream: &mut S,
    timeout: Duration,
) -> Result<(), VncError> {
    let mut result = [0_u8; 4];
    read_exact_timeout(stream, &mut result, timeout).await?;
    if u32::from_be_bytes(result) == 0 {
        Ok(())
    } else {
        let _ = read_reason_string(stream, timeout).await;
        Err(VncError::AuthenticationFailed)
    }
}

async fn read_reason_string<S: AsyncRead + Unpin>(
    stream: &mut S,
    timeout: Duration,
) -> Result<String, VncError> {
    let mut len_buf = [0_u8; 4];
    read_exact_timeout(stream, &mut len_buf, timeout).await?;
    let len = u32::from_be_bytes(len_buf).min(512) as usize;
    let mut buf = vec![0_u8; len];
    read_exact_timeout(stream, &mut buf, timeout).await?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

async fn send_fb_update_request<S: AsyncWrite + Unpin>(
    stream: &mut S,
    incremental: bool,
    x: u16,
    y: u16,
    w: u16,
    h: u16,
    timeout: Duration,
) -> Result<(), VncError> {
    let mut req = [0_u8; 10];
    req[0] = 3;
    req[1] = u8::from(incremental);
    req[2..4].copy_from_slice(&x.to_be_bytes());
    req[4..6].copy_from_slice(&y.to_be_bytes());
    req[6..8].copy_from_slice(&w.to_be_bytes());
    req[8..10].copy_from_slice(&h.to_be_bytes());
    write_all_timeout(stream, &req, timeout).await
}

fn blit_rgba_rect(fb: &mut [u8], fb_width: u16, x: u16, y: u16, w: u16, h: u16, raw: &[u8]) {
    let stride = usize::from(fb_width) * 4;
    let row_bytes = usize::from(w) * 4;
    for row in 0..usize::from(h) {
        let dst_offset = (usize::from(y) + row) * stride + usize::from(x) * 4;
        let src_offset = row * row_bytes;
        let dst = &mut fb[dst_offset..dst_offset + row_bytes];
        let src = &raw[src_offset..src_offset + row_bytes];
        for (d_px, s_px) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
            d_px[0] = s_px[0];
            d_px[1] = s_px[1];
            d_px[2] = s_px[2];
            d_px[3] = 255;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn copy_rgba_rect(
    fb: &mut [u8],
    fb_width: u16,
    fb_height: u16,
    sx: u16,
    sy: u16,
    dx: u16,
    dy: u16,
    w: u16,
    h: u16,
) {
    if usize::from(sx) + usize::from(w) > usize::from(fb_width)
        || usize::from(sy) + usize::from(h) > usize::from(fb_height)
    {
        return;
    }
    let stride = usize::from(fb_width) * 4;
    let row_bytes = usize::from(w) * 4;
    let mut scratch = vec![0_u8; row_bytes * usize::from(h)];
    for row in 0..usize::from(h) {
        let src_off = (usize::from(sy) + row) * stride + usize::from(sx) * 4;
        let dst_off = row * row_bytes;
        scratch[dst_off..dst_off + row_bytes].copy_from_slice(&fb[src_off..src_off + row_bytes]);
    }
    for row in 0..usize::from(h) {
        let dst_off = (usize::from(dy) + row) * stride + usize::from(dx) * 4;
        let src_off = row * row_bytes;
        fb[dst_off..dst_off + row_bytes].copy_from_slice(&scratch[src_off..src_off + row_bytes]);
    }
}

fn merge_dirty_rect(
    current: Option<(u16, u16, u16, u16)>,
    x: u16,
    y: u16,
    w: u16,
    h: u16,
) -> Option<(u16, u16, u16, u16)> {
    if w == 0 || h == 0 {
        return current;
    }
    match current {
        None => Some((x, y, w, h)),
        Some((cx, cy, cw, ch)) => {
            let x1 = cx.min(x);
            let y1 = cy.min(y);
            let x2 = cx.saturating_add(cw).max(x.saturating_add(w));
            let y2 = cy.saturating_add(ch).max(y.saturating_add(h));
            Some((x1, y1, x2.saturating_sub(x1), y2.saturating_sub(y1)))
        }
    }
}

fn decompress_zlib_chunk(
    zlib: &mut Decompress,
    compressed: &[u8],
    out: &mut [u8],
) -> Result<(), VncError> {
    let mut in_pos = 0_usize;
    let mut out_pos = 0_usize;
    while out_pos < out.len() {
        let before_in = zlib.total_in();
        let before_out = zlib.total_out();
        zlib.decompress(
            &compressed[in_pos..],
            &mut out[out_pos..],
            FlushDecompress::Sync,
        )
        .map_err(|err| VncError::Protocol(err.to_string()))?;
        let consumed = (zlib.total_in() - before_in) as usize;
        let produced = (zlib.total_out() - before_out) as usize;
        in_pos += consumed;
        out_pos += produced;
        if consumed == 0 && produced == 0 {
            break;
        }
    }
    if out_pos != out.len() {
        // Fallback single-shot zlib decode if server resets stream per rect
        let mut decoder = flate2::read::ZlibDecoder::new(compressed);
        decoder
            .read_exact(out)
            .map_err(|err| VncError::Protocol(err.to_string()))?;
    }
    Ok(())
}

pub fn encode_rgba_region_png(
    fb: &[u8],
    fb_width: u16,
    x: u16,
    y: u16,
    w: u16,
    h: u16,
) -> Result<Vec<u8>, VncError> {
    let mut out = Vec::with_capacity(usize::from(w) * usize::from(h));
    {
        let mut encoder = png::Encoder::new(&mut out, u32::from(w), u32::from(h));
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder
            .write_header()
            .map_err(|err| VncError::Protocol(err.to_string()))?;
        let stride = usize::from(fb_width) * 4;
        let row_bytes = usize::from(w) * 4;
        let mut region = Vec::with_capacity(row_bytes * usize::from(h));
        for row in 0..usize::from(h) {
            let off = (usize::from(y) + row) * stride + usize::from(x) * 4;
            region.extend_from_slice(&fb[off..off + row_bytes]);
        }
        writer
            .write_image_data(&region)
            .map_err(|err| VncError::Protocol(err.to_string()))?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::{
        VncCommand, VncConnectOptions, VncEvent, connect_vnc_stream, encrypt_vnc_challenge,
        probe_vnc_stream,
    };

    #[tokio::test]
    async fn loopback_vnc_auth_and_raw_framebuffer_roundtrip() {
        let (client_stream, mut server_stream) = tokio::io::duplex(64 * 1024);
        let password = "secret";
        let challenge = [1_u8; 16];
        let expected_resp = encrypt_vnc_challenge(password, &challenge);

        let server = tokio::spawn(async move {
            server_stream.write_all(b"RFB 003.008\n").await.unwrap();
            let mut banner = [0_u8; 12];
            server_stream.read_exact(&mut banner).await.unwrap();
            assert_eq!(&banner, b"RFB 003.008\n");

            // Offer VncAuth (2)
            server_stream.write_all(&[1, 2]).await.unwrap();
            let mut chosen = [0_u8; 1];
            server_stream.read_exact(&mut chosen).await.unwrap();
            assert_eq!(chosen[0], 2);

            // Challenge / response
            server_stream.write_all(&challenge).await.unwrap();
            let mut resp = [0_u8; 16];
            server_stream.read_exact(&mut resp).await.unwrap();
            assert_eq!(resp, expected_resp);
            server_stream.write_all(&0_u32.to_be_bytes()).await.unwrap();

            // ClientInit
            let mut ci = [0_u8; 1];
            server_stream.read_exact(&mut ci).await.unwrap();

            // ServerInit: 4x4 desktop named "lab"
            let mut si = Vec::new();
            si.extend_from_slice(&4_u16.to_be_bytes());
            si.extend_from_slice(&4_u16.to_be_bytes());
            si.extend_from_slice(&[32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 0, 8, 16, 0, 0, 0]);
            si.extend_from_slice(&3_u32.to_be_bytes());
            si.extend_from_slice(b"lab");
            server_stream.write_all(&si).await.unwrap();

            // Read SetPixelFormat (20), SetEncodings (20), FramebufferUpdateRequest (10)
            let mut setup = [0_u8; 50];
            server_stream.read_exact(&mut setup).await.unwrap();

            // Send 1 Raw 4x4 rectangle
            let mut fbu = vec![0, 0, 0, 1];
            fbu.extend_from_slice(&0_u16.to_be_bytes());
            fbu.extend_from_slice(&0_u16.to_be_bytes());
            fbu.extend_from_slice(&4_u16.to_be_bytes());
            fbu.extend_from_slice(&4_u16.to_be_bytes());
            fbu.extend_from_slice(&0_i32.to_be_bytes());
            fbu.extend_from_slice(&[0x80_u8; 4 * 4 * 4]);
            server_stream.write_all(&fbu).await.unwrap();

            // Expect incremental request (10 bytes) + KeyEvent (8 bytes)
            let mut after = [0_u8; 18];
            server_stream.read_exact(&mut after).await.unwrap();
            assert_eq!(after[10], 4);
        });

        let (tx, mut rx, cert) = connect_vnc_stream(
            client_stream,
            VncConnectOptions {
                server_host: "127.0.0.1".to_owned(),
                username: None,
                password: Some(password.to_owned()),
                expected_fingerprint_sha256: None,
                allow_unencrypted: true,
                timeout: Duration::from_secs(5),
            },
        )
        .await
        .expect("vnc connects");
        assert!(cert.is_none());

        let frame = rx.recv().await.expect("frame arrives");
        match frame {
            VncEvent::Frame(tile) => {
                assert_eq!(tile.desktop_width, 4);
                assert_eq!(tile.desktop_height, 4);
                assert_eq!(tile.desktop_name.as_deref(), Some("lab"));
                assert!(!tile.png_base64.is_empty());
            }
            other => panic!("expected frame, got {other:?}"),
        }
        tx.send(VncCommand::Key {
            keysym: 0x0061,
            pressed: true,
        })
        .await
        .unwrap();
        server.await.unwrap();
        let _ = tx.send(VncCommand::Close).await;
    }

    #[tokio::test]
    async fn probe_identifies_plain_vncauth_without_sending_credentials() {
        let (client_stream, mut server_stream) = tokio::io::duplex(4096);
        let server = tokio::spawn(async move {
            server_stream.write_all(b"RFB 003.008\n").await.unwrap();
            let mut banner = [0_u8; 12];
            server_stream.read_exact(&mut banner).await.unwrap();
            server_stream.write_all(&[1, 2]).await.unwrap();
            let mut chosen = [0_u8; 1];
            server_stream.read_exact(&mut chosen).await.unwrap();
            assert_eq!(chosen[0], 2);
        });
        let probe = probe_vnc_stream(client_stream, "127.0.0.1", Duration::from_secs(5))
            .await
            .expect("probe succeeds");
        assert!(!probe.tls_encrypted);
        assert!(probe.requires_password);
        server.await.unwrap();
    }
}
