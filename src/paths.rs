use std::{
    fs, io,
    ops::Deref,
    path::{Path, PathBuf},
};

use eyre::{Context, Result, bail};

/// Path resolved through `fs::canonicalize` when constructed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CanonicalPathBuf(PathBuf);

impl CanonicalPathBuf {
    pub(crate) fn new(path: impl AsRef<Path>) -> io::Result<Self> {
        fs::canonicalize(path).map(Self)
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

pub(crate) fn canonicalize_existing_file(path: &Path, context: &str) -> Result<PathBuf> {
    if !path.is_file() {
        bail!("{context}: {}", path.display());
    }

    fs::canonicalize(path)
        .wrap_err_with(|| format!("failed to resolve file path: {}", path.display()))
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
}
