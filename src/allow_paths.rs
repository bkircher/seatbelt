use std::{
    fs,
    path::{Path, PathBuf},
};

use eyre::{Context, Result, bail, eyre};

use crate::paths::{CanonicalPathBuf, expand_home_path};

const OVERLY_BROAD_HOME_SUBDIRECTORIES: &[&str] = &["Documents", "src"];

/// A canonical path that passed the checks for a read or write rule.
///
/// [`resolve_allow_paths`] accepts only regular files and directories. It rejects
/// overly broad directories and records the target type so that only directories
/// get an SBPL `subpath` rule.
#[derive(Debug)]
pub(crate) struct ResolvedAllowPath {
    path: CanonicalPathBuf,
    kind: AllowPathKind,
}

#[derive(Debug)]
enum AllowPathKind {
    File,
    Directory,
}

impl ResolvedAllowPath {
    pub(crate) fn path(&self) -> &CanonicalPathBuf {
        &self.path
    }

    pub(crate) fn is_directory(&self) -> bool {
        matches!(self.kind, AllowPathKind::Directory)
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum AllowAccess {
    Read,
    Write,
}

impl AllowAccess {
    const fn option_name(self) -> &'static str {
        match self {
            Self::Read => "--allow-read",
            Self::Write => "--allow-write",
        }
    }

    const fn source_label(self) -> &'static str {
        match self {
            Self::Read => "allow.read/--allow-read",
            Self::Write => "allow.write/--allow-write",
        }
    }

    pub(crate) const fn comment(self) -> &'static str {
        match self {
            Self::Read => "Additional read-only paths from allow.read/--allow-read",
            Self::Write => "Additional read/write paths from allow.write/--allow-write",
        }
    }

    pub(crate) const fn sbpl_permissions(self) -> &'static str {
        match self {
            Self::Read => "file-read*",
            Self::Write => "file-read* file-write*",
        }
    }
}

pub(crate) fn resolve_allow_paths(
    home: &Path,
    paths: &[PathBuf],
    access: AllowAccess,
) -> Result<Vec<ResolvedAllowPath>> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }

    let option_name = access.option_name();
    let resolved_home = CanonicalPathBuf::new(home)
        .wrap_err_with(|| format!("failed to resolve HOME: {}", home.display()))?;
    let broad_directories = broad_directory_paths(&resolved_home)?;
    let mut resolved_paths = Vec::with_capacity(paths.len());
    for path in paths {
        let expanded_path = expand_home_path(home, path);
        let resolved_path = CanonicalPathBuf::new(&expanded_path).wrap_err_with(|| {
            format!(
                "failed to resolve {option_name} path: {}",
                expanded_path.display()
            )
        })?;
        let metadata = fs::metadata(&resolved_path).wrap_err_with(|| {
            format!(
                "failed to inspect {option_name} path: {}",
                resolved_path.display()
            )
        })?;
        let kind = if metadata.is_file() {
            AllowPathKind::File
        } else if metadata.is_dir() {
            if broad_directories.contains(&resolved_path) {
                bail!(
                    "{option_name} directory is too broad: {}",
                    resolved_path.display()
                );
            }
            AllowPathKind::Directory
        } else {
            bail!(
                "{option_name} path must be a file or directory: {}",
                resolved_path.display()
            );
        };
        resolved_paths.push(ResolvedAllowPath {
            path: resolved_path,
            kind,
        });
    }

    Ok(resolved_paths)
}

pub(crate) fn is_overly_broad_directory(
    home: &CanonicalPathBuf,
    directory: &CanonicalPathBuf,
) -> Result<bool> {
    Ok(broad_directory_paths(home)?.contains(directory))
}

fn broad_directory_paths(home: &CanonicalPathBuf) -> Result<Vec<CanonicalPathBuf>> {
    let users_dir = home
        .parent()
        .ok_or_else(|| eyre!("resolved HOME has no parent: {}", home.display()))?;
    let resolved_users_dir = CanonicalPathBuf::new(users_dir)
        .wrap_err_with(|| format!("failed to resolve users directory: {}", users_dir.display()))?;
    let root = CanonicalPathBuf::new("/").wrap_err("failed to resolve root directory: /")?;
    let mut paths = vec![root, resolved_users_dir, home.clone()];
    for subdirectory in OVERLY_BROAD_HOME_SUBDIRECTORIES {
        let candidate = home.join(subdirectory);
        if candidate.is_dir() {
            paths.push(CanonicalPathBuf::new(&candidate).wrap_err_with(|| {
                format!("failed to resolve broad directory: {}", candidate.display())
            })?);
        }
    }

    Ok(paths)
}

pub(crate) fn project_dir_redundancy_warnings(
    access: AllowAccess,
    paths: &[ResolvedAllowPath],
    project_dir: &CanonicalPathBuf,
) -> Vec<String> {
    let source_label = access.source_label();

    paths
        .iter()
        .filter(|path| path.path().starts_with(project_dir))
        .map(|path| {
            format!(
                "warning: {source_label} {} is already covered by $PROJECT_DIR",
                path.path().display()
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::{
        os::unix::fs::symlink,
        path::{Path, PathBuf},
    };

    use super::*;
    use crate::test_support::*;

    #[test]
    fn identifies_overly_broad_directories_and_accepts_a_child_project() {
        let temp = temp_dir();
        let home = temp.path().join("home");
        let documents = home.join("Documents");
        let src = home.join("src");
        let project = src.join("project");
        create_dir_all(&documents);
        create_dir_all(&project);
        let resolved_root = canonicalized("/", "failed to resolve root directory");
        let resolved_users_dir = canonicalized(temp.path(), "failed to resolve users directory");
        let resolved_home = canonicalized(&home, "failed to resolve home");
        let resolved_documents = canonicalized(&documents, "failed to resolve Documents");
        let resolved_src = canonicalized(&src, "failed to resolve src");
        let resolved_project = canonicalized(&project, "failed to resolve project");

        let root_is_broad = must(is_overly_broad_directory(&resolved_home, &resolved_root));
        let users_dir_is_broad = must(is_overly_broad_directory(
            &resolved_home,
            &resolved_users_dir,
        ));
        let home_is_broad = must(is_overly_broad_directory(&resolved_home, &resolved_home));
        let documents_is_broad = must(is_overly_broad_directory(
            &resolved_home,
            &resolved_documents,
        ));
        let src_is_broad = must(is_overly_broad_directory(&resolved_home, &resolved_src));
        let project_is_broad = must(is_overly_broad_directory(&resolved_home, &resolved_project));

        assert!(root_is_broad);
        assert!(users_dir_is_broad);
        assert!(home_is_broad);
        assert!(documents_is_broad);
        assert!(src_is_broad);
        assert!(!project_is_broad);
    }

    #[test]
    fn resolve_allow_paths_rejects_an_alias_of_a_symlinked_broad_directory() {
        let temp = temp_dir();
        let home = temp.path();
        let target = home.join("workspace");
        create_dir_all(&target);
        must(symlink(&target, home.join("src")));
        must(symlink(&target, home.join("alias")));
        let expected = canonicalized(&target, "failed to resolve workspace");

        let result = resolve_allow_paths(home, &[PathBuf::from("~/alias")], AllowAccess::Read);

        assert_eq!(
            result.err().map(|error| error.to_string()),
            Some(format!(
                "--allow-read directory is too broad: {}",
                expected.display()
            ))
        );
    }

    #[test]
    fn resolve_allow_paths_rejects_write_nonexistent_paths() {
        let temp = temp_dir();
        let home = temp.path().join("home");
        create_dir_all(&home);
        let missing = home.join("missing");

        let result = resolve_allow_paths(&home, std::slice::from_ref(&missing), AllowAccess::Write);

        assert_eq!(
            result.err().map(|error| error.to_string()),
            Some(format!(
                "failed to resolve --allow-write path: {}",
                missing.display()
            ))
        );
    }

    #[test]
    fn resolve_allow_paths_rejects_write_root_directory() {
        let temp = temp_dir();
        let home = temp.path().join("home");
        create_dir_all(&home);

        let result = resolve_allow_paths(&home, &[PathBuf::from("/")], AllowAccess::Write);

        assert_eq!(
            result.err().map(|error| error.to_string()),
            Some("--allow-write directory is too broad: /".to_owned())
        );
    }

    #[test]
    fn resolve_allow_paths_rejects_write_home_directory() {
        let temp = temp_dir();
        let home = temp.path().join("home");
        create_dir_all(&home);
        let expected_home = canonicalized(&home, "failed to resolve expected home");

        let result = resolve_allow_paths(&home, &[PathBuf::from("~")], AllowAccess::Write);

        assert_eq!(
            result.err().map(|error| error.to_string()),
            Some(format!(
                "--allow-write directory is too broad: {}",
                expected_home.display()
            ))
        );
    }

    #[test]
    fn resolve_allow_paths_rejects_write_home_documents_directory() {
        let temp = temp_dir();
        let home = temp.path().join("home");
        let documents = home.join("Documents");
        create_dir_all(&documents);
        let expected_documents = canonicalized(&documents, "failed to resolve expected Documents");

        let result =
            resolve_allow_paths(&home, &[PathBuf::from("~/Documents")], AllowAccess::Write);

        assert_eq!(
            result.err().map(|error| error.to_string()),
            Some(format!(
                "--allow-write directory is too broad: {}",
                expected_documents.display()
            ))
        );
    }

    #[test]
    fn resolve_allow_paths_rejects_write_home_src_directory() {
        let temp = temp_dir();
        let home = temp.path().join("home");
        let src = home.join("src");
        create_dir_all(&src);
        let expected_src = canonicalized(&src, "failed to resolve expected src");

        let result = resolve_allow_paths(&home, &[PathBuf::from("~/src")], AllowAccess::Write);

        assert_eq!(
            result.err().map(|error| error.to_string()),
            Some(format!(
                "--allow-write directory is too broad: {}",
                expected_src.display()
            ))
        );
    }

    #[test]
    fn resolve_allow_paths_rejects_write_users_directory() {
        let temp = temp_dir();
        let home = temp.path().join("home");
        create_dir_all(&home);
        let expected_users_dir = canonicalized(temp.path(), "failed to resolve expected users dir");

        let result = resolve_allow_paths(&home, &[temp.path().to_path_buf()], AllowAccess::Write);

        assert_eq!(
            result.err().map(|error| error.to_string()),
            Some(format!(
                "--allow-write directory is too broad: {}",
                expected_users_dir.display()
            ))
        );
    }

    #[test]
    fn project_dir_redundancy_warnings_report_read_and_write_paths() {
        let temp = temp_dir();
        let home = temp.path();
        let project = home.join("project");
        let output = project.join("output.log");
        create_dir_all(&project);
        write_file(&output, "");
        let project_dir = canonicalized(&project, "failed to resolve project");
        let read_paths = must(resolve_allow_paths(home, &[project], AllowAccess::Read));
        let write_paths = must(resolve_allow_paths(home, &[output], AllowAccess::Write));

        let read_warnings =
            project_dir_redundancy_warnings(AllowAccess::Read, &read_paths, &project_dir);
        let write_warnings =
            project_dir_redundancy_warnings(AllowAccess::Write, &write_paths, &project_dir);

        assert_eq!(
            read_warnings,
            [format!(
                "warning: allow.read/--allow-read {} is already covered by $PROJECT_DIR",
                project_dir.display()
            )]
        );
        assert_eq!(
            write_warnings,
            [format!(
                "warning: allow.write/--allow-write {}/output.log is already covered by $PROJECT_DIR",
                project_dir.display()
            )]
        );
    }

    #[test]
    fn resolve_allow_paths_rejects_read_nonexistent_paths() {
        let temp = temp_dir();
        let home = temp.path().join("home");
        create_dir_all(&home);
        let missing = home.join("missing");

        let result = resolve_allow_paths(&home, std::slice::from_ref(&missing), AllowAccess::Read);

        assert_eq!(
            result.err().map(|error| error.to_string()),
            Some(format!(
                "failed to resolve --allow-read path: {}",
                missing.display()
            ))
        );
    }

    #[test]
    fn resolve_allow_paths_rejects_read_root_directory() {
        let temp = temp_dir();
        let home = temp.path().join("home");
        create_dir_all(&home);

        let result = resolve_allow_paths(&home, &[PathBuf::from("/")], AllowAccess::Read);

        assert_eq!(
            result.err().map(|error| error.to_string()),
            Some("--allow-read directory is too broad: /".to_owned())
        );
    }

    #[test]
    fn resolve_allow_paths_rejects_read_home_directory() {
        let temp = temp_dir();
        let home = temp.path().join("home");
        create_dir_all(&home);
        let expected_home = canonicalized(&home, "failed to resolve expected home");

        let result = resolve_allow_paths(&home, &[PathBuf::from("~")], AllowAccess::Read);

        assert_eq!(
            result.err().map(|error| error.to_string()),
            Some(format!(
                "--allow-read directory is too broad: {}",
                expected_home.display()
            ))
        );
    }

    #[test]
    fn resolve_allow_paths_rejects_read_home_documents_directory() {
        let temp = temp_dir();
        let home = temp.path().join("home");
        let documents = home.join("Documents");
        create_dir_all(&documents);
        let expected_documents = canonicalized(&documents, "failed to resolve expected Documents");

        let result = resolve_allow_paths(&home, &[PathBuf::from("~/Documents")], AllowAccess::Read);

        assert_eq!(
            result.err().map(|error| error.to_string()),
            Some(format!(
                "--allow-read directory is too broad: {}",
                expected_documents.display()
            ))
        );
    }

    #[test]
    fn resolve_allow_paths_rejects_read_home_src_directory() {
        let temp = temp_dir();
        let home = temp.path().join("home");
        let src = home.join("src");
        create_dir_all(&src);
        let expected_src = canonicalized(&src, "failed to resolve expected src");

        let result = resolve_allow_paths(&home, &[PathBuf::from("~/src")], AllowAccess::Read);

        assert_eq!(
            result.err().map(|error| error.to_string()),
            Some(format!(
                "--allow-read directory is too broad: {}",
                expected_src.display()
            ))
        );
    }

    #[test]
    fn resolve_allow_paths_rejects_read_users_directory() {
        let temp = temp_dir();
        let home = temp.path().join("home");
        create_dir_all(&home);
        let expected_users_dir = canonicalized(temp.path(), "failed to resolve expected users dir");

        let result = resolve_allow_paths(&home, &[temp.path().to_path_buf()], AllowAccess::Read);

        assert_eq!(
            result.err().map(|error| error.to_string()),
            Some(format!(
                "--allow-read directory is too broad: {}",
                expected_users_dir.display()
            ))
        );
    }

    #[test]
    fn resolve_allow_paths_resolves_read_relative_directories() {
        let temp = temp_dir();
        let home = temp.path().join("home");
        create_dir_all(&home);
        let expected = canonicalized(Path::new("src"), "failed to resolve test directory");

        let actual = must(resolve_allow_paths(
            &home,
            &[PathBuf::from("src")],
            AllowAccess::Read,
        ));

        assert!(matches!(
            actual.as_slice(),
            [dir] if dir.path() == &expected && dir.is_directory()
        ));
    }

    #[test]
    fn resolve_allow_paths_resolves_read_files() {
        let temp = temp_dir();
        let home = temp.path().join("home");
        create_dir_all(&home);
        let expected = canonicalized(Path::new("Cargo.toml"), "failed to resolve test file");

        let actual = must(resolve_allow_paths(
            &home,
            &[PathBuf::from("Cargo.toml")],
            AllowAccess::Read,
        ));

        assert!(matches!(
            actual.as_slice(),
            [file] if file.path() == &expected && !file.is_directory()
        ));
    }

    #[test]
    fn resolve_allow_paths_returns_empty_without_reading_home() {
        let actual = must(resolve_allow_paths(
            Path::new("/nonexistent-seatbelt-home"),
            &[],
            AllowAccess::Read,
        ));

        assert!(actual.is_empty());
    }

    #[test]
    fn resolve_allow_paths_rejects_broad_directory_in_multi_path_list() {
        let temp = temp_dir();
        let home = temp.path().join("home");
        let project = home.join("src/project");
        let allowed_file = temp.path().join("notes.txt");
        create_dir_all(&project);
        write_file(&allowed_file, "hello\n");

        let result = resolve_allow_paths(
            &home,
            &[allowed_file, PathBuf::from("~/src"), project],
            AllowAccess::Read,
        );

        let expected_src = canonicalized(home.join("src"), "failed to resolve expected src");
        assert_eq!(
            result.err().map(|error| error.to_string()),
            Some(format!(
                "--allow-read directory is too broad: {}",
                expected_src.display()
            ))
        );
    }
}
