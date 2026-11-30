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
    assert!(package_trees_match(&installed, &staged)?, "receipts are excluded from package-tree identity");
    std::fs::write(staged.join("bin/extra.exe"), b"extra")?;
    assert!(!package_trees_match(&installed, &staged)?, "added package files must be detected");
    std::fs::remove_file(staged.join("bin/extra.exe"))?;
    std::fs::write(staged.join("bin/mikodex.exe"), b"binary-v2")?;
    assert!(!package_trees_match(&installed, &staged)?);
    Ok(())
}
#[test]
fn mikodex_archive_validation_rejects_paths_outside_the_package_root() -> anyhow::Result<()> {
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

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
