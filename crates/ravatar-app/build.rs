use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let version = resolve_git_version();
    println!("cargo:rustc-env=RAVATAR_GIT_VERSION={version}");

    emit_rerun_hints();
}

fn resolve_git_version() -> String {
    let sha = short_hash();
    let dirty = is_dirty();

    if let Some(tag) = exact_tag() {
        return format_tag_version(&tag, false, dirty, sha.as_deref());
    }

    if let Some(tag) = nearest_tag() {
        return format_tag_version(&tag, true, dirty, sha.as_deref());
    }

    match (sha, dirty) {
        (Some(hash), true) => format!("{hash}+dirty"),
        (Some(hash), false) => hash,
        (None, _) => std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.1.0".into()),
    }
}

fn format_tag_version(tag: &str, ahead_of_tag: bool, dirty: bool, sha: Option<&str>) -> String {
    if !ahead_of_tag && !dirty {
        return tag.to_owned();
    }

    match sha {
        Some(hash) => format!("{tag}+dirty.{hash}"),
        None => format!("{tag}+dirty"),
    }
}

fn exact_tag() -> Option<String> {
    describe_tag("--exact-match")
}

fn nearest_tag() -> Option<String> {
    describe_tag("--abbrev=0")
}

fn describe_tag(mode_flag: &str) -> Option<String> {
    ["v[0-9]*", "[0-9]*"]
        .into_iter()
        .find_map(|pattern| {
            git_stdout(&["describe", "--tags", mode_flag, "--match", pattern, "HEAD"])
        })
        .or_else(|| git_stdout(&["describe", "--tags", mode_flag, "HEAD"]))
}

fn short_hash() -> Option<String> {
    git_stdout(&["rev-parse", "--short", "HEAD"])
}

fn is_dirty() -> bool {
    Command::new("git")
        .args(["status", "--porcelain"])
        .output()
        .is_ok_and(|out| out.status.success() && !out.stdout.is_empty())
}

fn emit_rerun_hints() {
    if let Some(git_dir) = git_path(&["rev-parse", "--git-dir"]) {
        emit_if_exists(&git_dir.join("HEAD"));
        emit_if_exists(&git_dir.join("index"));
    }

    if let Some(common_dir) = git_path(&["rev-parse", "--git-common-dir"]) {
        if let Some(head_ref) = git_stdout(&["symbolic-ref", "-q", "HEAD"]) {
            emit_if_exists(&common_dir.join(head_ref));
        }
        emit_if_exists(&common_dir.join("refs/tags"));
        emit_if_exists(&common_dir.join("packed-refs"));
    }

    if let Some(top_level) = git_path(&["rev-parse", "--show-toplevel"]) {
        emit_if_exists(&top_level.join("Cargo.toml"));
        emit_if_exists(&top_level.join("Cargo.lock"));
        emit_if_exists(&top_level.join("crates"));
    }
}

fn emit_if_exists(path: &Path) {
    if path.exists() {
        println!("cargo:rerun-if-changed={}", path.display());
    }
}

fn git_stdout(args: &[&str]) -> Option<String> {
    let output = Command::new("git").args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (!text.is_empty()).then_some(text)
}

fn git_path(args: &[&str]) -> Option<PathBuf> {
    let path = PathBuf::from(git_stdout(args)?);
    if path.is_absolute() {
        Some(path)
    } else {
        let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").ok()?);
        Some(manifest_dir.join(path))
    }
}
