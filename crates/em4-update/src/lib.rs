//! Update check and download for the EM4 AIO Suite.
//!
//! The feed is GitHub's release list of the project. A release is only offered when it is
//! newer (by semantic version) than the running program. An installer is only handed out
//! after its SHA-256 matches the checksum file published in the same release.
//!
//! Trust model, plainly: this protects against corrupted or truncated downloads and against
//! URLs that point somewhere else. It does not protect against someone who can publish
//! releases in the project's GitHub repository, because the checksum comes from the same place.

mod error;
mod http;
mod release;
mod sums;

use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};

pub use error::Error;
pub use release::{Asset, Update, parse_tag};
pub use semver::Version;
pub use sums::{find_hash, sha256_file};

/// Largest installer we are willing to download.
const MAX_INSTALLER_BYTES: u64 = 128 * 1024 * 1024;
/// Largest checksum file we are willing to read.
const MAX_SUMS_BYTES: usize = 64 * 1024;

/// Where updates come from.
#[derive(Debug, Clone)]
pub struct Source {
    /// `https://api.github.com/repos/<owner>/<repo>`.
    api_base: String,
    /// Asset URLs must start with this (`https://github.com/<owner>/<repo>/releases/download/`).
    download_prefix: String,
    https_only: bool,
}

impl Source {
    /// The GitHub repository `owner/repo`.
    pub fn github(repository: &str) -> Self {
        Source {
            api_base: format!("https://api.github.com/repos/{repository}"),
            download_prefix: format!("https://github.com/{repository}/releases/download/"),
            https_only: true,
        }
    }

    /// A plain-HTTP feed served from `base`; for tests with a local server only.
    #[doc(hidden)]
    pub fn local_test_server(base: &str) -> Self {
        Source {
            api_base: format!("{base}/repos/o/r"),
            download_prefix: format!("{base}/download/"),
            https_only: false,
        }
    }
}

/// Checks for and downloads updates for a program running as `current`.
#[derive(Debug, Clone)]
pub struct Updater {
    source: Source,
    current: Version,
    include_prereleases: bool,
    user_agent: String,
}

impl Updater {
    /// Pre-releases are offered when the running version is itself a pre-release;
    /// stable versions only ever see stable releases.
    pub fn new(source: Source, current: Version) -> Self {
        let include_prereleases = !current.pre.is_empty();
        Updater {
            user_agent: format!("em4-aio-suite/{current}"),
            source,
            current,
            include_prereleases,
        }
    }

    /// Also offer pre-releases, whatever the running version is.
    pub fn with_prereleases(mut self, include: bool) -> Self {
        self.include_prereleases = include;
        self
    }

    pub fn current(&self) -> &Version {
        &self.current
    }

    /// The newest release above the running version, if there is one.
    pub fn check(&self) -> Result<Option<Update>, Error> {
        let client = http::Client::for_api(&self.user_agent, self.source.https_only);
        let url = format!("{}/releases?per_page=30", self.source.api_base);
        let json = client.get_text(&url)?;
        release::newest_update(&json, &self.current, self.include_prereleases)
    }

    /// Downloads the installer of `update` into `dir` and verifies its SHA-256.
    ///
    /// The file only gets its final name after the check passed; a failed download leaves
    /// nothing behind. `progress` receives (bytes so far, announced total or 0).
    pub fn download_installer(
        &self,
        update: &Update,
        dir: &Path,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<PathBuf, Error> {
        let installer = update.installer.as_ref().ok_or(Error::NoInstaller)?;
        let sums = update.checksums.as_ref().ok_or(Error::NoChecksum)?;
        for asset in [installer, sums] {
            self.check_url(&asset.url)?;
        }
        check_file_name(&installer.name)?;

        let client = http::Client::for_download(&self.user_agent, self.source.https_only);
        let listing = client.get_text(&sums.url)?;
        if listing.len() > MAX_SUMS_BYTES {
            return Err(Error::NoChecksum);
        }
        let expected = find_hash(&listing, &installer.name).ok_or(Error::NoChecksum)?;

        fs::create_dir_all(dir).map_err(|e| Error::io(dir, e))?;
        let part = dir.join(format!("{}.part", installer.name));
        let result = self.fetch_and_verify(&client, installer, &part, &expected, progress);
        if result.is_err() {
            let _ = fs::remove_file(&part);
        }
        result?;

        let target = dir.join(&installer.name);
        fs::rename(&part, &target).map_err(|e| Error::io(&target, e))?;
        Ok(target)
    }

    fn fetch_and_verify(
        &self,
        client: &http::Client,
        installer: &Asset,
        part: &Path,
        expected: &str,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<(), Error> {
        let limit = match installer.size {
            0 => MAX_INSTALLER_BYTES,
            announced => announced.min(MAX_INSTALLER_BYTES),
        };
        let file = File::create(part).map_err(|e| Error::io(part, e))?;
        let mut writer = BufWriter::new(file);
        let written = client.download(&installer.url, limit, &mut writer, progress)?;
        std::io::Write::flush(&mut writer).map_err(|e| Error::io(part, e))?;
        drop(writer);
        if installer.size != 0 && written != installer.size {
            return Err(Error::BadSize { limit });
        }
        let actual = sha256_file(part).map_err(|e| Error::io(part, e))?;
        if actual != expected {
            return Err(Error::ChecksumMismatch {
                expected: expected.to_owned(),
                actual,
            });
        }
        Ok(())
    }

    fn check_url(&self, url: &str) -> Result<(), Error> {
        if url.starts_with(&self.source.download_prefix) {
            Ok(())
        } else {
            Err(Error::UntrustedUrl(url.to_owned()))
        }
    }
}

/// An asset name becomes a file name, so it must not be able to leave the target folder.
fn check_file_name(name: &str) -> Result<(), Error> {
    let plain =
        !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\', ':', '\0']);
    if plain {
        Ok(())
    } else {
        Err(Error::UntrustedUrl(name.to_owned()))
    }
}

#[cfg(test)]
mod tests;
