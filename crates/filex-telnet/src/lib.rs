use thiserror::Error;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    sync::mpsc,
};

const IAC: u8 = 255;
const DONT: u8 = 254;
const DO: u8 = 253;
const WONT: u8 = 252;
const WILL: u8 = 251;
const SB: u8 = 250;
const SE: u8 = 240;

const OPT_ECHO: u8 = 1;
const OPT_SGA: u8 = 3;
const OPT_TTYPE: u8 = 24;
const OPT_NAWS: u8 = 31;

#[derive(Debug, Error)]
pub enum TelnetError {
    #[error("Telnet I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Telnet session closed")]
    Closed,
}

#[derive(Debug, Clone)]
pub enum TelnetCommand {
    Input(Vec<u8>),
    Resize { columns: u16, rows: u16 },
    Close,
}

#[derive(Debug, Clone)]
pub enum TelnetOutputEvent {
    Data(Vec<u8>),
    Closed,
}

pub fn spawn_telnet_session<S>(
    mut stream: S,
    terminal_type: String,
    initial_cols: u16,
    initial_rows: u16,
) -> (
    mpsc::Sender<TelnetCommand>,
    mpsc::Receiver<TelnetOutputEvent>,
)
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (cmd_tx, mut cmd_rx) = mpsc::channel::<TelnetCommand>(128);
    let (out_tx, out_rx) = mpsc::channel::<TelnetOutputEvent>(64);

    tokio::spawn(async move {
        let mut parser = IacParser::new(terminal_type, initial_cols, initial_rows);
        let mut buf = [0_u8; 4096];

        loop {
            tokio::select! {
                cmd = cmd_rx.recv() => {
                    match cmd {
                        Some(TelnetCommand::Input(data)) => {
                            let escaped = escape_iac_bytes(&data);
                            if stream.write_all(&escaped).await.is_err() {
                                break;
                            }
                        }
                        Some(TelnetCommand::Resize { columns, rows }) => {
                            parser.set_size(columns, rows);
                            if parser.naws_enabled {
                                let naws = build_naws_subneg(columns, rows);
                                if stream.write_all(&naws).await.is_err() {
                                    break;
                                }
                            }
                        }
                        Some(TelnetCommand::Close) | None => break,
                    }
                }
                read_res = stream.read(&mut buf) => {
                    match read_res {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            let (clean_data, replies) = parser.feed(&buf[..n]);
                            if !replies.is_empty() && stream.write_all(&replies).await.is_err() {
                                break;
                            }
                            if !clean_data.is_empty()
                                && out_tx.send(TelnetOutputEvent::Data(clean_data)).await.is_err()
                            {
                                break;
                            }
                        }
                    }
                }
            }
        }
        let _ = out_tx.send(TelnetOutputEvent::Closed).await;
    });

    (cmd_tx, out_rx)
}

pub fn escape_iac_bytes(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    for &byte in data {
        out.push(byte);
        if byte == IAC {
            out.push(IAC);
        }
    }
    out
}

fn build_naws_subneg(cols: u16, rows: u16) -> Vec<u8> {
    let mut out = vec![IAC, SB, OPT_NAWS];
    for byte in [
        (cols >> 8) as u8,
        (cols & 0xFF) as u8,
        (rows >> 8) as u8,
        (rows & 0xFF) as u8,
    ] {
        out.push(byte);
        if byte == IAC {
            out.push(IAC);
        }
    }
    out.extend_from_slice(&[IAC, SE]);
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ParserState {
    Data,
    Iac,
    Negotiate(u8),
    Subnegotiation,
    SubnegIac,
}

pub struct IacParser {
    state: ParserState,
    subneg_buf: Vec<u8>,
    terminal_type: String,
    cols: u16,
    rows: u16,
    pub naws_enabled: bool,
}

impl IacParser {
    pub fn new(terminal_type: String, cols: u16, rows: u16) -> Self {
        Self {
            state: ParserState::Data,
            subneg_buf: Vec::new(),
            terminal_type: if terminal_type.trim().is_empty() {
                "xterm-256color".to_owned()
            } else {
                terminal_type
            },
            cols,
            rows,
            naws_enabled: false,
        }
    }

    pub fn set_size(&mut self, cols: u16, rows: u16) {
        self.cols = cols;
        self.rows = rows;
    }

    pub fn feed(&mut self, input: &[u8]) -> (Vec<u8>, Vec<u8>) {
        let mut clean = Vec::with_capacity(input.len());
        let mut replies = Vec::new();
        for &byte in input {
            match self.state {
                ParserState::Data => {
                    if byte == IAC {
                        self.state = ParserState::Iac;
                    } else {
                        clean.push(byte);
                    }
                }
                ParserState::Iac => match byte {
                    IAC => {
                        clean.push(IAC);
                        self.state = ParserState::Data;
                    }
                    DO | DONT | WILL | WONT => {
                        self.state = ParserState::Negotiate(byte);
                    }
                    SB => {
                        self.subneg_buf.clear();
                        self.state = ParserState::Subnegotiation;
                    }
                    _ => {
                        self.state = ParserState::Data;
                    }
                },
                ParserState::Negotiate(cmd) => {
                    match (cmd, byte) {
                        (DO, OPT_NAWS) => {
                            self.naws_enabled = true;
                            replies.extend_from_slice(&[IAC, WILL, OPT_NAWS]);
                            replies.extend_from_slice(&build_naws_subneg(self.cols, self.rows));
                        }
                        (DO, OPT_TTYPE) => {
                            replies.extend_from_slice(&[IAC, WILL, OPT_TTYPE]);
                        }
                        (DO, OPT_SGA) => {
                            replies.extend_from_slice(&[IAC, WILL, OPT_SGA]);
                        }
                        (DO, opt) => {
                            replies.extend_from_slice(&[IAC, WONT, opt]);
                        }
                        (WILL, OPT_ECHO | OPT_SGA) => {
                            replies.extend_from_slice(&[IAC, DO, byte]);
                        }
                        (WILL, opt) => {
                            replies.extend_from_slice(&[IAC, DONT, opt]);
                        }
                        _ => {}
                    }
                    self.state = ParserState::Data;
                }
                ParserState::Subnegotiation => {
                    if byte == IAC {
                        self.state = ParserState::SubnegIac;
                    } else if self.subneg_buf.len() < 256 {
                        self.subneg_buf.push(byte);
                    }
                }
                ParserState::SubnegIac => {
                    if byte == SE {
                        // TTYPE SEND (24, 1) -> reply IS (24, 0) + terminal_type
                        if self.subneg_buf.as_slice() == [OPT_TTYPE, 1] {
                            replies.extend_from_slice(&[IAC, SB, OPT_TTYPE, 0]);
                            replies.extend_from_slice(self.terminal_type.as_bytes());
                            replies.extend_from_slice(&[IAC, SE]);
                        }
                        self.subneg_buf.clear();
                        self.state = ParserState::Data;
                    } else if byte == IAC {
                        if self.subneg_buf.len() < 256 {
                            self.subneg_buf.push(IAC);
                        }
                        self.state = ParserState::Subnegotiation;
                    } else {
                        self.subneg_buf.clear();
                        self.state = ParserState::Data;
                    }
                }
            }
        }
        (clean, replies)
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::{
        DO, IAC, OPT_NAWS, OPT_TTYPE, SB, SE, TelnetCommand, TelnetOutputEvent, WILL,
        spawn_telnet_session,
    };

    #[tokio::test]
    async fn negotiates_naws_ttype_and_relays_terminal_io() {
        let (client, mut server) = tokio::io::duplex(4096);
        let srv = tokio::spawn(async move {
            // Request NAWS & TTYPE and send login prompt
            server
                .write_all(&[IAC, DO, OPT_NAWS, IAC, DO, OPT_TTYPE])
                .await
                .unwrap();
            server
                .write_all(&[IAC, SB, OPT_TTYPE, 1, IAC, SE])
                .await
                .unwrap();
            server.write_all(b"router> ").await.unwrap();

            let mut reply = [0_u8; 64];
            let n = server.read(&mut reply).await.unwrap();
            assert!(reply[..n].windows(3).any(|w| w == [IAC, WILL, OPT_NAWS]));
            assert!(reply[..n].windows(3).any(|w| w == [IAC, WILL, OPT_TTYPE]));

            // Also read the follow-up NAWS resize subnegotiation
            let mut resize_buf = [0_u8; 32];
            let rn = server.read(&mut resize_buf).await.unwrap();
            assert!(rn >= 9);
            assert!(
                resize_buf[..rn]
                    .windows(3)
                    .any(|w| w == [IAC, SB, OPT_NAWS])
            );
        });

        let (tx, mut rx) = spawn_telnet_session(client, "xterm-256color".to_owned(), 120, 32);
        let event = rx.recv().await.expect("prompt arrives");
        match event {
            TelnetOutputEvent::Data(bytes) => assert_eq!(bytes, b"router> "),
            TelnetOutputEvent::Closed => panic!("unexpected close"),
        }
        tx.send(TelnetCommand::Resize {
            columns: 100,
            rows: 40,
        })
        .await
        .unwrap();
        let _ = tx.send(TelnetCommand::Close).await;
        srv.await.unwrap();
    }
}
