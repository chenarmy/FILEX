use std::{env, path::PathBuf, time::Duration};

use ring::rand::{SecureRandom, SystemRandom};
use russh::{Channel, client};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::mpsc,
};
use zeroize::Zeroizing;

use crate::SshError;

pub const X11_MAX_CONCURRENT_CHANNELS: usize = 64;
const X11_SETUP_MAX_BYTES: usize = 4096;
const X11_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct X11ForwardingRequest {
    pub display: Option<String>,
    pub single_connection: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum X11LocalTarget {
    #[cfg(unix)]
    UnixSocket { path: PathBuf, display_number: u16 },
    Tcp {
        host: String,
        port: u16,
        display_number: u16,
    },
}

impl X11LocalTarget {
    pub fn display_number(&self) -> u16 {
        match self {
            #[cfg(unix)]
            Self::UnixSocket { display_number, .. } => *display_number,
            Self::Tcp { display_number, .. } => *display_number,
        }
    }
}

pub fn generate_spoofed_cookie() -> Result<(String, [u8; 16]), SshError> {
    let rng = SystemRandom::new();
    let mut raw = [0_u8; 16];
    rng.fill(&mut raw)
        .map_err(|_| SshError::X11ForwardUnavailable)?;
    let mut hex = String::with_capacity(32);
    for byte in raw {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    Ok((hex, raw))
}

pub fn resolve_local_x11_target(
    override_display: Option<&str>,
) -> Result<X11LocalTarget, SshError> {
    let raw_display = override_display
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| env::var("DISPLAY").ok().filter(|v| !v.trim().is_empty()))
        .unwrap_or_else(|| ":0".to_owned());

    parse_display_spec(&raw_display)
}

pub fn parse_display_spec(spec: &str) -> Result<X11LocalTarget, SshError> {
    let trimmed = spec.trim();
    if trimmed.is_empty() || trimmed.len() > 256 || trimmed.chars().any(char::is_control) {
        return Err(SshError::X11ForwardUnavailable);
    }

    #[cfg(unix)]
    if trimmed.starts_with('/') {
        let display_number = trimmed
            .rsplit_once('X')
            .and_then(|(_, digits)| digits.parse::<u16>().ok())
            .unwrap_or(0);
        return Ok(X11LocalTarget::UnixSocket {
            path: PathBuf::from(trimmed),
            display_number,
        });
    }

    let (host_part, display_part) = trimmed
        .rsplit_once(':')
        .ok_or(SshError::X11ForwardUnavailable)?;
    let display_num_str = display_part
        .split('.')
        .next()
        .ok_or(SshError::X11ForwardUnavailable)?;
    let display_number = display_num_str
        .parse::<u16>()
        .map_err(|_| SshError::X11ForwardUnavailable)?;
    if display_number > 999 {
        return Err(SshError::X11ForwardUnavailable);
    }

    #[cfg(unix)]
    if host_part.is_empty() || host_part.eq_ignore_ascii_case("unix") {
        let socket_path = PathBuf::from(format!("/tmp/.X11-unix/X{display_number}"));
        if socket_path.exists() {
            return Ok(X11LocalTarget::UnixSocket {
                path: socket_path,
                display_number,
            });
        }
    }

    let host = if host_part.is_empty() || host_part.eq_ignore_ascii_case("unix") {
        "127.0.0.1".to_owned()
    } else {
        host_part.to_owned()
    };
    let port = 6000_u16
        .checked_add(display_number)
        .ok_or(SshError::X11ForwardUnavailable)?;
    Ok(X11LocalTarget::Tcp {
        host,
        port,
        display_number,
    })
}

fn pad4(len: usize) -> usize {
    (4 - (len % 4)) % 4
}

fn read_u16(bytes: &[u8], little_endian: bool) -> u16 {
    if little_endian {
        u16::from_le_bytes([bytes[0], bytes[1]])
    } else {
        u16::from_be_bytes([bytes[0], bytes[1]])
    }
}

fn write_u16(value: u16, little_endian: bool) -> [u8; 2] {
    if little_endian {
        value.to_le_bytes()
    } else {
        value.to_be_bytes()
    }
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0_u8;
    for (a, b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

pub fn verify_and_rewrite_x11_setup(
    packet: &[u8],
    expected_spoofed_cookie: &[u8; 16],
    real_cookie: Option<&[u8]>,
) -> Result<(Vec<u8>, usize), SshError> {
    if packet.len() < 12 {
        return Err(SshError::X11CookieRejected);
    }
    let little_endian = match packet[0] {
        b'l' => true,
        b'B' => false,
        _ => return Err(SshError::X11CookieRejected),
    };
    let proto_name_len = usize::from(read_u16(&packet[6..8], little_endian));
    let proto_data_len = usize::from(read_u16(&packet[8..10], little_endian));
    let name_padded = proto_name_len
        .checked_add(pad4(proto_name_len))
        .ok_or(SshError::X11CookieRejected)?;
    let data_padded = proto_data_len
        .checked_add(pad4(proto_data_len))
        .ok_or(SshError::X11CookieRejected)?;
    let total_setup_len = 12_usize
        .checked_add(name_padded)
        .and_then(|len| len.checked_add(data_padded))
        .ok_or(SshError::X11CookieRejected)?;
    if total_setup_len > X11_SETUP_MAX_BYTES || packet.len() < total_setup_len {
        return Err(SshError::X11CookieRejected);
    }

    let proto_name = &packet[12..12 + proto_name_len];
    let data_start = 12 + name_padded;
    let proto_data = &packet[data_start..data_start + proto_data_len];

    if proto_name != b"MIT-MAGIC-COOKIE-1" || !constant_time_eq(proto_data, expected_spoofed_cookie)
    {
        return Err(SshError::X11CookieRejected);
    }

    let mut rewritten = Vec::with_capacity(total_setup_len + (packet.len() - total_setup_len));
    rewritten.extend_from_slice(&packet[0..6]);
    if let Some(real) = real_cookie.filter(|cookie| !cookie.is_empty() && cookie.len() <= 256) {
        let name = b"MIT-MAGIC-COOKIE-1";
        rewritten.extend_from_slice(&write_u16(name.len() as u16, little_endian));
        rewritten.extend_from_slice(&write_u16(real.len() as u16, little_endian));
        rewritten.extend_from_slice(&[0, 0]);
        rewritten.extend_from_slice(name);
        rewritten.resize(rewritten.len() + pad4(name.len()), 0);
        rewritten.extend_from_slice(real);
        rewritten.resize(rewritten.len() + pad4(real.len()), 0);
    } else {
        rewritten.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
    }
    rewritten.extend_from_slice(&packet[total_setup_len..]);
    Ok((rewritten, total_setup_len))
}

pub fn parse_xauthority_bytes(bytes: &[u8], display_number: u16) -> Option<Zeroizing<Vec<u8>>> {
    let target_num = display_number.to_string();
    let mut offset = 0_usize;
    while offset + 2 <= bytes.len() {
        let _family = u16::from_be_bytes([bytes[offset], bytes[offset + 1]]);
        offset += 2;

        let read_field = |cursor: &mut usize| -> Option<&[u8]> {
            if *cursor + 2 > bytes.len() {
                return None;
            }
            let len = usize::from(u16::from_be_bytes([bytes[*cursor], bytes[*cursor + 1]]));
            *cursor += 2;
            if *cursor + len > bytes.len() {
                return None;
            }
            let slice = &bytes[*cursor..*cursor + len];
            *cursor += len;
            Some(slice)
        };

        let _addr = read_field(&mut offset)?;
        let number = read_field(&mut offset)?;
        let name = read_field(&mut offset)?;
        let data = read_field(&mut offset)?;

        if name == b"MIT-MAGIC-COOKIE-1"
            && (number.is_empty() || number == target_num.as_bytes())
            && !data.is_empty()
        {
            return Some(Zeroizing::new(data.to_vec()));
        }
    }
    None
}

async fn load_local_xauthority_cookie(display_number: u16) -> Option<Zeroizing<Vec<u8>>> {
    let path = env::var_os("XAUTHORITY").map(PathBuf::from).or_else(|| {
        env::var_os("HOME")
            .or_else(|| env::var_os("USERPROFILE"))
            .map(|home| PathBuf::from(home).join(".Xauthority"))
    })?;
    let bytes = tokio::fs::read(path).await.ok()?;
    if bytes.len() > 256 * 1024 {
        return None;
    }
    parse_xauthority_bytes(&bytes, display_number)
}

pub fn spawn_x11_forward_dispatcher(
    mut receiver: mpsc::Receiver<Channel<client::Msg>>,
    target: X11LocalTarget,
    spoofed_cookie: [u8; 16],
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut active = tokio::task::JoinSet::new();
        loop {
            tokio::select! {
                _ = active.join_next(), if !active.is_empty() => {}
                incoming = receiver.recv() => {
                    let Some(channel) = incoming else {
                        break;
                    };
                    if active.len() >= X11_MAX_CONCURRENT_CHANNELS {
                        let _ = channel.close().await;
                        continue;
                    }
                    let target_clone = target.clone();
                    active.spawn(async move {
                        let _ = bridge_single_x11_channel(channel, target_clone, spoofed_cookie).await;
                    });
                }
            }
        }
        active.abort_all();
        while active.join_next().await.is_some() {}
    })
}

async fn bridge_single_x11_channel(
    channel: Channel<client::Msg>,
    target: X11LocalTarget,
    spoofed_cookie: [u8; 16],
) -> Result<(), SshError> {
    let mut remote = channel.into_stream();
    let mut setup_buf = Vec::with_capacity(256);
    let mut chunk = [0_u8; 512];

    let rewritten = tokio::time::timeout(X11_HANDSHAKE_TIMEOUT, async {
        loop {
            let read = remote.read(&mut chunk).await.map_err(russh::Error::from)?;
            if read == 0 {
                return Err(SshError::X11CookieRejected);
            }
            setup_buf.extend_from_slice(&chunk[..read]);
            if setup_buf.len() > X11_SETUP_MAX_BYTES {
                return Err(SshError::X11CookieRejected);
            }
            if setup_buf.len() >= 12 {
                let little_endian = match setup_buf[0] {
                    b'l' => true,
                    b'B' => false,
                    _ => return Err(SshError::X11CookieRejected),
                };
                let name_len = usize::from(read_u16(&setup_buf[6..8], little_endian));
                let data_len = usize::from(read_u16(&setup_buf[8..10], little_endian));
                let needed = 12 + name_len + pad4(name_len) + data_len + pad4(data_len);
                if needed > X11_SETUP_MAX_BYTES {
                    return Err(SshError::X11CookieRejected);
                }
                if setup_buf.len() >= needed {
                    let real_cookie = load_local_xauthority_cookie(target.display_number()).await;
                    let (rewritten, _) = verify_and_rewrite_x11_setup(
                        &setup_buf,
                        &spoofed_cookie,
                        real_cookie.as_deref().map(Vec::as_slice),
                    )?;
                    return Ok(rewritten);
                }
            }
        }
    })
    .await
    .map_err(|_| SshError::Timeout)??;

    match target {
        #[cfg(unix)]
        X11LocalTarget::UnixSocket { path, .. } => {
            let mut local = tokio::time::timeout(
                X11_HANDSHAKE_TIMEOUT,
                tokio::net::UnixStream::connect(&path),
            )
            .await
            .map_err(|_| SshError::Timeout)?
            .map_err(|_| SshError::X11ForwardUnavailable)?;
            local
                .write_all(&rewritten)
                .await
                .map_err(|_| SshError::X11ForwardUnavailable)?;
            let _ = tokio::io::copy_bidirectional(&mut remote, &mut local).await;
        }
        X11LocalTarget::Tcp { host, port, .. } => {
            let mut local = tokio::time::timeout(
                X11_HANDSHAKE_TIMEOUT,
                TcpStream::connect((host.as_str(), port)),
            )
            .await
            .map_err(|_| SshError::Timeout)?
            .map_err(|_| SshError::X11ForwardUnavailable)?;
            local
                .write_all(&rewritten)
                .await
                .map_err(|_| SshError::X11ForwardUnavailable)?;
            let _ = tokio::io::copy_bidirectional(&mut remote, &mut local).await;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        X11LocalTarget, generate_spoofed_cookie, parse_display_spec, parse_xauthority_bytes,
        verify_and_rewrite_x11_setup,
    };

    fn build_x11_setup(little_endian: bool, name: &[u8], cookie: &[u8], tail: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.push(if little_endian { b'l' } else { b'B' });
        out.push(0);
        let encode_u16 = |v: u16| {
            if little_endian {
                v.to_le_bytes()
            } else {
                v.to_be_bytes()
            }
        };
        out.extend_from_slice(&encode_u16(11));
        out.extend_from_slice(&encode_u16(0));
        out.extend_from_slice(&encode_u16(name.len() as u16));
        out.extend_from_slice(&encode_u16(cookie.len() as u16));
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(name);
        out.resize(out.len() + ((4 - (name.len() % 4)) % 4), 0);
        out.extend_from_slice(cookie);
        out.resize(out.len() + ((4 - (cookie.len() % 4)) % 4), 0);
        out.extend_from_slice(tail);
        out
    }

    #[test]
    fn generates_unique_hex_spoofed_cookies() {
        let (hex_a, raw_a) = generate_spoofed_cookie().expect("cookie a");
        let (hex_b, raw_b) = generate_spoofed_cookie().expect("cookie b");
        assert_eq!(hex_a.len(), 32);
        assert_ne!(raw_a, raw_b);
        assert_ne!(hex_a, hex_b);
    }

    #[test]
    fn swaps_valid_spoofed_cookie_and_preserves_trailing_payload() {
        let spoofed = [0x11_u8; 16];
        let real = [0xAA_u8; 16];
        let packet = build_x11_setup(true, b"MIT-MAGIC-COOKIE-1", &spoofed, b"hello");
        let (rewritten, _) = verify_and_rewrite_x11_setup(&packet, &spoofed, Some(&real))
            .expect("valid spoofed cookie accepted");
        assert!(rewritten.windows(16).any(|w| w == real));
        assert!(!rewritten.windows(16).any(|w| w == spoofed));
        assert!(rewritten.ends_with(b"hello"));
    }

    #[test]
    fn rejects_invalid_spoofed_cookie() {
        let spoofed = [0x11_u8; 16];
        let wrong = [0x22_u8; 16];
        let packet = build_x11_setup(false, b"MIT-MAGIC-COOKIE-1", &wrong, b"");
        assert!(verify_and_rewrite_x11_setup(&packet, &spoofed, None).is_err());
    }

    #[test]
    fn parses_xauthority_entry_for_display() {
        let mut raw = Vec::new();
        raw.extend_from_slice(&256_u16.to_be_bytes());
        let push = |buf: &mut Vec<u8>, bytes: &[u8]| {
            buf.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
            buf.extend_from_slice(bytes);
        };
        push(&mut raw, b"localhost");
        push(&mut raw, b"10");
        push(&mut raw, b"MIT-MAGIC-COOKIE-1");
        push(&mut raw, &[0xAB_u8; 16]);
        let found = parse_xauthority_bytes(&raw, 10).expect("cookie found");
        assert_eq!(found.as_slice(), &[0xAB_u8; 16]);
        assert!(parse_xauthority_bytes(&raw, 0).is_none());
    }

    #[test]
    fn parses_tcp_display_spec() {
        let target = parse_display_spec("127.0.0.1:2.0").expect("display parsed");
        assert_eq!(
            target,
            X11LocalTarget::Tcp {
                host: "127.0.0.1".to_owned(),
                port: 6002,
                display_number: 2,
            }
        );
    }
}
