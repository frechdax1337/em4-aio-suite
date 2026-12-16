//! The only code that talks to the network.

use std::io::{self, Read};
use std::time::Duration;

use ureq::Agent;
use ureq::tls::{TlsConfig, TlsProvider};

use crate::error::Error;

const API_TIMEOUT: Duration = Duration::from_secs(30);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);
/// A release list or checksum file larger than this is not what we expect.
const MAX_TEXT_BYTES: u64 = 2 * 1024 * 1024;

pub struct Client {
    agent: Agent,
}

fn network(err: ureq::Error) -> Error {
    match err {
        ureq::Error::StatusCode(403 | 429) => Error::RateLimited,
        ureq::Error::StatusCode(code) => Error::Status(code),
        other => Error::Network(other.to_string()),
    }
}

impl Client {
    /// `https_only` is switched off by tests that talk to a local server.
    pub fn new(user_agent: &str, https_only: bool, timeout: Duration) -> Self {
        let tls = TlsConfig::builder()
            .provider(TlsProvider::NativeTls)
            .build();
        let agent: Agent = Agent::config_builder()
            .tls_config(tls)
            .user_agent(user_agent)
            .https_only(https_only)
            .max_redirects(5)
            .timeout_global(Some(timeout))
            .build()
            .into();
        Client { agent }
    }

    pub fn for_api(user_agent: &str, https_only: bool) -> Self {
        Self::new(user_agent, https_only, API_TIMEOUT)
    }

    pub fn for_download(user_agent: &str, https_only: bool) -> Self {
        Self::new(user_agent, https_only, DOWNLOAD_TIMEOUT)
    }

    /// A small text document (release list, checksum file).
    pub fn get_text(&self, url: &str) -> Result<String, Error> {
        let mut response = self
            .agent
            .get(url)
            .header("Accept", "application/vnd.github+json, text/plain, */*")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .call()
            .map_err(network)?;
        response
            .body_mut()
            .with_config()
            .limit(MAX_TEXT_BYTES)
            .read_to_string()
            .map_err(network)
    }

    /// Streams `url` into `sink`, refusing more than `limit` bytes.
    ///
    /// `progress` receives the bytes received so far and the announced total (0 if unknown).
    /// Returns the number of bytes written.
    pub fn download(
        &self,
        url: &str,
        limit: u64,
        sink: &mut impl io::Write,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<u64, Error> {
        let response = self
            .agent
            .get(url)
            .header("Accept", "application/octet-stream")
            .call()
            .map_err(network)?;
        let total = response.body().content_length().unwrap_or(0);
        if total > limit {
            return Err(Error::BadSize { limit });
        }
        let mut body = response;
        let mut reader = body.body_mut().with_config().limit(limit).reader();
        let mut buffer = [0u8; 32 * 1024];
        let mut received = 0u64;
        loop {
            let read = reader
                .read(&mut buffer)
                .map_err(|e| Error::Network(e.to_string()))?;
            if read == 0 {
                break;
            }
            sink.write_all(&buffer[..read])
                .map_err(|e| Error::Network(format!("cannot write the download: {e}")))?;
            received += read as u64;
            progress(received, total);
        }
        Ok(received)
    }
}
