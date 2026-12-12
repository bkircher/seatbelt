use std::{
    fs,
    path::{Path, PathBuf},
};

use eyre::{Context, Result, bail};

use crate::{
    allow_paths::{AllowAccess, ResolvedAllowPath},
    paths::CanonicalPathBuf,
};

pub(crate) enum SandboxProfile {
    File(CanonicalPathBuf),
    Text(String),
}

pub(crate) fn compose_profile(
    profile_root: &Path,
    profiles: &[PathBuf],
    allow_read_paths: &[ResolvedAllowPath],
    allow_write_paths: &[ResolvedAllowPath],
) -> Result<String> {
    if profiles.is_empty() {
        bail!("config must contain at least one profile");
    }

    let imports = profiles
        .iter()
        .map(|profile_fragment| resolve_profile_fragment(profile_root, profile_fragment))
        .collect::<Result<Vec<_>>>()?;

    compose_import_profile(&imports, allow_read_paths, allow_write_paths)
}

pub(crate) fn compose_import_profile(
    imports: &[CanonicalPathBuf],
    allow_read_paths: &[ResolvedAllowPath],
    allow_write_paths: &[ResolvedAllowPath],
) -> Result<String> {
    let mut profile = String::from("(version 1)\n\n");
    for import in imports {
        profile.push_str("(import ");
        profile.push_str(&sbpl_path_literal(import)?);
        profile.push_str(")\n");
    }
    append_allow_paths(&mut profile, allow_read_paths, AllowAccess::Read)?;
    append_allow_paths(&mut profile, allow_write_paths, AllowAccess::Write)?;

    Ok(profile)
}

fn append_allow_paths(
    profile: &mut String,
    allow_paths: &[ResolvedAllowPath],
    access: AllowAccess,
) -> Result<()> {
    if allow_paths.is_empty() {
        return Ok(());
    }

    profile.push_str("\n; ");
    profile.push_str(access.comment());
    profile.push_str("\n(allow ");
    profile.push_str(access.sbpl_permissions());
    profile.push('\n');
    for path in allow_paths {
        let literal = sbpl_path_literal(path.path())?;
        profile.push_str("    (literal ");
        profile.push_str(&literal);
        profile.push_str(")\n");

        if path.is_directory() {
            profile.push_str("    (subpath ");
            profile.push_str(&literal);
            profile.push_str(")\n");
        }
    }
    profile.push_str(")\n");

    Ok(())
}

fn resolve_profile_fragment(
    profile_root: &Path,
    profile_fragment: &Path,
) -> Result<CanonicalPathBuf> {
    if profile_fragment.is_absolute() {
        bail!(
            "profile entries must be relative to {}: {}",
            profile_root.display(),
            profile_fragment.display()
        );
    }

    CanonicalPathBuf::existing_file(
        &profile_root.join(profile_fragment),
        "profile fragment not found",
    )
}

fn sbpl_path_literal(path: &CanonicalPathBuf) -> Result<String> {
    let Some(path) = path.to_str() else {
        bail!("profile path is not valid UTF-8: {}", path.display());
    };

    if path.chars().any(char::is_control) {
        bail!("profile path contains control characters: {path}");
    }

    Ok(format!(
        "\"{}\"",
        path.replace('\\', "\\\\").replace('"', "\\\"")
    ))
}

pub(crate) fn print_profile(profile: &SandboxProfile) -> Result<()> {
    match profile {
        SandboxProfile::File(path) => {
            let contents = fs::read_to_string(path)
                .wrap_err_with(|| format!("failed to read profile file: {}", path.display()))?;
            print!("{contents}");
        }
        SandboxProfile::Text(contents) => {
            print!("{contents}");
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{allow_paths::resolve_allow_paths, test_support::*};

    #[test]
    fn rejects_absolute_profile_entries_in_config() {
        let result = resolve_profile_fragment(
            Path::new("/Users/alice/.config/seatbelt/profiles"),
            Path::new("/tmp/profile.sb"),
        );

        assert_eq!(
            result.err().map(|error| error.to_string()),
            Some(
                "profile entries must be relative to /Users/alice/.config/seatbelt/profiles: /tmp/profile.sb"
                    .to_owned()
            )
        );
    }

    #[test]
    fn compose_import_profile_appends_allow_read_paths() {
        let temp = temp_dir();
        let home = canonicalized(temp.path(), "failed to resolve home");
        let docs = home.join("docs");
        let zshrc = home.join(".zshrc");
        let shared = home.join("Shared Stuff");
        create_dir_all(&docs);
        write_file(&zshrc, "");
        create_dir_all(&shared);
        let read_paths = must(resolve_allow_paths(
            &home,
            &[docs, zshrc, shared],
            AllowAccess::Read,
        ));

        let actual = must(compose_import_profile(
            &[canonical_path("/profiles/raw.sb")],
            &read_paths,
            &[],
        ));

        assert_eq!(
            actual,
            format!(
                r#"(version 1)

(import "/profiles/raw.sb")

; Additional read-only paths from allow.read/--allow-read
(allow file-read*
    (literal "{home}/docs")
    (subpath "{home}/docs")
    (literal "{home}/.zshrc")
    (literal "{home}/Shared Stuff")
    (subpath "{home}/Shared Stuff")
)
"#,
                home = home.display()
            )
        );
    }

    #[test]
    fn compose_import_profile_appends_allow_write_paths() {
        let temp = temp_dir();
        let home = canonicalized(temp.path(), "failed to resolve home");
        let dist = home.join("dist");
        let output = home.join("output.log");
        create_dir_all(&dist);
        write_file(&output, "");
        let write_paths = must(resolve_allow_paths(
            &home,
            &[dist, output],
            AllowAccess::Write,
        ));

        let actual = must(compose_import_profile(
            &[canonical_path("/profiles/raw.sb")],
            &[],
            &write_paths,
        ));

        assert_eq!(
            actual,
            format!(
                r#"(version 1)

(import "/profiles/raw.sb")

; Additional read/write paths from allow.write/--allow-write
(allow file-read* file-write*
    (literal "{home}/dist")
    (subpath "{home}/dist")
    (literal "{home}/output.log")
)
"#,
                home = home.display()
            )
        );
    }

    #[test]
    fn compose_import_profile_escapes_allow_read_paths() {
        let temp = temp_dir();
        let home = canonicalized(temp.path(), "failed to resolve home");
        let quoted = home.join("quoted\"file");
        write_file(&quoted, "");
        let read_paths = must(resolve_allow_paths(&home, &[quoted], AllowAccess::Read));

        let actual = must(compose_import_profile(
            &[canonical_path("/profiles/raw.sb")],
            &read_paths,
            &[],
        ));

        assert_eq!(
            actual,
            format!(
                r#"(version 1)

(import "/profiles/raw.sb")

; Additional read-only paths from allow.read/--allow-read
(allow file-read*
    (literal "{home}/quoted\"file")
)
"#,
                home = home.display()
            )
        );
    }

    #[test]
    fn compose_profile_rejects_empty_profiles() {
        let result = compose_profile(Path::new("/profiles"), &[], &[], &[]);

        assert_eq!(
            result.err().map(|error| error.to_string()),
            Some("config must contain at least one profile".to_owned())
        );
    }

    #[test]
    fn compose_profile_resolves_fragments_and_appends_allow_paths() {
        let temp = temp_dir();
        let home = canonicalized(temp.path(), "failed to resolve home");
        let profile_root = home.join("profiles");
        let zshrc = home.join(".zshrc");
        let dist = home.join("dist");
        create_dir_all(&profile_root.join("agents"));
        write_file(profile_root.join("base.sb"), "; base\n");
        write_file(profile_root.join("agents/pi.sb"), "; pi\n");
        write_file(&zshrc, "");
        create_dir_all(&dist);
        let read_paths = must(resolve_allow_paths(&home, &[zshrc], AllowAccess::Read));
        let write_paths = must(resolve_allow_paths(&home, &[dist], AllowAccess::Write));

        let actual = must(compose_profile(
            &profile_root,
            &[PathBuf::from("base.sb"), PathBuf::from("agents/pi.sb")],
            &read_paths,
            &write_paths,
        ));

        assert_eq!(
            actual,
            format!(
                r#"(version 1)

(import "{home}/profiles/base.sb")
(import "{home}/profiles/agents/pi.sb")

; Additional read-only paths from allow.read/--allow-read
(allow file-read*
    (literal "{home}/.zshrc")
)

; Additional read/write paths from allow.write/--allow-write
(allow file-read* file-write*
    (literal "{home}/dist")
    (subpath "{home}/dist")
)
"#,
                home = home.display()
            )
        );
    }
}
