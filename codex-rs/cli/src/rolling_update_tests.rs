use super::*;

#[test]
fn mikodex_receipt_requires_matching_asset_digest_and_version() -> anyhow::Result<()> {
    let install = tempfile::tempdir()?;
    let digest = "a".repeat(64);
    write_receipt(install.path(), ROLLING_TAG, &digest, "0.172.0")?;

    assert!(receipt_matches(install.path(), &digest, "0.172.0"));
    assert!(!receipt_matches(install.path(), &"b".repeat(64), "0.172.0"));
    assert!(!receipt_matches(install.path(), &digest, "0.171.0"));
    write_receipt(install.path(), "another-release", &digest, "0.172.0")?;
    assert!(!receipt_matches(install.path(), &digest, "0.172.0"));
    Ok(())
}

#[test]
fn mikodex_file_tree_comparison_detects_same_version_binary_changes() -> anyhow::Result<()> {
    let temp = tempfile::tempdir()?;
    let installed = temp.path().join("installed");
    let staged = temp.path().join("staged");
    std::fs::create_dir_all(installed.join("bin"))?;
    std::fs::create_dir_all(staged.join("bin"))?;
    std::fs::write(
        installed.join("codex-package.json"),
        br#"{"version":"0.172.0"}"#,
    )?;
    std::fs::write(
        staged.join("codex-package.json"),
        br#"{"version":"0.172.0"}"#,
    )?;
    std::fs::write(installed.join("bin/mikodex.exe"), b"binary-v1")?;
    std::fs::write(staged.join("bin/mikodex.exe"), b"binary-v1")?;
    write_receipt(installed.as_path(), ROLLING_TAG, &"a".repeat(64), "0.172.0")?;

    assert!(package_trees_match(&installed, &staged)?);
    write_receipt(staged.as_path(), ROLLING_TAG, &"b".repeat(64), "0.172.0")?;
    assert!(
        package_trees_match(&installed, &staged)?,
        "receipts are excluded from package-tree identity"
    );
    std::fs::write(staged.join("bin/extra.exe"), b"extra")?;
    assert!(
        !package_trees_match(&installed, &staged)?,
        "added package files must be detected"
    );
    std::fs::remove_file(staged.join("bin/extra.exe"))?;
    std::fs::write(staged.join("bin/mikodex.exe"), b"binary-v2")?;
    assert!(!package_trees_match(&installed, &staged)?);
    Ok(())
}
#[test]
fn mikodex_archive_validation_rejects_paths_outside_the_package_root() -> anyhow::Result<()> {
    use std::io::Write;
    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    let temp = tempfile::tempdir()?;
    let archive_path = temp.path().join("unsafe.zip");
    let archive_file = std::fs::File::create(&archive_path)?;
    let mut archive = ZipWriter::new(archive_file);
    archive.start_file("../escape.exe", SimpleFileOptions::default())?;
    archive.write_all(b"outside package")?;
    archive.finish()?;

    let stage = temp.path().join("stage");
    let error = extract_and_validate(&archive_path, &stage).unwrap_err();
    assert!(error.to_string().contains("unsafe file path"));
    assert!(!temp.path().join("escape.exe").exists());
    Ok(())
}

#[cfg(windows)]
#[test]
fn mikodex_windows_swap_installs_staged_package_and_records_completion() -> anyhow::Result<()> {
    let temp = tempfile::tempdir()?;
    let install = temp.path().join("installed");
    let work = temp.path().join("work");
    let stage = work.join("stage");
    let log = temp.path().join("update.log");
    let script = temp.path().join("swap.ps1");
    fs::create_dir_all(&install)?;
    fs::create_dir_all(&stage)?;
    fs::write(install.join("old.txt"), b"old")?;
    fs::write(stage.join("new.txt"), b"new")?;
    fs::write(&script, WINDOWS_SWAP_SCRIPT)?;

    let mut parent = std::process::Command::new("cmd.exe")
        .args(["/d", "/c", "exit", "0"])
        .spawn()?;
    let pid = parent.id().to_string();
    assert!(parent.wait()?.success());
    let output = std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(&script)
        .args(["-ParentPid", &pid, "-InstallRoot"])
        .arg(&install)
        .arg("-StagedPackage")
        .arg(&stage)
        .arg("-WorkDir")
        .arg(&work)
        .arg("-LogPath")
        .arg(&log)
        .args(["-PackageVersion", "0.174.0"])
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(fs::read(install.join("new.txt"))?, b"new");
    assert!(!install.join("old.txt").exists());
    assert!(fs::read_to_string(log)?.contains("0.174.0"));
    Ok(())
}

#[tokio::test]
async fn mikodex_download_rejects_wrong_sha256_even_when_size_matches() -> anyhow::Result<()> {
    use wiremock::Mock;
    use wiremock::MockServer;
    use wiremock::ResponseTemplate;
    use wiremock::matchers::method;
    use wiremock::matchers::path;

    let server = MockServer::start().await;
    let bytes = b"test package";
    Mock::given(method("GET"))
        .and(path("/package.zip"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(bytes.to_vec()))
        .expect(2)
        .mount(&server)
        .await;
    let client = RouteAwareClientPool::new(
        HttpClientFactory::new(OutboundProxyPolicy::ReqwestDefault),
        ClientRouteClass::Other,
    );
    let asset = ReleaseAsset {
        name: PACKAGE_ASSET.to_owned(),
        browser_download_url: format!("{}/package.zip", server.uri()),
        size: bytes.len() as u64,
        digest: None,
    };
    let temp = tempfile::tempdir()?;
    let dest = temp.path().join("download.zip");

    let error = download_archive(&client, &asset, &dest, &"0".repeat(64))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("SHA-256 verification"));
    download_archive(&client, &asset, &dest, &sha256(bytes)).await?;
    assert_eq!(fs::read(dest)?, bytes);
    Ok(())
}

#[cfg(windows)]
#[test]
fn mikodex_daemon_sync_claims_each_valid_package_once() -> anyhow::Result<()> {
    let package = tempfile::tempdir()?;
    let logs = tempfile::tempdir()?;
    let install = Install {
        root: package.path().to_path_buf(),
        version: "0.174.0".to_string(),
    };
    assert!(claim_daemon_sync(&install, logs.path())?.is_none());
    write_receipt(&install.root, ROLLING_TAG, &"a".repeat(64), "0.173.0")?;
    assert!(claim_daemon_sync(&install, logs.path())?.is_none());
    write_receipt(&install.root, ROLLING_TAG, "malformed", &install.version)?;
    assert!(claim_daemon_sync(&install, logs.path())?.is_none());
    assert_eq!(fs::read_dir(logs.path())?.count(), 0);
    write_receipt(
        &install.root,
        ROLLING_TAG,
        &"a".repeat(64),
        &install.version,
    )?;
    assert!(claim_daemon_sync(&install, logs.path())?.is_some());
    write_receipt(
        &install.root,
        ROLLING_TAG,
        &"A".repeat(64),
        &install.version,
    )?;
    assert!(claim_daemon_sync(&install, logs.path())?.is_none());
    write_receipt(
        &install.root,
        ROLLING_TAG,
        &"b".repeat(64),
        &install.version,
    )?;
    assert!(claim_daemon_sync(&install, logs.path())?.is_some());
    assert_eq!(fs::read_dir(logs.path())?.count(), 2);
    Ok(())
}
