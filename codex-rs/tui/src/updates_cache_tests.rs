use super::*;
use crate::legacy_core::config::ConfigBuilder;
use pretty_assertions::assert_eq;
use tempfile::tempdir;

#[tokio::test]
async fn dismiss_version_creates_cache_file_when_missing() {
    let codex_home = tempdir().expect("temp codex home");
    let config = ConfigBuilder::default()
        .codex_home(codex_home.path().to_path_buf())
        .build()
        .await
        .expect("load config");
    let version_file = version_filepath(&config);

    dismiss_version(&config, "999.0.0")
        .await
        .expect("dismiss version");

    let info = read_version_info(&version_file).expect("read version info");
    assert_eq!(info.last_checked_at, DateTime::<Utc>::UNIX_EPOCH);
    assert_eq!(
        (
            info.latest_version.as_str(),
            info.dismissed_version.as_deref()
        ),
        ("999.0.0", Some("999.0.0"))
    );
}

#[test]
fn mikodex_same_version_rebuild_is_offered_after_dismissing_previous_asset() {
    let installed = "a".repeat(64);
    let rebuilt = "b".repeat(64);
    let dismissed = "0.174.0 (rolling aaaaaaaaaaaa)";
    let mut cache = VersionInfo {
        latest_version: dismissed.to_string(),
        latest_asset_sha256: Some(installed.clone()),
        last_checked_at: chrono::Utc::now(),
        dismissed_version: Some(dismissed.to_string()),
    };
    let matches_receipt = |digest: &str| digest == installed;
    assert!(!cache.has_uninstalled_rolling_asset(matches_receipt));
    assert!(cache.popup_was_dismissed(&cache.latest_version));

    cache.latest_version = "0.174.0 (rolling bbbbbbbbbbbb)".to_string();
    cache.latest_asset_sha256 = Some(rebuilt);
    assert!(cache.has_uninstalled_rolling_asset(matches_receipt));
    assert!(!cache.popup_was_dismissed(&cache.latest_version));

    cache.latest_asset_sha256 = None;
    assert!(!cache.has_uninstalled_rolling_asset(|_| panic!("no digest to compare")));
}
