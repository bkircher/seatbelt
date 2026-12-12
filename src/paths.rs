use std::{
    fs, io,
    ops::Deref,
    path::{Path, PathBuf},
};

use eyre::{Context, Result, bail};

/// Represents a successfully resolved physical path.
///
/// Represents a path without symlinks. Encodes the `sandbox-exec` requirement in the type system.
///
/// Use this rule:
/// - Path and PathBuf represent paths with no guarantees.
/// - CanonicalPathBuf represents a successfully resolved physical path.
/// - Convert to &Path only when an operation does not require the canonical path guarantee.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CanonicalPathBuf(PathBuf);

impl CanonicalPathBuf {
    pub(crate) fn new(path: impl AsRef<Path>) -> io::Result<Self> {
        fs::canonicalize(path).map(Self)
    }

    pub(crate) fn existing_file(path: &Path, context: &str) -> Result<Self> {
        if !path.is_file() {
            bail!("{context}: {}", path.display());
        }

        Self::new(path).wrap_err_with(|| format!("failed to resolve file path: {}", path.display()))
    }

    #[cfg(test)]
    pub(crate) fn assume_canonical_for_test(path: impl Into<PathBuf>) -> Self {
        Self(path.into())
    }
}

impl Deref for CanonicalPathBuf {
    type Target = Path;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl AsRef<Path> for CanonicalPathBuf {
    fn as_ref(&self) -> &Path {
        self
    }
}

pub(crate) fn expand_home_path(home: &Path, path: &Path) -> PathBuf {
    if path == Path::new("~") {
        return home.to_path_buf();
    }

    if let Ok(path_from_home) = path.strip_prefix("~") {
        return home.join(path_from_home);
    }

    path.to_path_buf()
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::*;
    use crate::test_support::*;

    #[test]
    fn canonical_path_buf_resolves_existing_directory() {
        let temp = temp_dir();
        let nested = temp.path().join("a/b");
        create_dir_all(&nested);
        let non_canonical = nested.join("../b");
        let expected = must(fs::canonicalize(&nested));

        let actual = must(CanonicalPathBuf::new(&non_canonical));

        assert_eq!(&*actual, &*expected);
    }

    #[test]
    fn canonical_path_buf_returns_not_found_for_missing_path() {
        let temp = temp_dir();
        let missing = temp.path().join("missing");

        let result = CanonicalPathBuf::new(&missing);

        assert_eq!(
            result.err().map(|error| error.kind()),
            Some(io::ErrorKind::NotFound)
        );
    }

    #[test]
    fn existing_file_resolves_file_through_non_canonical_parent() {
        let temp = temp_dir();
        let nested = temp.path().join("a/b");
        create_dir_all(&nested);
        let file = nested.join("profile.sb");
        write_file(&file, "(version 1)\n");
        let non_canonical = nested.join("../b/profile.sb");
        let expected = canonicalized(&file, "failed to resolve expected file");

        let actual = must(CanonicalPathBuf::existing_file(
            &non_canonical,
            "profile not found",
        ));

        assert_eq!(actual, expected);
    }

    #[test]
    fn existing_file_rejects_missing_file_and_directory_with_context() {
        let temp = temp_dir();
        let missing = temp.path().join("missing.sb");
        let dir = temp.path().join("dir");
        create_dir_all(&dir);

        let missing_result = CanonicalPathBuf::existing_file(&missing, "profile not found");
        let dir_result = CanonicalPathBuf::existing_file(&dir, "profile not found");

        assert_eq!(
            missing_result.err().map(|error| error.to_string()),
            Some(format!("profile not found: {}", missing.display()))
        );
        assert_eq!(
            dir_result.err().map(|error| error.to_string()),
            Some(format!("profile not found: {}", dir.display()))
        );
    }
}
