//! Error type for all format readers.

use std::fmt;
use std::io;

#[derive(Debug)]
pub enum Error {
    /// Underlying I/O failure.
    Io(io::Error),
    /// The reader hit end of file while more data was expected.
    UnexpectedEof { needed: usize, available: usize },
    /// A header/magic field did not match expectations.
    BadHeader { what: &'static str, detail: String },
    /// File size does not match the layout implied by its header.
    SizeMismatch { path: String, expected: u64, actual: u64 },
    /// A format code we do not know how to decode.
    UnsupportedFormat(u32),
    /// Anything else, with context.
    Msg(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "io error: {e}"),
            Error::UnexpectedEof { needed, available } => {
                write!(f, "unexpected EOF: needed {needed} bytes, only {available} available")
            }
            Error::BadHeader { what, detail } => write!(f, "bad {what}: {detail}"),
            Error::SizeMismatch { path, expected, actual } => {
                write!(f, "size mismatch for {path}: header implies {expected} bytes, file has {actual}")
            }
            Error::UnsupportedFormat(v) => write!(f, "unsupported format code 0x{v:08x}"),
            Error::Msg(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;