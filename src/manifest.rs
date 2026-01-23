use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use sha2::{Sha256, Digest};
use std::fs;
use anyhow::Result;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct FileMetadata {
    pub hash: String,
    pub summary: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Default)]
pub struct Manifest {
    pub files: HashMap<String, FileMetadata>, // path -> metadata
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

    pub fn compute_hash(path: &Path) -> Result<String> {
        let bytes = fs::read(path)?;
        let mut hasher = Sha256::new();
        hasher.update(bytes);
        let result = hasher.finalize();
        Ok(format!("{:x}", result))
    }
}
