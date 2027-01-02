//  Copyright 2024. The Tari Project
//
//  Redistribution and use in source and binary forms, with or without modification, are permitted provided that the
//  following conditions are met:
//
//  1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following
//  disclaimer.
//
//  2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the
//  following disclaimer in the documentation and/or other materials provided with the distribution.
//
//  3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse or promote
//  products derived from this software without specific prior written permission.
//
//  THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES,
//  INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
//  DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
//  SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
//  SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY,
//  WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE
//  USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

use std::{
    env,
    fmt,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use cargo_toml::Manifest;

pub struct StaticApplicationInfo {
    manifest: Manifest,
    commit: String,
}

impl StaticApplicationInfo {
    pub fn initialize() -> Result<Self, anyhow::Error> {
        // Story 2.1 (AGC forks Tari into `node/` inside this repo, D-18): the git root and the Cargo workspace
        // root are no longer the same directory, unlike upstream Tari's own layout. `find_workspace_root` finds
        // the nearest ancestor `Cargo.toml` carrying a `[workspace]` table; `git2::Repository::open` discovers
        // `.git` by walking up on its own, so it does not need that root at all.
        let workspace_root = find_workspace_root()?;
        let manifest = extract_manifest(&workspace_root)?;
        let commit = get_commit(&workspace_root).unwrap_or_else(|e| {
            emit_cargo_warn(e);
            "NoGitRepository".to_string()
        });
        // Without these lines cargo runs the build script again only when a file of its own crate changes, so a build after a pull kept the
        // old commit in `--version` and in the report a tester sends.
        println!("cargo:rerun-if-changed=build.rs");
        println!("cargo:rerun-if-changed={}", workspace_root.join("Cargo.toml").display());
        for file in files_naming_the_commit(&workspace_root) {
            println!("cargo:rerun-if-changed={}", file.display());
        }
        Ok(Self { manifest, commit })
    }

    /// Writes the consts file to the given file in the OUT_DIR. Returns the written file path.
    /// This will overwrite existing files
    pub fn write_consts_to_outdir<P: AsRef<Path>>(&self, filename: P) -> Result<PathBuf, anyhow::Error> {
        let out_dir = env::var_os("OUT_DIR").unwrap();
        let out_path = Path::new(&out_dir).join(filename);
        let mut file = fs::File::create(&out_path)?;
        let full_version = self.get_full_version()?;
        let version_number = self.get_version_number()?;
        let authors = get_authors(&self.manifest).join(",");
        writeln!(
            file,
            r#"#[allow(dead_code)] pub const APP_VERSION: &str = "{full_version}";"#,
        )?;
        writeln!(
            file,
            r#"#[allow(dead_code)] pub const APP_VERSION_NUMBER: &str = "{version_number}";"#,
        )?;
        writeln!(
            file,
            r#"#[allow(dead_code)] pub const APP_AUTHORS: &str = "{authors}";"#
        )?;
        Ok(out_path)
    }

    /// Add the git version commit and built type to the version number
    /// The final output looks like 0.1.2-fc435c-release
    fn get_full_version(&self) -> Result<String, anyhow::Error> {
        let build = env::var("PROFILE").unwrap_or_else(|e| {
            emit_cargo_warn(e);
            "Unknown".to_string()
        });
        Ok(format!("{}-{}-{}", self.get_version_number()?, self.commit, build))
    }

    /// Get the version number only
    /// The final output looks like 0.1.2
    fn get_version_number(&self) -> Result<String, anyhow::Error> {
        get_version_number(&self.manifest)
    }
}

/// Resolve the package version from a parsed manifest.
///
/// When called from a git checkout, `find_git_root` lands on the workspace root and the version
/// lives under `[workspace.package]`. When called from an unpacked registry crate (e.g. as a
/// build-dep of a consumer pulling tari from crates.io) there is no `.git` and no workspace
/// table — cargo strips workspace inheritance on publish and substitutes the literal value into
/// `[package].version`. Try both, in that order.
fn get_version_number(manifest: &Manifest) -> Result<String, anyhow::Error> {
    if let Some(version) = manifest
        .workspace
        .as_ref()
        .and_then(|w| w.package.as_ref())
        .and_then(|p| p.version.clone())
    {
        return Ok(version);
    }
    if let Some(version) = manifest.package.as_ref().and_then(|p| p.version.get().ok()) {
        return Ok(version.clone());
    }
    Err(anyhow::anyhow!(
        "Could not determine package version: neither [workspace.package].version nor [package].version is set"
    ))
}

/// Resolve package authors from a parsed manifest, applying the same workspace → package
/// fallback as [`get_version_number`].
fn get_authors(manifest: &Manifest) -> Vec<String> {
    if let Some(authors) = manifest
        .workspace
        .as_ref()
        .and_then(|w| w.package.as_ref())
        .and_then(|p| p.authors.as_ref())
    {
        return authors.clone();
    }
    if let Some(authors) = manifest.package.as_ref().and_then(|p| p.authors.get().ok().cloned()) {
        return authors;
    }
    Vec::new()
}

fn extract_manifest<P: AsRef<Path>>(git_root: P) -> Result<Manifest, anyhow::Error> {
    let cargo_path = git_root.as_ref().join("Cargo.toml");
    let cargo = fs::read(cargo_path)?;
    let cargo = std::str::from_utf8(&cargo)?;
    let manifest = toml::from_str(cargo)?;
    Ok(manifest)
}

/// The nearest ancestor of `CARGO_MANIFEST_DIR` whose `Cargo.toml` carries a `[workspace]` table -- the directory
/// `extract_manifest` needs, which is the Cargo workspace root, not necessarily the git root (Story 2.1: AGC's
/// workspace lives at `node/` inside the AggoraCoin repo, one level below the repo's own git root).
fn find_workspace_root() -> Result<PathBuf, anyhow::Error> {
    let manifest = env::var("CARGO_MANIFEST_DIR")?;
    let manifest_path = PathBuf::from(&manifest);

    let mut current = manifest_path.as_path();
    loop {
        let cargo_toml = current.join("Cargo.toml");
        if cargo_toml.exists() &&
            fs::read_to_string(&cargo_toml).is_ok_and(|contents| {
                toml::from_str::<toml::Value>(&contents).is_ok_and(|v| v.get("workspace").is_some())
            })
        {
            return Ok(current.to_path_buf());
        }
        match current.parent() {
            Some(parent) => current = parent,
            None => {
                emit_cargo_warn(
                    "No ancestor of CARGO_MANIFEST_DIR has a Cargo.toml with a [workspace] table; falling back to \
                     CARGO_MANIFEST_DIR itself",
                );
                return Ok(manifest_path);
            },
        }
    }
}

fn get_commit<P: AsRef<Path>>(start_dir: P) -> Result<String, anyhow::Error> {
    // `discover` (unlike `open`) walks up from `start_dir` to find `.git`, which is required now that the Cargo
    // workspace root (`node/`, found by `find_workspace_root`) is not the git root either -- the git root is one
    // level up again, at the AggoraCoin repo's own root (Story 2.1, D-18).
    let repo = git2::Repository::discover(start_dir)?;
    let head = repo.revparse_single("HEAD")?;
    let id = format!("{:?}", head.id());

    id.split_at_checked(7)
        .ok_or(anyhow::anyhow!("invalid utf8 in commit id"))?
        .0
        .to_string();
    Ok(id)
}

/// The files of the git repository of which at least one changes when HEAD names another commit: HEAD itself (a checkout), its log and the
/// branch's own file (a commit or a pull), and the packed branches. Only files that exist, because cargo would run the script on every build
/// for a missing one.
fn files_naming_the_commit<P: AsRef<Path>>(start_dir: P) -> Vec<PathBuf> {
    let Ok(repo) = git2::Repository::discover(start_dir) else {
        return Vec::new();
    };
    let mut files = vec![
        repo.path().join("HEAD"),
        repo.path().join("logs").join("HEAD"),
        repo.commondir().join("packed-refs"),
    ];
    if let Ok(branch) = repo.head() &&
        let Ok(name) = branch.name()
    {
        files.push(repo.commondir().join(name));
    }
    files.retain(|f| f.is_file());
    files
}

fn emit_cargo_warn<T: fmt::Display>(e: T) {
    println!("cargo:warning=Could not open repo: {e}");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(toml_str: &str) -> Manifest {
        toml::from_str(toml_str).expect("test manifest parses")
    }

    // Mirrors the workspace root Cargo.toml seen during an in-tree git checkout build.
    const WORKSPACE_MANIFEST: &str = r#"
[workspace.package]
version = "1.2.3"
authors = ["alice", "bob"]

[workspace]
members = []
"#;

    // Mirrors a published crate's Cargo.toml as unpacked into the cargo registry: cargo strips
    // workspace inheritance on publish and substitutes the literal values into [package].
    const REGISTRY_MANIFEST: &str = r#"
[package]
name = "demo"
version = "1.2.3"
authors = ["alice", "bob"]
edition = "2021"
"#;

    #[test]
    fn a_new_commit_changes_a_file_the_build_watches() {
        let dir = env::temp_dir().join(format!("agc-commit-files-{}", std::process::id()));
        let _unused = fs::remove_dir_all(&dir);
        let repo = git2::Repository::init(&dir).unwrap();
        let who = git2::Signature::now("test", "test@example.invalid").unwrap();
        let tree = repo.find_tree(repo.index().unwrap().write_tree().unwrap()).unwrap();
        let first = repo.commit(Some("HEAD"), &who, &who, "one", &tree, &[]).unwrap();
        // no log of HEAD, as with `core.logAllRefUpdates=false`: the branch's own file must do
        let _unused = fs::remove_dir_all(dir.join(".git/logs"));
        let read = || {
            files_naming_the_commit(&dir)
                .into_iter()
                .map(|f| (f.clone(), fs::read(f).unwrap()))
                .collect::<Vec<_>>()
        };
        let before = read();
        let commit_before = get_commit(&dir).unwrap();
        let parent = repo.find_commit(first).unwrap();
        repo.commit(Some("HEAD"), &who, &who, "two", &tree, &[&parent]).unwrap();
        assert_ne!(get_commit(&dir).unwrap(), commit_before);
        let changed = before.iter().any(|(f, old)| fs::read(f).unwrap() != *old);
        fs::remove_dir_all(&dir).unwrap();
        assert!(changed, "no watched file changed with the commit: {before:?}");
    }

    #[test]
    fn reads_version_from_workspace_package() {
        assert_eq!(get_version_number(&parse(WORKSPACE_MANIFEST)).unwrap(), "1.2.3");
    }

    #[test]
    fn falls_back_to_package_version_when_workspace_table_missing() {
        assert_eq!(get_version_number(&parse(REGISTRY_MANIFEST)).unwrap(), "1.2.3");
    }

    #[test]
    fn errors_when_no_version_is_set_anywhere() {
        let manifest: Manifest = parse(
            r#"
[workspace]
members = []
"#,
        );
        assert!(get_version_number(&manifest).is_err());
    }

    #[test]
    fn reads_authors_from_workspace_package() {
        assert_eq!(get_authors(&parse(WORKSPACE_MANIFEST)), vec![
            "alice".to_string(),
            "bob".to_string()
        ]);
    }

    #[test]
    fn falls_back_to_package_authors_when_workspace_table_missing() {
        assert_eq!(get_authors(&parse(REGISTRY_MANIFEST)), vec![
            "alice".to_string(),
            "bob".to_string()
        ]);
    }
}
