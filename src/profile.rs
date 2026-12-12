use std::{collections::BTreeSet, fs};

use eyre::{Context, Result, bail};

use crate::{
    allow_paths::{AllowAccess, ResolvedAllowPath},
    capability::Capability,
    paths::CanonicalPathBuf,
};

pub(crate) enum SandboxProfile {
    File(CanonicalPathBuf),
    Text(String),
}

pub(crate) fn compose_profile(
    capabilities: &BTreeSet<Capability>,
    allow_read_paths: &[ResolvedAllowPath],
    allow_write_paths: &[ResolvedAllowPath],
) -> Result<String> {
    let mut profile = String::from(include_str!("../profiles/base.sb"));
    for capability in capabilities {
        profile.push('\n');
        profile.push_str(capability.profile());
    }
    append_allow_paths(&mut profile, allow_read_paths, AllowAccess::Read)?;
    append_allow_paths(&mut profile, allow_write_paths, AllowAccess::Write)?;

    // Apply project protections and opt-out restrictions after broad grants
    // such as Homebrew reads, network access and additional writable paths.
    profile.push('\n');
    profile.push_str(include_str!("../profiles/project.sb"));
    for (capability, restriction) in [
        (
            Capability::AzureCli,
            include_str!("../profiles/no-azure-cli.sb"),
        ),
        (
            Capability::Kubectl,
            include_str!("../profiles/no-kubectl.sb"),
        ),
        (Capability::Docker, include_str!("../profiles/no-docker.sb")),
    ] {
        if !capabilities.contains(&capability) {
            profile.push('\n');
            profile.push_str(restriction);
        }
    }

    Ok(profile)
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
    fn empty_capability_set_keeps_project_access_and_baseline_restrictions() {
        let capabilities = BTreeSet::new();

        let profile = must(compose_profile(&capabilities, &[], &[]));

        assert_eq!(profile.matches("(version 1)").count(), 1);
        assert!(profile.contains("(deny default)"));
        assert!(profile.contains("(subpath project-dir)"));
        assert!(profile.contains("(deny file-read* file-write* file-ioctl network-outbound"));
        assert!(profile.contains("/opt/homebrew/Cellar/azure-cli"));
        assert!(profile.contains("/usr/local/bin/kubectl"));
        assert!(!profile.contains("/.gitconfig"));
    }

    #[test]
    fn docker_replaces_the_socket_restriction_without_lifting_other_restrictions() {
        let capabilities = BTreeSet::from([Capability::Docker]);

        let profile = must(compose_profile(&capabilities, &[], &[]));

        assert!(profile.contains("(allow file-read* file-write* file-ioctl network-outbound"));
        assert!(!profile.contains("(deny file-read* file-write* file-ioctl network-outbound"));
        assert!(profile.contains("/opt/homebrew/Cellar/azure-cli"));
        assert!(profile.contains("/usr/local/bin/kubectl"));
    }

    #[test]
    fn keychain_access_is_independent_of_tool_configuration() {
        let tools = BTreeSet::from([Capability::Gh, Capability::Pup, Capability::PasCli]);

        let profile = must(compose_profile(&tools, &[], &[]));

        assert!(profile.contains("/.config/gh/hosts.yml"));
        assert!(!profile.contains("com.apple.SecurityServer"));
        assert!(!profile.contains("/Library/Keychains"));
    }
}
