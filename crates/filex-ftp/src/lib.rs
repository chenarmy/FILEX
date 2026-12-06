use std::time::Duration;

use filex_contracts::{FtpSecurityMode, RemoteFileEntry};
use filex_tls::{PresentedTlsCertificate, TlsTrustError, upgrade_tls_with_pin};
use thiserror::Error;
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    net::TcpStream,
};

const MAX_RESPONSE_LINE_BYTES: usize = 8192;
const MAX_RESPONSE_LINES: usize = 64;
const MAX_LIST_ENTRIES: usize = 10_000;

#[derive(Debug, Error)]
pub enum FtpError {
    #[error("FTP operation timed out")]
    Timeout,
    #[error("FTP authentication failed")]
    AuthenticationFailed,
    #[error("FTP server returned error {code}: {message}")]
    CommandFailed { code: u16, message: String },
    #[error("FTP protocol error: {0}")]
    Protocol(String),
    #[error("plain unencrypted FTP requires explicit confirmation")]
    InsecurePlainNotAllowed,
    #[error("FTPS TLS error: {0}")]
    Tls(#[from] TlsTrustError),
    #[error("FTP I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FtpProbeInfo {
    pub security_mode: FtpSecurityMode,
    pub presented_cert: Option<PresentedTlsCertificate>,
}

#[derive(Debug, Clone)]
pub struct FtpConnectOptions {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub security_mode: FtpSecurityMode,
    pub expected_fingerprint_sha256: Option<String>,
    pub allow_insecure_plain: bool,
    pub timeout: Duration,
}

trait AsyncTransport: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> AsyncTransport for T {}

pub struct FtpClient {
    control: BufReader<Box<dyn AsyncTransport>>,
    host: String,
    security_mode: FtpSecurityMode,
    expected_fingerprint: Option<String>,
    timeout: Duration,
    presented_cert: Option<PresentedTlsCertificate>,
}

impl FtpClient {
    pub fn presented_cert(&self) -> Option<&PresentedTlsCertificate> {
        self.presented_cert.as_ref()
    }

    pub async fn probe_stream<S>(
        stream: S,
        host: &str,
        security_mode: FtpSecurityMode,
        timeout: Duration,
    ) -> Result<FtpProbeInfo, FtpError>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        match security_mode {
            FtpSecurityMode::PlainInsecure => {
                let mut reader = BufReader::new(stream);
                let (code, _) = read_ftp_response(&mut reader, timeout).await?;
                if code != 220 {
                    return Err(FtpError::Protocol(format!("unexpected FTP banner {code}")));
                }
                Ok(FtpProbeInfo {
                    security_mode,
                    presented_cert: None,
                })
            }
            FtpSecurityMode::ImplicitTls => {
                let (tls, cert) = upgrade_tls_with_pin(stream, host, None, timeout).await?;
                let mut reader = BufReader::new(tls);
                let (code, _) = read_ftp_response(&mut reader, timeout).await?;
                if code != 220 {
                    return Err(FtpError::Protocol(format!("unexpected FTPS banner {code}")));
                }
                Ok(FtpProbeInfo {
                    security_mode,
                    presented_cert: Some(cert),
                })
            }
            FtpSecurityMode::ExplicitTls => {
                let mut reader = BufReader::new(stream);
                let (code, _) = read_ftp_response(&mut reader, timeout).await?;
                if code != 220 {
                    return Err(FtpError::Protocol(format!("unexpected FTP banner {code}")));
                }
                write_ftp_command(reader.get_mut(), "AUTH TLS", timeout).await?;
                let (auth_code, auth_msg) = read_ftp_response(&mut reader, timeout).await?;
                if auth_code != 234 {
                    return Err(FtpError::CommandFailed {
                        code: auth_code,
                        message: auth_msg,
                    });
                }
                let raw_stream = reader.into_inner();
                let (_tls, cert) = upgrade_tls_with_pin(raw_stream, host, None, timeout).await?;
                Ok(FtpProbeInfo {
                    security_mode,
                    presented_cert: Some(cert),
                })
            }
        }
    }

    pub async fn connect_stream<S>(stream: S, options: FtpConnectOptions) -> Result<Self, FtpError>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let timeout = options.timeout;
        let (mut control, presented_cert): (
            BufReader<Box<dyn AsyncTransport>>,
            Option<PresentedTlsCertificate>,
        ) = match options.security_mode {
            FtpSecurityMode::PlainInsecure => {
                if !options.allow_insecure_plain {
                    return Err(FtpError::InsecurePlainNotAllowed);
                }
                let mut reader = BufReader::new(Box::new(stream) as Box<dyn AsyncTransport>);
                let (code, msg) = read_ftp_response(&mut reader, timeout).await?;
                if code != 220 {
                    return Err(FtpError::CommandFailed { code, message: msg });
                }
                (reader, None)
            }
            FtpSecurityMode::ImplicitTls => {
                let (tls, cert) = upgrade_tls_with_pin(
                    stream,
                    &options.host,
                    options.expected_fingerprint_sha256.as_deref(),
                    timeout,
                )
                .await?;
                let mut reader = BufReader::new(Box::new(tls) as Box<dyn AsyncTransport>);
                let (code, msg) = read_ftp_response(&mut reader, timeout).await?;
                if code != 220 {
                    return Err(FtpError::CommandFailed { code, message: msg });
                }
                (reader, Some(cert))
            }
            FtpSecurityMode::ExplicitTls => {
                let mut reader = BufReader::new(stream);
                let (code, msg) = read_ftp_response(&mut reader, timeout).await?;
                if code != 220 {
                    return Err(FtpError::CommandFailed { code, message: msg });
                }
                write_ftp_command(reader.get_mut(), "AUTH TLS", timeout).await?;
                let (auth_code, auth_msg) = read_ftp_response(&mut reader, timeout).await?;
                if auth_code != 234 {
                    return Err(FtpError::CommandFailed {
                        code: auth_code,
                        message: auth_msg,
                    });
                }
                let raw_stream = reader.into_inner();
                let (tls, cert) = upgrade_tls_with_pin(
                    raw_stream,
                    &options.host,
                    options.expected_fingerprint_sha256.as_deref(),
                    timeout,
                )
                .await?;
                (
                    BufReader::new(Box::new(tls) as Box<dyn AsyncTransport>),
                    Some(cert),
                )
            }
        };

        // USER / PASS
        let safe_user = sanitize_ftp_arg(&options.username)?;
        write_ftp_command(control.get_mut(), &format!("USER {safe_user}"), timeout).await?;
        let (user_code, _) = read_ftp_response(&mut control, timeout).await?;
        if user_code == 331 {
            let safe_pass = sanitize_ftp_arg(&options.password)?;
            write_ftp_command(control.get_mut(), &format!("PASS {safe_pass}"), timeout).await?;
            let (pass_code, _) = read_ftp_response(&mut control, timeout).await?;
            if pass_code != 230 {
                return Err(FtpError::AuthenticationFailed);
            }
        } else if user_code != 230 {
            return Err(FtpError::AuthenticationFailed);
        }

        // Binary mode & protected data channel for FTPS
        let _ = send_expect(&mut control, "TYPE I", &[200], timeout).await;
        let _ = send_expect(
            &mut control,
            "OPTS UTF8 ON",
            &[200, 202, 500, 501, 502],
            timeout,
        )
        .await;
        if options.security_mode != FtpSecurityMode::PlainInsecure {
            let _ = send_expect(&mut control, "PBSZ 0", &[200], timeout).await?;
            let _ = send_expect(&mut control, "PROT P", &[200], timeout).await?;
        }

        let pinned = presented_cert
            .as_ref()
            .map(|c| c.fingerprint_sha256.clone())
            .or(options.expected_fingerprint_sha256);

        Ok(Self {
            control,
            host: options.host,
            security_mode: options.security_mode,
            expected_fingerprint: pinned,
            timeout,
            presented_cert,
        })
    }

    pub async fn pwd(&mut self) -> Result<String, FtpError> {
        let (_, msg) = send_expect(&mut self.control, "PWD", &[257], self.timeout).await?;
        if let Some(start) = msg.find('"')
            && let Some(end) = msg[start + 1..].find('"')
        {
            return Ok(msg[start + 1..start + 1 + end].to_owned());
        }
        Ok("/".to_owned())
    }

    pub async fn list_directory(&mut self, path: &str) -> Result<Vec<RemoteFileEntry>, FtpError> {
        let normalized_dir = normalize_ftp_dir(path);
        let safe_dir = sanitize_ftp_arg(&normalized_dir)?;
        send_expect(
            &mut self.control,
            &format!("CWD {safe_dir}"),
            &[250],
            self.timeout,
        )
        .await?;

        let data_stream = self.open_data_channel().await?;
        write_ftp_command(self.control.get_mut(), "LIST", self.timeout).await?;
        let (pre_code, pre_msg) = read_ftp_response(&mut self.control, self.timeout).await?;
        if !matches!(pre_code, 125 | 150) {
            return Err(FtpError::CommandFailed {
                code: pre_code,
                message: pre_msg,
            });
        }
        let mut raw = Vec::new();
        tokio::time::timeout(
            self.timeout,
            data_stream.take(4 * 1024 * 1024).read_to_end(&mut raw),
        )
        .await
        .map_err(|_| FtpError::Timeout)?
        .map_err(FtpError::Io)?;
        let (done_code, done_msg) = read_ftp_response(&mut self.control, self.timeout).await?;
        if !matches!(done_code, 226 | 250) {
            return Err(FtpError::CommandFailed {
                code: done_code,
                message: done_msg,
            });
        }

        let listing_text = String::from_utf8_lossy(&raw);
        Ok(parse_ftp_list(&normalized_dir, &listing_text))
    }

    pub async fn mkdir(&mut self, path: &str) -> Result<(), FtpError> {
        let safe = sanitize_ftp_arg(path)?;
        send_expect(
            &mut self.control,
            &format!("MKD {safe}"),
            &[257],
            self.timeout,
        )
        .await?;
        Ok(())
    }

    pub async fn delete_file(&mut self, path: &str) -> Result<(), FtpError> {
        let safe = sanitize_ftp_arg(path)?;
        send_expect(
            &mut self.control,
            &format!("DELE {safe}"),
            &[250],
            self.timeout,
        )
        .await?;
        Ok(())
    }

    pub async fn delete_dir(&mut self, path: &str) -> Result<(), FtpError> {
        let safe = sanitize_ftp_arg(path)?;
        send_expect(
            &mut self.control,
            &format!("RMD {safe}"),
            &[250],
            self.timeout,
        )
        .await?;
        Ok(())
    }

    pub async fn rename(&mut self, from: &str, to: &str) -> Result<(), FtpError> {
        let safe_from = sanitize_ftp_arg(from)?;
        let safe_to = sanitize_ftp_arg(to)?;
        send_expect(
            &mut self.control,
            &format!("RNFR {safe_from}"),
            &[350],
            self.timeout,
        )
        .await?;
        send_expect(
            &mut self.control,
            &format!("RNTO {safe_to}"),
            &[250],
            self.timeout,
        )
        .await?;
        Ok(())
    }

    pub async fn download_bytes(
        &mut self,
        remote_path: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>, FtpError> {
        let safe = sanitize_ftp_arg(remote_path)?;
        let data_stream = self.open_data_channel().await?;
        write_ftp_command(
            self.control.get_mut(),
            &format!("RETR {safe}"),
            self.timeout,
        )
        .await?;
        let (pre_code, pre_msg) = read_ftp_response(&mut self.control, self.timeout).await?;
        if !matches!(pre_code, 125 | 150) {
            return Err(FtpError::CommandFailed {
                code: pre_code,
                message: pre_msg,
            });
        }
        let mut out = Vec::new();
        tokio::time::timeout(
            self.timeout,
            data_stream
                .take((max_bytes + 1) as u64)
                .read_to_end(&mut out),
        )
        .await
        .map_err(|_| FtpError::Timeout)?
        .map_err(FtpError::Io)?;
        let (done_code, done_msg) = read_ftp_response(&mut self.control, self.timeout).await?;
        if !matches!(done_code, 226 | 250) {
            return Err(FtpError::CommandFailed {
                code: done_code,
                message: done_msg,
            });
        }
        if out.len() > max_bytes {
            return Err(FtpError::Protocol(
                "remote file exceeds size bound".to_owned(),
            ));
        }
        Ok(out)
    }

    pub async fn upload_bytes(&mut self, remote_path: &str, bytes: &[u8]) -> Result<(), FtpError> {
        let safe = sanitize_ftp_arg(remote_path)?;
        let mut data_stream = self.open_data_channel().await?;
        write_ftp_command(
            self.control.get_mut(),
            &format!("STOR {safe}"),
            self.timeout,
        )
        .await?;
        let (pre_code, pre_msg) = read_ftp_response(&mut self.control, self.timeout).await?;
        if !matches!(pre_code, 125 | 150) {
            return Err(FtpError::CommandFailed {
                code: pre_code,
                message: pre_msg,
            });
        }
        tokio::time::timeout(self.timeout, data_stream.write_all(bytes))
            .await
            .map_err(|_| FtpError::Timeout)?
            .map_err(FtpError::Io)?;
        let _ = tokio::time::timeout(self.timeout, data_stream.shutdown()).await;
        drop(data_stream);
        let (done_code, done_msg) = read_ftp_response(&mut self.control, self.timeout).await?;
        if !matches!(done_code, 226 | 250) {
            return Err(FtpError::CommandFailed {
                code: done_code,
                message: done_msg,
            });
        }
        Ok(())
    }

    pub async fn quit(mut self) {
        let _ = write_ftp_command(self.control.get_mut(), "QUIT", Duration::from_secs(2)).await;
    }

    async fn open_data_channel(&mut self) -> Result<Box<dyn AsyncTransport>, FtpError> {
        write_ftp_command(self.control.get_mut(), "EPSV", self.timeout).await?;
        let (code, msg) = read_ftp_response(&mut self.control, self.timeout).await?;
        let data_port = if code == 229 {
            parse_epsv_port(&msg)?
        } else {
            let (_, pasv_msg) =
                send_expect(&mut self.control, "PASV", &[227], self.timeout).await?;
            parse_pasv_port(&pasv_msg)?
        };
        let tcp = tokio::time::timeout(
            self.timeout,
            TcpStream::connect((self.host.as_str(), data_port)),
        )
        .await
        .map_err(|_| FtpError::Timeout)?
        .map_err(FtpError::Io)?;

        if self.security_mode != FtpSecurityMode::PlainInsecure {
            let (tls, _) = upgrade_tls_with_pin(
                tcp,
                &self.host,
                self.expected_fingerprint.as_deref(),
                self.timeout,
            )
            .await?;
            Ok(Box::new(tls))
        } else {
            Ok(Box::new(tcp))
        }
    }
}

fn sanitize_ftp_arg(arg: &str) -> Result<&str, FtpError> {
    if arg.contains(['\r', '\n', '\0']) {
        return Err(FtpError::Protocol(
            "control character in FTP argument".to_owned(),
        ));
    }
    Ok(arg)
}

fn normalize_ftp_dir(path: &str) -> String {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed == "." {
        "/".to_owned()
    } else if trimmed.starts_with('/') {
        trimmed.to_owned()
    } else {
        format!("/{trimmed}")
    }
}

async fn write_ftp_command<S: AsyncWrite + Unpin>(
    stream: &mut S,
    command: &str,
    timeout: Duration,
) -> Result<(), FtpError> {
    let line = format!("{command}\r\n");
    tokio::time::timeout(timeout, stream.write_all(line.as_bytes()))
        .await
        .map_err(|_| FtpError::Timeout)?
        .map_err(FtpError::Io)
}

async fn read_ftp_response<S: AsyncRead + Unpin>(
    reader: &mut BufReader<S>,
    timeout: Duration,
) -> Result<(u16, String), FtpError> {
    let mut first_code: Option<u16> = None;
    let mut message = String::new();
    for _ in 0..MAX_RESPONSE_LINES {
        let mut line = String::new();
        let bytes = tokio::time::timeout(timeout, reader.read_line(&mut line))
            .await
            .map_err(|_| FtpError::Timeout)?
            .map_err(FtpError::Io)?;
        if bytes == 0 || line.len() > MAX_RESPONSE_LINE_BYTES {
            return Err(FtpError::Protocol(
                "truncated or oversized FTP response".to_owned(),
            ));
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.len() >= 3
            && let Ok(code) = trimmed[0..3].parse::<u16>()
        {
            let sep = trimmed.as_bytes().get(3).copied().unwrap_or(b' ');
            if first_code.is_none() {
                first_code = Some(code);
            }
            if !message.is_empty() {
                message.push('\n');
            }
            message.push_str(trimmed.get(4..).unwrap_or(""));
            if sep == b' ' && first_code == Some(code) {
                return Ok((code, message));
            }
        }
    }
    Err(FtpError::Protocol(
        "unterminated multiline FTP response".to_owned(),
    ))
}

async fn send_expect<S: AsyncRead + AsyncWrite + Unpin>(
    reader: &mut BufReader<S>,
    command: &str,
    expected_codes: &[u16],
    timeout: Duration,
) -> Result<(u16, String), FtpError> {
    write_ftp_command(reader.get_mut(), command, timeout).await?;
    let (code, message) = read_ftp_response(reader, timeout).await?;
    if expected_codes.contains(&code) {
        Ok((code, message))
    } else {
        Err(FtpError::CommandFailed { code, message })
    }
}

pub fn parse_epsv_port(response: &str) -> Result<u16, FtpError> {
    let start = response
        .find("(|||")
        .ok_or_else(|| FtpError::Protocol("malformed EPSV response".to_owned()))?;
    let rest = &response[start + 4..];
    let end = rest
        .find("|)")
        .ok_or_else(|| FtpError::Protocol("malformed EPSV response".to_owned()))?;
    rest[..end]
        .parse::<u16>()
        .map_err(|_| FtpError::Protocol("invalid EPSV port".to_owned()))
}

pub fn parse_pasv_port(response: &str) -> Result<u16, FtpError> {
    let start = response
        .find('(')
        .ok_or_else(|| FtpError::Protocol("malformed PASV response".to_owned()))?;
    let end = response[start + 1..]
        .find(')')
        .ok_or_else(|| FtpError::Protocol("malformed PASV response".to_owned()))?;
    let parts: Vec<u16> = response[start + 1..start + 1 + end]
        .split(',')
        .filter_map(|p| p.trim().parse::<u16>().ok())
        .collect();
    if parts.len() != 6 {
        return Err(FtpError::Protocol("invalid PASV tuple".to_owned()));
    }
    Ok(parts[4] * 256 + parts[5])
}

pub fn parse_ftp_list(parent_dir: &str, listing: &str) -> Vec<RemoteFileEntry> {
    let mut entries = Vec::new();
    let base = parent_dir.trim_end_matches('/');
    for line in listing.lines().take(MAX_LIST_ENTRIES) {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("total ") {
            continue;
        }
        let tokens: Vec<&str> = trimmed.split_whitespace().collect();
        if tokens.len() < 9 {
            continue;
        }
        let perms = tokens[0];
        let is_directory = perms.starts_with('d');
        let is_symlink = perms.starts_with('l');
        let permissions_mode = parse_unix_perm_bits(perms);
        let size = tokens[4].parse::<u64>().ok();
        let raw_name = tokens[8..].join(" ");
        let (name, symlink_target) = if is_symlink {
            match raw_name.split_once(" -> ") {
                Some((link, target)) => (link.to_owned(), Some(target.to_owned())),
                None => (raw_name, None),
            }
        } else {
            (raw_name, None)
        };
        if matches!(name.as_str(), "." | "..") || name.is_empty() {
            continue;
        }
        let path = if base.is_empty() {
            format!("/{name}")
        } else {
            format!("{base}/{name}")
        };
        entries.push(RemoteFileEntry {
            name,
            path,
            is_directory,
            is_symlink,
            size: if is_directory { None } else { size },
            modified_at_ms: None,
            permissions_mode,
            uid: None,
            gid: None,
            symlink_target,
        });
    }
    entries
}

fn parse_unix_perm_bits(perms: &str) -> Option<u32> {
    let bytes = perms.as_bytes();
    if bytes.len() < 10 {
        return None;
    }
    let mut mode = 0_u32;
    let flags = [
        (1, b'r', 0o400),
        (2, b'w', 0o200),
        (3, b'x', 0o100),
        (4, b'r', 0o040),
        (5, b'w', 0o020),
        (6, b'x', 0o010),
        (7, b'r', 0o004),
        (8, b'w', 0o002),
        (9, b'x', 0o001),
    ];
    for (idx, ch, bit) in flags {
        if bytes[idx] == ch {
            mode |= bit;
        }
    }
    Some(mode)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use filex_contracts::FtpSecurityMode;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    use super::{FtpClient, FtpConnectOptions, parse_epsv_port, parse_ftp_list, parse_pasv_port};

    #[test]
    fn parses_epsv_pasv_and_unix_list() {
        assert_eq!(
            parse_epsv_port("Entering Extended Passive Mode (|||2121|)").unwrap(),
            2121
        );
        assert_eq!(
            parse_pasv_port("Entering Passive Mode (127,0,0,1,8,73)").unwrap(),
            2121
        );
        let list = "total 12\ndrwxr-xr-x 2 root root 4096 Dec 01 12:00 logs\n-rw-r--r-- 1 root root 1024 Dec 01 12:01 app.conf\n";
        let entries = parse_ftp_list("/srv", list);
        assert_eq!(entries.len(), 2);
        assert!(entries[0].is_directory);
        assert_eq!(entries[0].permissions_mode, Some(0o755));
        assert_eq!(entries[0].path, "/srv/logs");
        assert!(!entries[1].is_directory);
        assert_eq!(entries[1].size, Some(1024));
    }

    #[tokio::test]
    async fn loopback_plain_ftp_requires_opt_in_and_lists_files() {
        let data_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let data_port = data_listener.local_addr().unwrap().port();
        let ctrl_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ctrl_port = ctrl_listener.local_addr().unwrap().port();

        let server = tokio::spawn(async move {
            let (stream, _) = ctrl_listener.accept().await.unwrap();
            let mut reader = BufReader::new(stream);
            reader
                .get_mut()
                .write_all(b"220 FILEX Mock FTP\r\n")
                .await
                .unwrap();
            let mut line = String::new();
            loop {
                line.clear();
                if reader.read_line(&mut line).await.unwrap() == 0 {
                    break;
                }
                let cmd = line.trim();
                if cmd.starts_with("USER ") {
                    reader
                        .get_mut()
                        .write_all(b"331 Password required\r\n")
                        .await
                        .unwrap();
                } else if cmd.starts_with("PASS ") {
                    reader
                        .get_mut()
                        .write_all(b"230 Logged in\r\n")
                        .await
                        .unwrap();
                } else if cmd.starts_with("TYPE ") || cmd.starts_with("OPTS ") {
                    reader.get_mut().write_all(b"200 OK\r\n").await.unwrap();
                } else if cmd == "PWD" {
                    reader
                        .get_mut()
                        .write_all(b"257 \"/data\"\r\n")
                        .await
                        .unwrap();
                } else if cmd.starts_with("CWD ") {
                    reader.get_mut().write_all(b"250 OK\r\n").await.unwrap();
                } else if cmd == "EPSV" {
                    let resp = format!("229 Entering Extended Passive Mode (|||{data_port}|)\r\n");
                    reader.get_mut().write_all(resp.as_bytes()).await.unwrap();
                } else if cmd == "LIST" {
                    reader
                        .get_mut()
                        .write_all(b"150 Opening data channel\r\n")
                        .await
                        .unwrap();
                    let (mut data_sock, _) = data_listener.accept().await.unwrap();
                    data_sock
                        .write_all(b"-rw-r--r-- 1 user grp 512 Dec 05 10:00 readme.txt\r\n")
                        .await
                        .unwrap();
                    drop(data_sock);
                    reader
                        .get_mut()
                        .write_all(b"226 Transfer complete\r\n")
                        .await
                        .unwrap();
                } else if cmd == "QUIT" {
                    reader.get_mut().write_all(b"221 Bye\r\n").await.unwrap();
                    break;
                }
            }
        });

        let stream = tokio::net::TcpStream::connect(("127.0.0.1", ctrl_port))
            .await
            .unwrap();
        let mut client = FtpClient::connect_stream(
            stream,
            FtpConnectOptions {
                host: "127.0.0.1".to_owned(),
                port: ctrl_port,
                username: "ftpuser".to_owned(),
                password: "secret".to_owned(),
                security_mode: FtpSecurityMode::PlainInsecure,
                expected_fingerprint_sha256: None,
                allow_insecure_plain: true,
                timeout: Duration::from_secs(5),
            },
        )
        .await
        .expect("ftp connects");

        assert_eq!(client.pwd().await.unwrap(), "/data");
        let entries = client.list_directory("/data").await.unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "readme.txt");
        assert_eq!(entries[0].size, Some(512));
        client.quit().await;
        server.await.unwrap();
    }
}
