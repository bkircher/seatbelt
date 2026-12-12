use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

use tempfile::TempDir;

use crate::{env_name::EnvName, paths::CanonicalPathBuf, profile::SandboxProfile};

pub(crate) fn os(value: &str) -> OsString {
    OsString::from(value)
}

#[track_caller]
pub(crate) fn must<T, E: std::fmt::Debug>(result: std::result::Result<T, E>) -> T {
    result.expect("fallible test setup failed")
}

pub(crate) fn env_name(value: &str) -> EnvName {
    must(EnvName::try_from(value.to_owned()))
}

pub(crate) fn temp_dir() -> TempDir {
    must(TempDir::new())
}

#[track_caller]
pub(crate) fn create_dir_all(path: &Path) {
    fs::create_dir_all(path).expect("failed to create test directory");
}

#[track_caller]
pub(crate) fn write_file(path: impl AsRef<Path>, contents: &str) {
    fs::write(path, contents).expect("failed to write test file");
}

#[track_caller]
pub(crate) fn canonicalized(path: impl AsRef<Path>, context: &str) -> CanonicalPathBuf {
    CanonicalPathBuf::new(path).expect(context)
}

pub(crate) fn canonical_path(path: &str) -> CanonicalPathBuf {
    CanonicalPathBuf::assume_canonical_for_test(PathBuf::from(path))
}

pub(crate) fn profile_text_contains(profile: &SandboxProfile, needle: &str) -> bool {
    matches!(profile, SandboxProfile::Text(actual) if actual.contains(needle))
}

pub(crate) fn profile_text_excludes(profile: &SandboxProfile, needle: &str) -> bool {
    matches!(profile, SandboxProfile::Text(actual) if !actual.contains(needle))
}
