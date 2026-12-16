//! Reading GitHub's release list and choosing the release to offer.

use semver::Version;
use serde::Deserialize;

use crate::error::Error;

/// Longest release-note excerpt kept for display.
const MAX_NOTES_CHARS: usize = 1500;

#[derive(Debug, Deserialize)]
struct RawRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<RawAsset>,
}

#[derive(Debug, Deserialize)]
struct RawAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

/// A downloadable release file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    /// Size announced by GitHub; 0 when unknown.
    pub size: u64,
}

/// A release that is newer than the running version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    pub version: Version,
    pub tag: String,
    pub prerelease: bool,
    /// The release page, for the "open in browser" fallback.
    pub page_url: String,
    /// Start of the release notes (may be empty).
    pub notes: String,
    pub installer: Option<Asset>,
    pub checksums: Option<Asset>,
}

/// `v1.2.3` or `1.2.3` as a version; anything else is not one of our releases.
pub fn parse_tag(tag: &str) -> Option<Version> {
    Version::parse(tag.strip_prefix('v').unwrap_or(tag)).ok()
}

/// Is `name` the installer asset (`…-setup.exe`)?
fn is_installer(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with("-setup.exe")
}

/// Is `name` the checksum list (`SHA256SUMS` or `SHA256SUMS.txt`)?
fn is_checksums(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name == "sha256sums" || name == "sha256sums.txt"
}

fn excerpt(body: Option<String>) -> String {
    let body = body.unwrap_or_default();
    let body = body.trim();
    match body.char_indices().nth(MAX_NOTES_CHARS) {
        Some((end, _)) => format!("{}…", body[..end].trim_end()),
        None => body.to_owned(),
    }
}

fn first_asset(assets: &[RawAsset], wanted: fn(&str) -> bool) -> Option<Asset> {
    assets.iter().find(|a| wanted(&a.name)).map(|a| Asset {
        name: a.name.clone(),
        url: a.browser_download_url.clone(),
        size: a.size,
    })
}

/// The newest release above `current` from GitHub's `/releases` JSON.
///
/// Drafts and tags that are not versions are skipped; pre-releases only count when
/// `include_prereleases` is set. `Ok(None)` means there is nothing newer.
pub fn newest_update(
    json: &str,
    current: &Version,
    include_prereleases: bool,
) -> Result<Option<Update>, Error> {
    let releases: Vec<RawRelease> =
        serde_json::from_str(json).map_err(|e| Error::Parse(e.to_string()))?;
    let best = releases
        .into_iter()
        .filter(|r| !r.draft)
        .filter_map(|r| parse_tag(&r.tag_name).map(|v| (v, r)))
        .filter(|(v, r)| include_prereleases || !(r.prerelease || !v.pre.is_empty()))
        .filter(|(v, _)| v > current)
        .max_by(|(a, _), (b, _)| a.cmp(b));
    Ok(best.map(|(version, raw)| Update {
        prerelease: raw.prerelease || !version.pre.is_empty(),
        installer: first_asset(&raw.assets, is_installer),
        checksums: first_asset(&raw.assets, is_checksums),
        notes: excerpt(raw.body),
        page_url: raw.html_url,
        tag: raw.tag_name,
        version,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, pre: bool, draft: bool, with_assets: bool) -> String {
        let assets = if with_assets {
            format!(
                r#"[{{"name":"em4-aio-suite-{tag}-setup.exe","browser_download_url":"https://github.com/o/r/releases/download/{tag}/em4-aio-suite-{tag}-setup.exe","size":1234}},
                   {{"name":"SHA256SUMS.txt","browser_download_url":"https://github.com/o/r/releases/download/{tag}/SHA256SUMS.txt","size":200}},
                   {{"name":"em4-aio-suite-{tag}-windows.zip","browser_download_url":"https://github.com/o/r/releases/download/{tag}/x.zip","size":5}}]"#
            )
        } else {
            "[]".to_owned()
        };
        format!(
            r#"{{"tag_name":"{tag}","draft":{draft},"prerelease":{pre},"html_url":"https://github.com/o/r/releases/tag/{tag}","body":"notes for {tag}","assets":{assets}}}"#
        )
    }

    fn list(items: &[String]) -> String {
        format!("[{}]", items.join(","))
    }

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn picks_the_highest_version_not_the_first_listed() {
        let json = list(&[
            release("v0.3.0", false, false, true),
            release("v0.5.0", false, false, true),
            release("v0.4.0", false, false, true),
        ]);
        let update = newest_update(&json, &v("0.2.0"), false).unwrap().unwrap();
        assert_eq!(update.version, v("0.5.0"));
        assert_eq!(update.tag, "v0.5.0");
        assert_eq!(update.notes, "notes for v0.5.0");
        assert_eq!(
            update.installer.unwrap().name,
            "em4-aio-suite-v0.5.0-setup.exe"
        );
        assert_eq!(update.checksums.unwrap().name, "SHA256SUMS.txt");
    }

    #[test]
    fn nothing_newer_means_none() {
        let json = list(&[release("v0.2.0", false, false, true)]);
        assert_eq!(newest_update(&json, &v("0.2.0"), true).unwrap(), None);
        assert_eq!(newest_update(&json, &v("0.9.0"), true).unwrap(), None);
        assert_eq!(newest_update("[]", &v("0.1.0"), true).unwrap(), None);
    }

    #[test]
    fn prereleases_only_count_on_request() {
        let json = list(&[release("v0.3.0-beta.1", true, false, true)]);
        assert_eq!(newest_update(&json, &v("0.2.0"), false).unwrap(), None);
        let update = newest_update(&json, &v("0.2.0"), true).unwrap().unwrap();
        assert!(update.prerelease);
        assert_eq!(update.version, v("0.3.0-beta.1"));
    }

    #[test]
    fn a_prerelease_tag_counts_even_if_github_forgot_the_flag() {
        let json = list(&[release("v0.3.0-rc.1", false, false, true)]);
        assert_eq!(newest_update(&json, &v("0.2.0"), false).unwrap(), None);
    }

    #[test]
    fn semver_orders_prereleases_below_the_release() {
        let json = list(&[release("v0.2.0", false, false, true)]);
        let update = newest_update(&json, &v("0.2.0-beta.2"), false).unwrap();
        assert_eq!(update.unwrap().version, v("0.2.0"));

        let json = list(&[
            release("v0.2.0-beta.10", true, false, true),
            release("v0.2.0-beta.2", true, false, true),
        ]);
        let update = newest_update(&json, &v("0.1.0"), true).unwrap().unwrap();
        assert_eq!(update.version, v("0.2.0-beta.10"));
    }

    #[test]
    fn drafts_and_odd_tags_are_ignored() {
        let json = list(&[
            release("v9.9.9", false, true, true),
            release("nightly", false, false, true),
            release("v0.3.0", false, false, true),
        ]);
        let update = newest_update(&json, &v("0.2.0"), true).unwrap().unwrap();
        assert_eq!(update.version, v("0.3.0"));
    }

    #[test]
    fn a_release_without_installer_is_still_reported() {
        let json = list(&[release("v0.3.0", false, false, false)]);
        let update = newest_update(&json, &v("0.2.0"), false).unwrap().unwrap();
        assert!(update.installer.is_none() && update.checksums.is_none());
        assert_eq!(
            update.page_url,
            "https://github.com/o/r/releases/tag/v0.3.0"
        );
    }

    #[test]
    fn long_notes_are_cut() {
        let long = "x".repeat(5000);
        let json = format!(r#"[{{"tag_name":"v1.0.0","body":"{long}","assets":[]}}]"#);
        let update = newest_update(&json, &v("0.2.0"), false).unwrap().unwrap();
        assert_eq!(update.notes.chars().count(), MAX_NOTES_CHARS + 1);
        assert!(update.notes.ends_with('…'));
    }

    #[test]
    fn garbage_is_a_parse_error() {
        assert!(matches!(
            newest_update("<html>", &v("0.1.0"), false),
            Err(Error::Parse(_))
        ));
        assert!(matches!(
            newest_update(r#"{"message":"rate limited"}"#, &v("0.1.0"), false),
            Err(Error::Parse(_))
        ));
    }

    #[test]
    fn tags_parse_with_or_without_v() {
        assert_eq!(parse_tag("v1.2.3"), Some(v("1.2.3")));
        assert_eq!(parse_tag("1.2.3-beta.1"), Some(v("1.2.3-beta.1")));
        assert_eq!(parse_tag("release-1"), None);
    }
}
