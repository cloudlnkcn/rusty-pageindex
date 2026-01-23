use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;

#[test]
fn test_cli_help() {
    let mut cmd = Command::cargo_bin("rusty-page-indexer").unwrap();
    cmd.arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("Usage:"));
}

#[test]
fn test_index_dry_run() {
    let mut cmd = Command::cargo_bin("rusty-page-indexer").unwrap();
    cmd.arg("index")
        .arg("test_docs")
        .arg("--dry-run")
        .arg("--no-color")
        .assert()
        .success()
        .stdout(predicate::str::contains("Dry run complete"));
}

#[test]
fn test_index_creation() {
    // 1. Setup temp dirs
    let config_dir = tempfile::tempdir().unwrap();
    let data_dir = tempfile::tempdir().unwrap();
    let data_path = data_dir.path();

    // 2. Create dummy files
    let file1 = data_path.join("doc1.md");
    fs::write(&file1, "# Doc 1\nContent").unwrap();
    
    let sub_dir = data_path.join("subdir");
    fs::create_dir(&sub_dir).unwrap();
    let file2 = sub_dir.join("doc2.md");
    fs::write(&file2, "# Doc 2\nDeep content").unwrap();

    // 2.5 Write dummy config
    let config_path = config_dir.path().join("config.toml");
    fs::write(&config_path, "openai_api_key = 'dummy'\ndefault_model = 'gpt-4o'").unwrap();

    // 3. Run indexer
    let mut cmd = Command::cargo_bin("rusty-page-indexer").unwrap();
    cmd.env("RINDEX_CONFIG_DIR", config_dir.path())
        .arg("index")
        .arg(data_path)
        .arg("--no-color")
        .assert()
        .success();

    // 4. Verify manifest.json
    let manifest_path = config_dir.path().join("manifest.json");
    assert!(manifest_path.exists());

    let content = fs::read_to_string(manifest_path).unwrap();
    let json: serde_json::Value = serde_json::from_str(&content).unwrap();

    // Check for merkle_root
    let root = json.get("merkle_root").expect("merkle_root missing");
    assert!(root.is_object());
    
    let children = root.get("children").expect("root children missing").as_array().unwrap();
    // Should have 2 children: doc1.md and subdir (sorted by path/name)
    assert_eq!(children.len(), 2);
    
    // Verify structure
    let first = &children[0]; // doc1.md or subdir? doc1.md < subdir
    assert_eq!(first["path"], "doc1.md");
    assert!(first["hash"].is_string());

    let second = &children[1];
    assert_eq!(second["path"], "subdir");
    
    let sub_children = second["children"].as_array().unwrap();
    assert_eq!(sub_children.len(), 1);
    assert_eq!(sub_children[0]["path"], "subdir/doc2.md");
}
