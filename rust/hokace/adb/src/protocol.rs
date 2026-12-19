//! ADB wire protocol framing (`AdbProtocol` and `AdbMessage`).
//!
//! Follows AOSP's `adb/protocol.txt`: a 24-byte little-endian header followed by `length` payload
//! bytes.

use std::borrow::Cow;
use std::fmt;
use std::io;
use thiserror::Error;

/// ADB `CNXN` command (`"CNXN"` in little-endian).
pub const A_CNXN: u32 = 0x4e58_4e43;
/// ADB `AUTH` command (`"AUTH"` in little-endian).
pub const A_AUTH: u32 = 0x4854_5541;
/// ADB `OPEN` command (`"OPEN"` in little-endian).
pub const A_OPEN: u32 = 0x4e45_504f;
/// ADB `OKAY` command (`"OKAY"` in little-endian).
pub const A_OKAY: u32 = 0x5941_4b4f;
/// ADB `CLSE` command (`"CLSE"` in little-endian).
pub const A_CLSE: u32 = 0x4553_4c43;
/// ADB `WRTE` command (`"WRTE"` in little-endian).
pub const A_WRTE: u32 = 0x4554_5257;
/// ADB `STLS` command (`"STLS"` in little-endian).
pub const A_STLS: u32 = 0x534c_5453;

/// ADB protocol version advertised in `CNXN`.
pub const A_VERSION: u32 = 0x0100_0000;
/// Maximum ADB payload size advertised in `CNXN`.
pub const A_MAXDATA: u32 = 4096;
/// ADB `STLS` TLS upgrade version.
pub const A_STLS_VERSION: u32 = 0x0100_0000;

/// Legacy `AUTH` subtype carrying a 20-byte random token from `adbd`.
pub const ADB_AUTH_TOKEN: u32 = 1;
/// Legacy `AUTH` subtype carrying an RSASSA-PKCS1-v1_5 SHA-1 signature.
pub const ADB_AUTH_SIGNATURE: u32 = 2;
/// Legacy `AUTH` subtype carrying an AOSP-encoded RSA public key.
pub const ADB_AUTH_RSAPUBLICKEY: u32 = 3;

/// Fixed size of an ADB wire header in bytes.
pub const HEADER_LENGTH: usize = 24;

/// Maximum ADB payload accepted by this client (1 MiB).
pub const MAX_PAYLOAD: usize = 1024 * 1024;

/// Errors returned when encoding or decoding ADB wire messages.
#[must_use]
#[derive(Debug, Error)]
pub enum ProtocolError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("bad ADB message magic for {command}")]
    BadMagic { command: String },
    #[error("bad ADB payload size: {0}")]
    BadPayloadSize(u32),
    #[error("bad ADB payload checksum for {command}")]
    BadChecksum { command: String },
}

/// One ADB wire message (24-byte header + payload).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdbMessage {
    /// 4-byte little-endian ADB command tag (for example [`A_CNXN`]).
    pub command: u32,
    /// First command-specific 32-bit argument.
    pub arg0: u32,
    /// Second command-specific 32-bit argument.
    pub arg1: u32,
    /// Message payload bytes.
    pub data: Vec<u8>,
}

impl AdbMessage {
    /// Creates a message with raw payload bytes.
    #[must_use]
    pub fn new(command: u32, arg0: u32, arg1: u32, data: impl Into<Vec<u8>>) -> Self {
        Self {
            command,
            arg0,
            arg1,
            data: data.into(),
        }
    }

    /// Creates a message whose payload is `text` followed by a NUL byte.
    #[must_use]
    pub fn new_with_cstring(command: u32, arg0: u32, arg1: u32, text: &str) -> Self {
        let mut data = Vec::with_capacity(text.len() + 1);
        data.extend_from_slice(text.as_bytes());
        data.push(0);
        Self {
            command,
            arg0,
            arg1,
            data,
        }
    }

    /// Computes the unsigned-byte sum checksum used by legacy ADB headers.
    #[must_use]
    pub fn checksum(data: &[u8]) -> u32 {
        data.iter()
            .fold(0u32, |acc, &byte| acc.wrapping_add(u32::from(byte)))
    }

    /// Returns a human-readable command name.
    #[must_use]
    pub fn command_name(command: u32) -> Cow<'static, str> {
        match command {
            A_CNXN => Cow::Borrowed("CNXN"),
            A_AUTH => Cow::Borrowed("AUTH"),
            A_OPEN => Cow::Borrowed("OPEN"),
            A_OKAY => Cow::Borrowed("OKAY"),
            A_CLSE => Cow::Borrowed("CLSE"),
            A_WRTE => Cow::Borrowed("WRTE"),
            A_STLS => Cow::Borrowed("STLS"),
            other => Cow::Owned(format!("0x{other:08x}")),
        }
    }

    /// Serializes the 24-byte little-endian header and payload.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(HEADER_LENGTH + self.data.len());
        out.extend_from_slice(&self.command.to_le_bytes());
        out.extend_from_slice(&self.arg0.to_le_bytes());
        out.extend_from_slice(&self.arg1.to_le_bytes());
        out.extend_from_slice(&(self.data.len() as u32).to_le_bytes());
        out.extend_from_slice(&Self::checksum(&self.data).to_le_bytes());
        out.extend_from_slice(&(!self.command).to_le_bytes());
        out.extend_from_slice(&self.data);
        out
    }

    /// Writes the serialized message and flushes `writer`.
    pub fn write_to(&self, writer: &mut impl io::Write) -> Result<(), ProtocolError> {
        writer.write_all(&self.to_bytes())?;
        writer.flush()?;
        Ok(())
    }

    /// Returns the payload size declared by a complete 24-byte ADB header, validating magic and size.
    pub fn header_payload_length(header: &[u8]) -> Result<usize, ProtocolError> {
        let header: [u8; HEADER_LENGTH] = header.try_into().map_err(|_| {
            ProtocolError::Io(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "short ADB message header",
            ))
        })?;
        let (_, _, _, length, _) = parse_header(&header)?;
        Ok(length as usize)
    }

    /// Reads one ADB message from `reader`, validating magic, payload size, and optional checksum.
    pub fn read_from(reader: &mut impl io::Read) -> Result<Self, ProtocolError> {
        let mut header = [0u8; HEADER_LENGTH];
        reader.read_exact(&mut header)?;

        let (command, arg0, arg1, length, payload_checksum) = parse_header(&header)?;

        let mut data = vec![0u8; length as usize];
        reader.read_exact(&mut data)?;

        // adbd stopped filling the checksum in version 0x01000001; zero means none.
        if payload_checksum != 0 && payload_checksum != Self::checksum(&data) {
            return Err(ProtocolError::BadChecksum {
                command: Self::command_name(command).into_owned(),
            });
        }

        Ok(Self {
            command,
            arg0,
            arg1,
            data,
        })
    }
}

fn parse_header(header: &[u8; HEADER_LENGTH]) -> Result<(u32, u32, u32, u32, u32), ProtocolError> {
    let command = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    let arg0 = u32::from_le_bytes([header[4], header[5], header[6], header[7]]);
    let arg1 = u32::from_le_bytes([header[8], header[9], header[10], header[11]]);
    let length = u32::from_le_bytes([header[12], header[13], header[14], header[15]]);
    let payload_checksum = u32::from_le_bytes([header[16], header[17], header[18], header[19]]);
    let magic = u32::from_le_bytes([header[20], header[21], header[22], header[23]]);

    if magic != !command {
        return Err(ProtocolError::BadMagic {
            command: AdbMessage::command_name(command).into_owned(),
        });
    }
    if (length as usize) > MAX_PAYLOAD {
        return Err(ProtocolError::BadPayloadSize(length));
    }
    Ok((command, arg0, arg1, length, payload_checksum))
}

impl fmt::Display for AdbMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}({}, {}, {} bytes)",
            Self::command_name(self.command),
            self.arg0,
            self.arg1,
            self.data.len()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn round_trip_and_rejects_bad_magic() {
        let msg = AdbMessage::new_with_cstring(A_OPEN, 1, 0, "shell:id");
        let mut bytes = msg.to_bytes();
        assert_eq!(bytes.len(), HEADER_LENGTH + "shell:id".len() + 1);

        let back = AdbMessage::read_from(&mut Cursor::new(&bytes)).expect("valid message");
        assert_eq!(back.command, A_OPEN);
        assert_eq!(back.data, b"shell:id\0");
        assert_eq!(AdbMessage::checksum(&back.data), 799);

        // Corrupt magic word.
        bytes[20] = 0;
        let err = AdbMessage::read_from(&mut Cursor::new(&bytes)).unwrap_err();
        assert!(matches!(err, ProtocolError::BadMagic { .. }));
    }

    #[test]
    fn accepts_zero_checksum_and_rejects_bad_checksum() {
        let msg = AdbMessage::new(A_WRTE, 1, 2, b"hello");
        let mut bytes = msg.to_bytes();
        // Zero out checksum bytes [16..20].
        bytes[16..20].fill(0);
        let back = AdbMessage::read_from(&mut Cursor::new(&bytes)).expect("zero checksum allowed");
        assert_eq!(back.data, b"hello");

        // Non-zero wrong checksum.
        bytes[16] = 1;
        let err = AdbMessage::read_from(&mut Cursor::new(&bytes)).unwrap_err();
        assert!(matches!(err, ProtocolError::BadChecksum { .. }));
    }
}
