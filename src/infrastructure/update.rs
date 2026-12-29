//! Self-update support backed by GitHub Releases and `self_update`.
use anyhow::{Context, Result};

const REPO_OWNER: &str = "nledford";
const REPO_NAME: &str = "rustfm-scraper";
const BIN_NAME: &str = "rustfm-scraper";
const CHECKSUMS_ASSET: &str = "SHA256SUMS";

/// Path to the executable inside release archives produced by `.github/workflows/release.yml`.
///
/// Release archives use a top-level `rustfm-scraper-<version>-<target>/` directory.
///
/// # Examples
///
/// ```
/// let path = rustfm_scraper::infrastructure::update::archive_bin_path();
/// assert!(path.starts_with("rustfm-scraper-{{ version }}-{{ target }}/"));
/// ```
pub fn archive_bin_path() -> String {
    let bin = if cfg!(windows) {
        "rustfm-scraper.exe"
    } else {
        "rustfm-scraper"
    };
    format!("rustfm-scraper-{{{{ version }}}}-{{{{ target }}}}/{bin}")
}

/// Check GitHub Releases for a newer version without installing it.
pub fn check_for_update() -> Result<Option<String>> {
    let releases = self_update::backends::github::ReleaseList::configure()
        .repo_owner(REPO_OWNER)
        .repo_name(REPO_NAME)
        .filter_target(self_update::get_target())
        .build()
        .context("failed to configure GitHub release check")?
        .fetch()
        .context("failed to fetch GitHub releases")?;
    let Some(latest) = releases.latest() else {
        return Ok(None);
    };
    let current = env!("CARGO_PKG_VERSION");
    if self_update::version::bump_is_greater(current, latest.version())
        .context("failed to compare versions")?
    {
        Ok(Some(latest.version().to_string()))
    } else {
        Ok(None)
    }
}

/// Download and install the latest GitHub release for this target.
pub fn install_update(yes: bool) -> Result<self_update::VersionStatus> {
    let status = self_update::backends::github::Update::configure()
        .repo_owner(REPO_OWNER)
        .repo_name(REPO_NAME)
        .bin_name(BIN_NAME)
        .target(self_update::get_target())
        .current_version(env!("CARGO_PKG_VERSION"))
        .bin_path_in_archive(archive_bin_path())
        .checksum_from_asset(CHECKSUMS_ASSET)
        .show_download_progress(true)
        .show_output(true)
        .no_confirm(yes)
        .build()
        .context("failed to configure self-update")?
        .update()
        .context("self-update failed")?;
    Ok(status)
}

/// Run the `update` subcommand and return a user-facing status message.
pub fn run(check: bool, yes: bool) -> Result<String> {
    let current = env!("CARGO_PKG_VERSION");
    if check {
        return if let Some(latest) = check_for_update()? {
            Ok(format!("Update available: {current} -> {latest}"))
        } else {
            Ok(format!("rustfm-scraper {current} is up to date."))
        };
    }
    let status = install_update(yes)?;
    if status.is_updated() {
        Ok(format!("Updated rustfm-scraper to {}.", status.version()))
    } else {
        Ok(format!("rustfm-scraper {current} is up to date."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use self_update::update::{Release, ReleaseAsset};

    #[test]
    fn archive_path_matches_release_archive_layout() {
        let path = archive_bin_path();
        assert!(path.starts_with("rustfm-scraper-{{ version }}-{{ target }}/"));
        if cfg!(windows) {
            assert!(path.ends_with("rustfm-scraper.exe"));
        } else {
            assert!(path.ends_with("rustfm-scraper"));
        }
    }

    #[test]
    fn release_asset_names_match_updater_target_lookup() {
        for (target, ext) in [
            ("x86_64-unknown-linux-gnu", "tar.gz"),
            ("x86_64-apple-darwin", "tar.gz"),
            ("aarch64-apple-darwin", "tar.gz"),
            ("x86_64-pc-windows-msvc", "zip"),
        ] {
            let asset = ReleaseAsset::new(
                format!("rustfm-scraper-2.0.2-{target}.{ext}"),
                format!("https://example.invalid/{target}.{ext}"),
            );
            let release = Release::builder()
                .version("2.0.2")
                .assets([asset])
                .build()
                .unwrap();
            assert!(
                release.asset_for(target, None).is_some(),
                "missing {target}"
            );
        }
    }
}
