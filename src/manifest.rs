use anyhow::Result;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct FileMetadata {
    pub hash: String,
    pub summary: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Default, Clone)]
pub struct Manifest {
    pub files: HashMap<String, FileMetadata>, // path -> metadata
    #[serde(default)]
    pub indices: HashMap<String, IndexEntry>, // absolute path -> index info
    // Legacy field for backward compatibility
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merkle_root: Option<MerkleNode>,
}

/// Entry for an indexed folder/repo
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct IndexEntry {
    pub hash: String, // Hash pointing to tree index file
    pub name: String, // Display name (folder name)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub indexed_at: Option<String>, // ISO timestamp
}

impl IndexEntry {
    pub fn new(hash: String, name: String) -> Self {
        Self {
            hash,
            name,
            indexed_at: Some(chrono_lite_now()),
        }
    }
}

/// Simple ISO timestamp without chrono dependency
fn chrono_lite_now() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let secs = duration.as_secs();
    // Simple ISO-ish format: just unix timestamp for now
    format!("{}", secs)
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct MerkleNode {
    pub path: String, // Relative path
    pub hash: String, // Hash of content + children hashes
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<MerkleNode>,
}

impl MerkleNode {
    pub fn new(path: String, hash: String) -> Self {
        Self {
            path,
            hash,
            children: Vec::new(),
        }
    }
}

impl Manifest {
    pub fn load(dir: &Path) -> Result<Self> {
        let path = dir.join("manifest.json");
        if !path.exists() {
            return Ok(Manifest::default());
        }
        let content = fs::read_to_string(path)?;
        let manifest = serde_json::from_str(&content)?;
        Ok(manifest)
    }

    pub fn save(&self, dir: &Path) -> Result<()> {
        let path = dir.join("manifest.json");
        let content = serde_json::to_string_pretty(self)?;
        fs::write(path, content)?;
        Ok(())
    }

    pub fn get_total_index_size(&self, dir: &Path) -> Result<u64> {
        let index_dir = dir.join("indices");
        if !index_dir.exists() {
            return Ok(0);
        }
        let mut total_size = 0;
        for entry in fs::read_dir(index_dir)? {
            let entry = entry?;
            let metadata = entry.metadata()?;
            if metadata.is_file() {
                total_size += metadata.len();
            }
        }
        Ok(total_size)
    }

    pub fn compute_hash(path: &Path) -> Result<String> {
        let bytes = fs::read(path)?;
        let mut hasher = Sha256::new();
        hasher.update(bytes);
        let result = hasher.finalize();
        Ok(format!("{:x}", result))
    }

    pub fn build_merkle_tree(&mut self) {
        if self.files.is_empty() {
            self.merkle_root = None;
            return;
        }

        // Sort paths to ensure deterministic tree structure
        let mut paths: Vec<String> = self.files.keys().cloned().collect();
        paths.sort();

        // Build a temporary directory map
        // Map<ComponentPath, MerkleNode with Partial Hash>
        // Use a recursive functional approach or iterative build?
        // Let's use a simpler iterative approach:
        // 1. Create leaf nodes for all files.
        // 2. Group by parent directory.
        // 3. Hash parent directory = Hash(Sorted Children Hashes).
        // 4. Repeat until root.

        let mut nodes: HashMap<String, MerkleNode> = HashMap::new();

        // 1. Create leaves
        for (path, meta) in &self.files {
            nodes.insert(
                path.clone(),
                MerkleNode::new(path.clone(), meta.hash.clone()),
            );
        }

        // 2. Propagate up
        // Iterate paths sorted by length descending so we process leaves first
        paths.sort_by_key(|b| std::cmp::Reverse(b.len()));

        let processed_parents: std::collections::HashSet<String> = std::collections::HashSet::new();

        for path in &paths {
            let path_path = Path::new(path);
            if let Some(parent) = path_path.parent() {
                let parent_str = parent.to_string_lossy().to_string();
                if parent_str.is_empty() {
                    continue;
                } // Root's parent is empty handled later

                if processed_parents.contains(&parent_str) {
                    continue;
                }

                // We need to gather all children of this parent
                // (This is inefficient O(N^2) if not careful, better to build tree top-down or use Trie)
                // Optimization: build a proper Trie structure first.
            }
        }

        // Let's try a strict recursive Trie builder instead.
        self.merkle_root = Some(Self::build_recursive_node(&paths, &self.files, ""));
    }

    fn build_recursive_node(
        paths: &[String],
        files: &HashMap<String, FileMetadata>,
        current_prefix: &str,
    ) -> MerkleNode {
        // Find direct children in this prefix
        let mut direct_files = Vec::new();
        let mut subdirs = std::collections::HashSet::new();

        for p in paths {
            if !p.starts_with(current_prefix) {
                continue;
            }

            // Remove prefix
            let rest = p.strip_prefix(current_prefix).unwrap_or(p);
            let relative = rest.strip_prefix('/').unwrap_or(rest).to_string();

            if relative.is_empty() {
                continue;
            } // Should not happen for files but maybe dirs

            if relative.contains('/') {
                // It's in a subdir
                let subdir = relative.split('/').next().unwrap();
                subdirs.insert(subdir.to_string());
            } else {
                // It's a file in this dir
                direct_files.push(p.clone());
            }
        }

        let mut children = Vec::new();

        // Add file nodes
        for f in direct_files {
            if let Some(meta) = files.get(&f) {
                children.push(MerkleNode::new(f.clone(), meta.hash.clone()));
            }
        }

        // Add dir nodes
        for subdir in subdirs {
            let full_subdir = if current_prefix.is_empty() {
                subdir.clone()
            } else {
                format!("{}/{}", current_prefix, subdir)
            };

            let child_node = Self::build_recursive_node(paths, files, &full_subdir);
            children.push(child_node);
        }

        // Sort children by path for deterministic hashing
        children.sort_by(|a, b| a.path.cmp(&b.path));

        // Compute hash for this node
        let mut hasher = Sha256::new();
        for child in &children {
            hasher.update(child.path.as_bytes());
            hasher.update(child.hash.as_bytes());
        }
        let hash = format!("{:x}", hasher.finalize());

        let display_path = if current_prefix.is_empty() {
            ".".to_string()
        } else {
            current_prefix.to_string()
        };

        let mut node = MerkleNode::new(display_path, hash);
        node.children = children;
        node
    }
}
