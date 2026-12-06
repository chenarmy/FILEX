use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use filex_contracts::{
    SerialDataBits, SerialFlowControl, SerialParity, SerialPortInfo, SerialStopBits,
};
use thiserror::Error;
use tokio::sync::mpsc;

#[derive(Debug, Error)]
pub enum SerialError {
    #[error("serial port name is invalid")]
    InvalidPort,
    #[error("serial baud rate is unsupported on this platform")]
    UnsupportedBaudRate,
    #[error("failed to open serial port: {0}")]
    OpenFailed(String),
    #[error("serial port I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone)]
pub struct SerialOpenConfig {
    pub port_name: String,
    pub baud_rate: u32,
    pub data_bits: SerialDataBits,
    pub stop_bits: SerialStopBits,
    pub parity: SerialParity,
    pub flow_control: SerialFlowControl,
}

#[derive(Debug, Clone)]
pub enum SerialCommand {
    Write(Vec<u8>),
    Close,
}

#[derive(Debug, Clone)]
pub enum SerialOutputEvent {
    Data(Vec<u8>),
    Closed,
}

pub fn list_serial_ports() -> Vec<SerialPortInfo> {
    #[cfg(windows)]
    {
        list_windows_serial_ports()
    }
    #[cfg(unix)]
    {
        list_unix_serial_ports()
    }
}

pub fn open_serial_session(
    config: SerialOpenConfig,
) -> Result<
    (
        mpsc::Sender<SerialCommand>,
        mpsc::Receiver<SerialOutputEvent>,
    ),
    SerialError,
> {
    let trimmed = config.port_name.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return Err(SerialError::InvalidPort);
    }

    #[cfg(windows)]
    {
        open_windows_serial_session(config)
    }
    #[cfg(unix)]
    {
        open_unix_serial_session(config)
    }
}

#[cfg(windows)]
fn list_windows_serial_ports() -> Vec<SerialPortInfo> {
    use windows_sys::Win32::Storage::FileSystem::QueryDosDeviceW;

    let mut ports = Vec::new();
    let mut buf = vec![0_u16; 65_536];
    let len = unsafe { QueryDosDeviceW(std::ptr::null(), buf.as_mut_ptr(), buf.len() as u32) };
    if len > 0 {
        for slice in buf[..len as usize].split(|&c| c == 0) {
            if slice.is_empty() {
                continue;
            }
            let name = String::from_utf16_lossy(slice);
            if let Some(digits) = name.strip_prefix("COM")
                && !digits.is_empty()
                && digits.bytes().all(|b| b.is_ascii_digit())
            {
                ports.push(SerialPortInfo {
                    port_name: name,
                    description: Some("Windows COM Port".to_owned()),
                });
            }
        }
    }
    ports.sort_by(|a, b| a.port_name.cmp(&b.port_name));
    ports
}

#[cfg(windows)]
fn open_windows_serial_session(
    config: SerialOpenConfig,
) -> Result<
    (
        mpsc::Sender<SerialCommand>,
        mpsc::Receiver<SerialOutputEvent>,
    ),
    SerialError,
> {
    use std::mem::zeroed;
    use windows_sys::Win32::{
        Devices::Communication::{
            COMMTIMEOUTS, DCB, EVENPARITY, GetCommState, NOPARITY, ODDPARITY, ONESTOPBIT,
            SetCommState, SetCommTimeouts, TWOSTOPBITS,
        },
        Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE},
        Storage::FileSystem::{
            CreateFileW, FILE_ATTRIBUTE_NORMAL, OPEN_EXISTING, ReadFile, WriteFile,
        },
    };

    let device_path = if config.port_name.starts_with(r"\\.\") {
        config.port_name.clone()
    } else {
        format!(r"\\.\{}", config.port_name.trim())
    };
    let wide: Vec<u16> = device_path.encode_utf16().chain(Some(0)).collect();
    let handle: HANDLE = unsafe {
        CreateFileW(
            wide.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            0,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(SerialError::OpenFailed(
            std::io::Error::last_os_error().to_string(),
        ));
    }

    let configure_result = (|| -> Result<(), SerialError> {
        let mut dcb: DCB = unsafe { zeroed() };
        dcb.DCBlength = std::mem::size_of::<DCB>() as u32;
        if unsafe { GetCommState(handle, &mut dcb) } == 0 {
            return Err(SerialError::OpenFailed(
                std::io::Error::last_os_error().to_string(),
            ));
        }
        dcb.BaudRate = config.baud_rate;
        dcb.ByteSize = match config.data_bits {
            SerialDataBits::Five => 5,
            SerialDataBits::Six => 6,
            SerialDataBits::Seven => 7,
            SerialDataBits::Eight => 8,
        };
        dcb.StopBits = match config.stop_bits {
            SerialStopBits::One => ONESTOPBIT,
            SerialStopBits::Two => TWOSTOPBITS,
        };
        dcb.Parity = match config.parity {
            SerialParity::None => NOPARITY,
            SerialParity::Odd => ODDPARITY,
            SerialParity::Even => EVENPARITY,
        };
        if unsafe { SetCommState(handle, &dcb) } == 0 {
            return Err(SerialError::OpenFailed(
                std::io::Error::last_os_error().to_string(),
            ));
        }
        let timeouts = COMMTIMEOUTS {
            ReadIntervalTimeout: 20,
            ReadTotalTimeoutMultiplier: 0,
            ReadTotalTimeoutConstant: 50,
            WriteTotalTimeoutMultiplier: 0,
            WriteTotalTimeoutConstant: 500,
        };
        if unsafe { SetCommTimeouts(handle, &timeouts) } == 0 {
            return Err(SerialError::OpenFailed(
                std::io::Error::last_os_error().to_string(),
            ));
        }
        Ok(())
    })();

    if let Err(err) = configure_result {
        unsafe {
            CloseHandle(handle);
        }
        return Err(err);
    }

    struct OwnedHandle(HANDLE);
    unsafe impl Send for OwnedHandle {}
    impl Drop for OwnedHandle {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }

    let owned = OwnedHandle(handle);
    let stop = Arc::new(AtomicBool::new(false));
    let (cmd_tx, mut cmd_rx) = mpsc::channel::<SerialCommand>(128);
    let (out_tx, out_rx) = mpsc::channel::<SerialOutputEvent>(64);

    let stop_flag = stop.clone();
    std::thread::Builder::new()
        .name("filex-serial-io".to_owned())
        .spawn(move || {
            let mut read_buf = [0_u8; 2048];
            while !stop_flag.load(Ordering::Relaxed) {
                while let Ok(cmd) = cmd_rx.try_recv() {
                    match cmd {
                        SerialCommand::Write(bytes) => {
                            let mut written = 0_u32;
                            let ok = unsafe {
                                WriteFile(
                                    owned.0,
                                    bytes.as_ptr(),
                                    bytes.len() as u32,
                                    &mut written,
                                    std::ptr::null_mut(),
                                )
                            };
                            if ok == 0 {
                                stop_flag.store(true, Ordering::Relaxed);
                                break;
                            }
                        }
                        SerialCommand::Close => {
                            stop_flag.store(true, Ordering::Relaxed);
                            break;
                        }
                    }
                }
                if stop_flag.load(Ordering::Relaxed) {
                    break;
                }
                let mut bytes_read = 0_u32;
                let ok = unsafe {
                    ReadFile(
                        owned.0,
                        read_buf.as_mut_ptr(),
                        read_buf.len() as u32,
                        &mut bytes_read,
                        std::ptr::null_mut(),
                    )
                };
                if ok == 0 {
                    break;
                }
                if bytes_read > 0
                    && out_tx
                        .blocking_send(SerialOutputEvent::Data(
                            read_buf[..bytes_read as usize].to_vec(),
                        ))
                        .is_err()
                {
                    break;
                }
            }
            let _ = out_tx.blocking_send(SerialOutputEvent::Closed);
            drop(owned);
        })
        .map_err(|err| SerialError::OpenFailed(err.to_string()))?;

    Ok((cmd_tx, out_rx))
}

#[cfg(unix)]
fn list_unix_serial_ports() -> Vec<SerialPortInfo> {
    let mut ports = Vec::new();
    if let Ok(entries) = std::fs::read_dir("/dev") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_serial = name.starts_with("ttyUSB")
                || name.starts_with("ttyACM")
                || name.starts_with("ttyAMA")
                || name.starts_with("cu.");
            if is_serial {
                ports.push(SerialPortInfo {
                    port_name: format!("/dev/{name}"),
                    description: Some("Serial Device".to_owned()),
                });
            }
        }
    }
    ports.sort_by(|a, b| a.port_name.cmp(&b.port_name));
    ports
}

#[cfg(unix)]
fn map_unix_baud(baud: u32) -> Result<libc::speed_t, SerialError> {
    match baud {
        1200 => Ok(libc::B1200),
        2400 => Ok(libc::B2400),
        4800 => Ok(libc::B4800),
        9600 => Ok(libc::B9600),
        19200 => Ok(libc::B19200),
        38400 => Ok(libc::B38400),
        57600 => Ok(libc::B57600),
        115200 => Ok(libc::B115200),
        230400 => Ok(libc::B230400),
        _ => Err(SerialError::UnsupportedBaudRate),
    }
}

#[cfg(unix)]
fn open_unix_serial_session(
    config: SerialOpenConfig,
) -> Result<
    (
        mpsc::Sender<SerialCommand>,
        mpsc::Receiver<SerialOutputEvent>,
    ),
    SerialError,
> {
    use std::ffi::CString;

    let speed = map_unix_baud(config.baud_rate)?;
    let c_path = CString::new(config.port_name.trim()).map_err(|_| SerialError::InvalidPort)?;
    let fd = unsafe {
        libc::open(
            c_path.as_ptr(),
            libc::O_RDWR | libc::O_NOCTTY | libc::O_NONBLOCK,
        )
    };
    if fd < 0 {
        return Err(SerialError::OpenFailed(
            std::io::Error::last_os_error().to_string(),
        ));
    }

    let configure_result = (|| -> Result<(), SerialError> {
        let mut tio: libc::termios = unsafe { std::mem::zeroed() };
        if unsafe { libc::tcgetattr(fd, &mut tio) } != 0 {
            return Err(SerialError::OpenFailed(
                std::io::Error::last_os_error().to_string(),
            ));
        }
        unsafe {
            libc::cfmakeraw(&mut tio);
            libc::cfsetispeed(&mut tio, speed);
            libc::cfsetospeed(&mut tio, speed);
        }
        tio.c_cflag &= !libc::CSIZE;
        tio.c_cflag |= match config.data_bits {
            SerialDataBits::Five => libc::CS5,
            SerialDataBits::Six => libc::CS6,
            SerialDataBits::Seven => libc::CS7,
            SerialDataBits::Eight => libc::CS8,
        };
        match config.stop_bits {
            SerialStopBits::One => tio.c_cflag &= !libc::CSTOPB,
            SerialStopBits::Two => tio.c_cflag |= libc::CSTOPB,
        }
        match config.parity {
            SerialParity::None => tio.c_cflag &= !(libc::PARENB | libc::PARODD),
            SerialParity::Odd => {
                tio.c_cflag |= libc::PARENB | libc::PARODD;
            }
            SerialParity::Even => {
                tio.c_cflag |= libc::PARENB;
                tio.c_cflag &= !libc::PARODD;
            }
        }
        match config.flow_control {
            SerialFlowControl::None => {
                tio.c_cflag &= !libc::CRTSCTS;
                tio.c_iflag &= !(libc::IXON | libc::IXOFF);
            }
            SerialFlowControl::Hardware => {
                tio.c_cflag |= libc::CRTSCTS;
                tio.c_iflag &= !(libc::IXON | libc::IXOFF);
            }
            SerialFlowControl::Software => {
                tio.c_cflag &= !libc::CRTSCTS;
                tio.c_iflag |= libc::IXON | libc::IXOFF;
            }
        }
        tio.c_cflag |= libc::CREAD | libc::CLOCAL;
        if unsafe { libc::tcsetattr(fd, libc::TCSANOW, &tio) } != 0 {
            return Err(SerialError::OpenFailed(
                std::io::Error::last_os_error().to_string(),
            ));
        }
        Ok(())
    })();

    if let Err(err) = configure_result {
        unsafe {
            libc::close(fd);
        }
        return Err(err);
    }

    struct OwnedFd(libc::c_int);
    impl Drop for OwnedFd {
        fn drop(&mut self) {
            unsafe {
                libc::close(self.0);
            }
        }
    }

    let owned = OwnedFd(fd);
    let stop = Arc::new(AtomicBool::new(false));
    let (cmd_tx, mut cmd_rx) = mpsc::channel::<SerialCommand>(128);
    let (out_tx, out_rx) = mpsc::channel::<SerialOutputEvent>(64);
    let stop_flag = stop.clone();

    std::thread::Builder::new()
        .name("filex-serial-io".to_owned())
        .spawn(move || {
            let mut buf = [0_u8; 2048];
            while !stop_flag.load(Ordering::Relaxed) {
                while let Ok(cmd) = cmd_rx.try_recv() {
                    match cmd {
                        SerialCommand::Write(bytes) => {
                            let written = unsafe {
                                libc::write(
                                    owned.0,
                                    bytes.as_ptr().cast::<libc::c_void>(),
                                    bytes.len(),
                                )
                            };
                            if written < 0 {
                                stop_flag.store(true, Ordering::Relaxed);
                                break;
                            }
                        }
                        SerialCommand::Close => {
                            stop_flag.store(true, Ordering::Relaxed);
                            break;
                        }
                    }
                }
                if stop_flag.load(Ordering::Relaxed) {
                    break;
                }
                let n = unsafe {
                    libc::read(owned.0, buf.as_mut_ptr().cast::<libc::c_void>(), buf.len())
                };
                if n > 0 {
                    if out_tx
                        .blocking_send(SerialOutputEvent::Data(buf[..n as usize].to_vec()))
                        .is_err()
                    {
                        break;
                    }
                } else if n < 0 {
                    let err = std::io::Error::last_os_error();
                    if err.kind() == std::io::ErrorKind::WouldBlock {
                        std::thread::sleep(std::time::Duration::from_millis(20));
                    } else {
                        break;
                    }
                } else {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
            }
            let _ = out_tx.blocking_send(SerialOutputEvent::Closed);
            drop(owned);
        })
        .map_err(|err| SerialError::OpenFailed(err.to_string()))?;

    Ok((cmd_tx, out_rx))
}

#[cfg(test)]
mod tests {
    use filex_contracts::{SerialDataBits, SerialFlowControl, SerialParity, SerialStopBits};

    use super::{SerialOpenConfig, list_serial_ports, open_serial_session};

    #[test]
    fn rejects_empty_serial_port_name() {
        let err = open_serial_session(SerialOpenConfig {
            port_name: "   ".to_owned(),
            baud_rate: 115200,
            data_bits: SerialDataBits::Eight,
            stop_bits: SerialStopBits::One,
            parity: SerialParity::None,
            flow_control: SerialFlowControl::None,
        })
        .expect_err("empty port must fail");
        assert!(err.to_string().contains("invalid"));
    }

    #[test]
    fn lists_serial_ports_without_panicking() {
        let _ports = list_serial_ports();
    }
}
