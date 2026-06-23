//! Self-installation support for the `rusty-page-indexer` binary.
//!
//! The `self-install` subcommand installs two things without any network
//! access:
//!   1. The running binary itself, copied to a directory on `PATH`
//!      (`~/.local/bin` on Unix).
//!   2. The bundled `rusty-page-indexer` agent skill (SKILL.md), embedded at
//!      compile time via [`include_str!`], written to the standard user-global
//!      skills directory (`~/.agents/skills/rusty-page-indexer`).
//!
//! All mutating helpers live here so they can be unit-tested in isolation; the
//! CLI handler in `main.rs` is a thin presentation layer.

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

/// The agent skill as it ships in the repo. Embedded at build time so the
/// installed skill is always version-pinned to the binary and no download is
/// required.
const SKILL_MD: &str = include_str!("../skills/rusty-page-indexer/SKILL.md");

/// Name of the skill and its directory under the skills root.
pub const SKILL_NAME: &str = "rusty-page-indexer";

/// The default binary name (matches `install.sh` and the crate binary name).
pub const BIN_NAME: &str = "rusty-page-indexer";

/// Resolved destinations for both the binary and the skill.
#[derive(Debug, Clone)]
pub struct InstallPaths {
    /// Directory that should hold the binary (e.g. `~/.local/bin`).
    pub bin_dir: PathBuf,
    /// Full path where the binary will be written (`bin_dir / BIN_NAME`).
    pub bin_path: PathBuf,
    /// Directory that should hold the skill (`~/.agents/skills/<name>`).
    pub skill_dir: PathBuf,
    /// Full path where SKILL.md will be written.
    pub skill_path: PathBuf,
}

/// Resolve all install destinations.
///
/// Resolution order mirrors [`crate::config::get_config_dir`]:
/// an explicit environment variable wins, otherwise we fall back to the
/// platform default under the user's home directory.
pub fn resolve_install_paths() -> Result<InstallPaths> {
    let home = dirs::home_dir().context(
        "Could not determine your home directory; set $HOME or RINDEX_BIN_DIR/RINDEX_SKILL_DIR",
    )?;

    let bin_dir = match std::env::var("RINDEX_BIN_DIR") {
        Ok(v) if !v.is_empty() => PathBuf::from(v),
        // Windows: keep installs local to the user rather than touching
        // system dirs; Unix uses the conventional ~/.local/bin.
        _ => default_bin_dir(&home),
    };

    let skill_dir = match std::env::var("RINDEX_SKILL_DIR") {
        Ok(v) if !v.is_empty() => PathBuf::from(v),
        _ => home.join(".agents").join("skills").join(SKILL_NAME),
    };

    let bin_path = bin_dir.join(binary_filename());
    let skill_path = skill_dir.join("SKILL.md");

    Ok(InstallPaths {
        bin_dir,
        bin_path,
        skill_dir,
        skill_path,
    })
}

/// Platform-default directory for the binary.
fn default_bin_dir(home: &Path) -> PathBuf {
    if cfg!(windows) {
        home.join("AppData")
            .join("Roaming")
            .join("RustyPageIndex")
            .join("bin")
    } else {
        home.join(".local").join("bin")
    }
}

/// Filename of the binary, including the `.exe` suffix on Windows.
fn binary_filename() -> String {
    if cfg!(windows) {
        format!("{BIN_NAME}.exe")
    } else {
        BIN_NAME.to_string()
    }
}

/// Return the embedded skill markdown.
pub fn skill_md() -> &'static str {
    SKILL_MD
}

/// Copy the currently-running executable to `dest`, making it executable on
/// Unix. Overwrites an existing file (upgrade path).
///
/// Returns `true` if the file was written, `false` if it was already identical
/// (same byte length and same leading bytes).
pub fn install_binary(dest: &Path) -> Result<bool> {
    let src = std::env::current_exe().context("Could not locate the running executable")?;

    // Idempotency: skip the copy when the destination already matches the
    // source size (cheap) AND its first 4 KiB hash matches (catches truncation
    // and obvious divergence without a full hash of large binaries).
    if let Ok(meta) = std::fs::metadata(dest)
        && let Ok(src_meta) = std::fs::metadata(&src)
        && meta.len() == src_meta.len()
        && head_matches(&src, dest)
    {
        set_executable(dest)?;
        return Ok(false);
    }

    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create {}", parent.display()))?;
    }

    // Copy via a temp file + rename so a crash mid-write never leaves a
    // half-written binary in place.
    let tmp = dest.with_extension("part");
    std::fs::copy(&src, &tmp)
        .with_context(|| format!("Failed to copy {} to {}", src.display(), tmp.display()))?;
    set_executable(&tmp)?;
    std::fs::rename(&tmp, dest)
        .with_context(|| format!("Failed to finalize {}", dest.display()))?;
    Ok(true)
}

/// Write the embedded SKILL.md into `skill_dir/SKILL.md`. Returns `true` if the
/// file was written, `false` if it already had identical contents.
pub fn install_skill(skill_dir: &Path) -> Result<bool> {
    std::fs::create_dir_all(skill_dir)
        .with_context(|| format!("Failed to create {}", skill_dir.display()))?;

    let skill_path = skill_dir.join("SKILL.md");
    if let Ok(existing) = std::fs::read_to_string(&skill_path)
        && existing == SKILL_MD
    {
        return Ok(false);
    }
    std::fs::write(&skill_path, SKILL_MD)
        .with_context(|| format!("Failed to write {}", skill_path.display()))?;
    Ok(true)
}

/// True when `dir` is listed on `PATH` (component-wise comparison).
pub fn is_on_path(dir: &Path) -> bool {
    let Ok(path) = std::env::var("PATH") else {
        return false;
    };
    let sep = if cfg!(windows) { ';' } else { ':' };
    path.split(sep).any(|p| Path::new(p) == dir)
}

/// Compare the first 4 KiB of two files for a quick equality probe.
fn head_matches(a: &Path, b: &Path) -> bool {
    let Ok(a_bytes) = std::fs::read(a) else {
        return false;
    };
    let Ok(b_bytes) = std::fs::read(b) else {
        return false;
    };
    let n = 4096.min(a_bytes.len()).min(b_bytes.len());
    a_bytes[..n] == b_bytes[..n]
}

#[cfg(unix)]
fn set_executable(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut perms = std::fs::metadata(path)
        .with_context(|| format!("Failed to stat {}", path.display()))?
        .permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(path, perms)
        .with_context(|| format!("Failed to chmod {}", path.display()))?;
    Ok(())
}

#[cfg(not(unix))]
fn set_executable(_path: &Path) -> Result<()> {
    // No executable bit on Windows.
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn skill_md_is_valid_frontmatter() {
        assert!(!SKILL_MD.is_empty(), "embedded SKILL.md must not be empty");
        assert!(
            SKILL_MD.starts_with("---\n"),
            "SKILL.md should start with YAML frontmatter"
        );
        assert!(
            SKILL_MD.contains("name: rusty-page-indexer"),
            "SKILL.md frontmatter must declare the skill name"
        );
    }

    #[test]
    fn install_skill_writes_file_and_is_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let skill_dir = dir.path().join("rusty-page-indexer");

        // First install writes the file.
        assert!(
            install_skill(&skill_dir).unwrap(),
            "first install should write"
        );
        let written = std::fs::read_to_string(skill_dir.join("SKILL.md")).unwrap();
        assert_eq!(written, SKILL_MD);

        // Second install is a no-op.
        assert!(
            !install_skill(&skill_dir).unwrap(),
            "second install should be a no-op"
        );
    }

    #[test]
    fn install_skill_overwrites_when_changed() {
        let dir = tempfile::tempdir().unwrap();
        let skill_dir = dir.path().join("rusty-page-indexer");
        std::fs::create_dir_all(&skill_dir).unwrap();
        std::fs::write(skill_dir.join("SKILL.md"), "stale content").unwrap();

        assert!(
            install_skill(&skill_dir).unwrap(),
            "changed content should trigger a write"
        );
        let written = std::fs::read_to_string(skill_dir.join("SKILL.md")).unwrap();
        assert_eq!(written, SKILL_MD);
    }

    #[test]
    fn is_on_path_detects_component() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();

        // SAFETY: tests run on a single thread by default for env-mutating
        // tests; these environment variables are not read by other code paths
        // under test.
        unsafe {
            // Set PATH to exactly our temp dir and confirm detection.
            std::env::set_var("PATH", dir.to_string_lossy().as_ref());
            assert!(is_on_path(&dir));

            // A sibling dir should not match.
            std::env::set_var("PATH", tmp.path().join("other").to_string_lossy().as_ref());
            assert!(!is_on_path(&dir));
        }
    }

    #[test]
    fn resolve_install_paths_uses_env_overrides() {
        let bin = tempfile::tempdir().unwrap();
        let skill = tempfile::tempdir().unwrap();
        // SAFETY: single-threaded test, isolated env vars.
        unsafe {
            std::env::set_var("RINDEX_BIN_DIR", bin.path());
            std::env::set_var("RINDEX_SKILL_DIR", skill.path());
        }

        let paths = resolve_install_paths().unwrap();
        assert_eq!(paths.bin_dir, bin.path());
        assert_eq!(paths.skill_dir, skill.path());
        assert!(paths.bin_path.starts_with(bin.path()));
        assert_eq!(paths.skill_path, skill.path().join("SKILL.md"));

        // SAFETY: same as above — restoring global env.
        unsafe {
            std::env::remove_var("RINDEX_BIN_DIR");
            std::env::remove_var("RINDEX_SKILL_DIR");
        }
    }

    #[test]
    fn install_binary_copies_current_exe() {
        let dir = tempfile::tempdir().unwrap();
        // current_exe() during tests is the test harness binary; copying it is
        // a fine proof that install_binary works on a real executable.
        let dest = dir.path().join(binary_filename());
        let wrote = install_binary(&dest).unwrap();
        assert!(wrote, "should have written the binary");
        assert!(dest.exists(), "destination binary should exist");
        assert!(dest.metadata().unwrap().len() > 0);

        // Second call detects identical content and skips.
        let wrote_again = install_binary(&dest).unwrap();
        assert!(!wrote_again, "identical binary should be skipped");
    }

    #[test]
    #[cfg(unix)]
    fn installed_binary_is_executable() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join(binary_filename());
        install_binary(&dest).unwrap();
        let mode = dest.metadata().unwrap().permissions().mode();
        assert!(
            mode & 0o111 != 0,
            "installed binary should have an executable bit (mode={:o})",
            mode
        );
    }

    #[test]
    fn head_matches_detects_difference() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a");
        let b = dir.path().join("b");
        let mut f = std::fs::File::create(&a).unwrap();
        f.write_all(b"hello world").unwrap();
        drop(f);
        std::fs::write(&b, b"hello world").unwrap();
        assert!(head_matches(&a, &b));

        std::fs::write(&b, b"hello WORLD").unwrap();
        assert!(!head_matches(&a, &b));
    }
}
