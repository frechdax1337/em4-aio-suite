//! Everything that can go wrong while checking for or downloading an update.

use std::fmt;
use std::io;
use std::path::PathBuf;

#[derive(Debug)]
pub enum Error {
    /// Network, TLS or protocol failure.
    Network(String),
    /// The server answered with an unexpected HTTP status.
    Status(u16),
    /// GitHub's anonymous request limit is used up; try again later.
    RateLimited,
    /// The release list is not the JSON we expect.
    Parse(String),
    /// A download URL does not point into the project's release downloads.
    UntrustedUrl(String),
    /// The newest release has no installer to download.
    NoInstaller,
    /// The release has no checksum file, or it does not list the installer.
    NoChecksum,
    /// The downloaded file does not match the published SHA-256.
    ChecksumMismatch {
        expected: String,
        actual: String,
    },
    /// The download is larger than allowed or than the release promised.
    BadSize {
        limit: u64,
    },
    Io {
        path: PathBuf,
        source: io::Error,
    },
}

impl Error {
    pub(crate) fn io(path: impl Into<PathBuf>, source: io::Error) -> Self {
        Error::Io {
            path: path.into(),
            source,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Network(message) => write!(f, "network error: {message}"),
            Error::Status(code) => write!(f, "unexpected HTTP status {code}"),
            Error::RateLimited => f.write_str("GitHub request limit reached, try again later"),
            Error::Parse(message) => write!(f, "unreadable release list: {message}"),
            Error::UntrustedUrl(url) => write!(f, "refusing download from {url}"),
            Error::NoInstaller => f.write_str("the release contains no installer"),
            Error::NoChecksum => f.write_str("the release has no checksum for the installer"),
            Error::ChecksumMismatch { expected, actual } => {
                write!(f, "checksum mismatch (expected {expected}, got {actual})")
            }
            Error::BadSize { limit } => {
                write!(f, "download size is not as announced (limit {limit} bytes)")
            }
            Error::Io { path, source } => write!(f, "{}: {source}", path.display()),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}
