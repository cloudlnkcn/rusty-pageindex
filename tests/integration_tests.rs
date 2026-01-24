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
    fs::write(
        &config_path,
        "openai_api_key = 'dummy'\ndefault_model = 'gpt-4o'",
    )
    .unwrap();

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

    let content = fs::read_to_string(&manifest_path).unwrap();
    let json: serde_json::Value = serde_json::from_str(&content).unwrap();

    // Check for indices map with at least one entry
    let indices = json.get("indices").expect("indices missing");
    assert!(indices.is_object());
    let indices_map = indices.as_object().unwrap();
    assert_eq!(indices_map.len(), 1, "should have exactly one index");

    // Get the index entry
    let (abs_path, entry) = indices_map.iter().next().unwrap();
    assert!(abs_path.contains("subdir") || abs_path.len() > 0); // absolute path
    let hash = entry["hash"].as_str().expect("hash missing");
    assert!(!hash.is_empty());
    let name = entry["name"].as_str().expect("name missing");
    assert!(!name.is_empty());

    // 5. Verify the unified tree index file exists
    let index_path = config_dir
        .path()
        .join("indices")
        .join(format!("{}.json", hash));
    assert!(index_path.exists());

    // 6. Verify tree structure in index file
    let tree_content = fs::read_to_string(&index_path).unwrap();
    let tree: serde_json::Value = serde_json::from_str(&tree_content).unwrap();
    let tree_arr = tree.as_array().expect("tree should be array");
    assert_eq!(tree_arr.len(), 1);

    // Root should be a folder with the indexed directory name
    let tree_root = &tree_arr[0];
    assert_eq!(tree_root["node_type"], "Folder");

    // Should have 2 children: doc1.md file and subdir folder
    let nodes = tree_root["nodes"].as_array().expect("nodes missing");
    assert_eq!(nodes.len(), 2);

    // Find file and folder nodes (order may vary)
    let has_doc1 = nodes
        .iter()
        .any(|n| n["title"] == "doc1.md" && n["node_type"] == "File");
    let has_subdir = nodes
        .iter()
        .any(|n| n["title"] == "subdir" && n["node_type"] == "Folder");
    assert!(
        has_doc1,
        "doc1.md file node missing. Nodes: {:?}",
        nodes.iter().map(|n| &n["title"]).collect::<Vec<_>>()
    );
    assert!(
        has_subdir,
        "subdir folder node missing. Nodes: {:?}",
        nodes.iter().map(|n| &n["title"]).collect::<Vec<_>>()
    );

    // Verify subdir contains doc2.md
    let subdir = nodes.iter().find(|n| n["title"] == "subdir").unwrap();
    let subdir_nodes = subdir["nodes"].as_array().expect("subdir nodes missing");
    assert_eq!(subdir_nodes.len(), 1);
    assert_eq!(subdir_nodes[0]["title"], "doc2.md");
    assert_eq!(subdir_nodes[0]["node_type"], "File");
}
