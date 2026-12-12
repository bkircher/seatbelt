use std::{
    collections::BTreeSet,
    fs,
    io::{ErrorKind, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

use eyre::{Context, Result, bail};
use serde::Deserialize;

use crate::{
    allow_paths::{AllowAccess, ResolvedAllowPath, resolve_allow_paths},
    capability::Capability,
    cli::PolicyArgs,
    env_name::EnvName,
    paths::CanonicalPathBuf,
    profile::{SandboxProfile, compose_import_profile, compose_profile},
};

const PROJECT_CONFIG: &str = "sb.yaml";
const DEFAULT_CONFIG_SUFFIX: &str = ".config/seatbelt/default.yaml";
const MINIMAL_CONFIG: &str = "capabilities: []\n";

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct SeatbeltConfig {
    #[serde(default)]
    capabilities: BTreeSet<Capability>,

    #[serde(default)]
    allow: AllowConfig,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct AllowConfig {
    #[serde(default)]
    env: Vec<EnvName>,

    #[serde(default)]
    read: Vec<PathBuf>,

    #[serde(default)]
    write: Vec<PathBuf>,
}

pub(crate) struct InvocationConfig {
    pub(crate) allow_env: Vec<EnvName>,
    pub(crate) forward_ssh_auth_sock: bool,
    pub(crate) profile: SandboxProfile,
    pub(crate) allow_read_paths: Vec<ResolvedAllowPath>,
    pub(crate) allow_write_paths: Vec<ResolvedAllowPath>,
}

pub(crate) fn init(home: &Path, project_dir: &Path) -> Result<PathBuf> {
    let path = project_dir.join(PROJECT_CONFIG);
    let (_, yaml) = default_config(home)?;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .wrap_err_with(|| format!("failed to create project config: {}", path.display()))?;
    file.write_all(yaml.as_bytes())
        .wrap_err_with(|| format!("failed to write project config: {}", path.display()))?;
    Ok(path)
}

pub(crate) fn load_invocation_config(
    home: &Path,
    project_dir: &Path,
    options: PolicyArgs,
) -> Result<InvocationConfig> {
    let SeatbeltConfig {
        mut capabilities,
        mut allow,
    } = if options.profile.is_some() {
        SeatbeltConfig::default()
    } else {
        load_config(home, project_dir, options.config.as_deref())?
    };

    // YAML paths are relative to the project, even in a subdirectory. CLI
    // arguments retain their usual working-directory-relative semantics.
    for path in allow.read.iter_mut().chain(&mut allow.write) {
        if path.is_relative() && !path.starts_with("~") {
            *path = project_dir.join(&*path);
        }
    }
    capabilities.extend(options.with);
    allow.env.extend(options.allow_env);
    allow.read.extend(options.allow_read);
    allow.write.extend(options.allow_write);

    let allow_read_paths = resolve_allow_paths(home, &allow.read, AllowAccess::Read)?;
    let allow_write_paths = resolve_allow_paths(home, &allow.write, AllowAccess::Write)?;
    let forward_ssh_auth_sock =
        options.profile.is_some() || capabilities.contains(&Capability::Ssh);
    let profile = if let Some(path) = options.profile {
        let profile = CanonicalPathBuf::existing_file(&path, "sandbox profile not found")?;
        build_raw_profile(profile, &allow_read_paths, &allow_write_paths)?
    } else {
        SandboxProfile::Text(compose_profile(
            &capabilities,
            &allow_read_paths,
            &allow_write_paths,
        )?)
    };

    Ok(InvocationConfig {
        allow_env: allow.env,
        forward_ssh_auth_sock,
        profile,
        allow_read_paths,
        allow_write_paths,
    })
}

fn build_raw_profile(
    profile: CanonicalPathBuf,
    allow_read_paths: &[ResolvedAllowPath],
    allow_write_paths: &[ResolvedAllowPath],
) -> Result<SandboxProfile> {
    if allow_read_paths.is_empty() && allow_write_paths.is_empty() {
        return Ok(SandboxProfile::File(profile));
    }

    Ok(SandboxProfile::Text(compose_import_profile(
        &[profile],
        allow_read_paths,
        allow_write_paths,
    )?))
}

fn load_config(home: &Path, project_dir: &Path, explicit: Option<&Path>) -> Result<SeatbeltConfig> {
    if let Some(path) = explicit {
        return Ok(read_config(path)?.0);
    }
    let project = project_dir.join(PROJECT_CONFIG);
    if config_present(&project)? {
        return Ok(read_config(&project)?.0);
    }
    Ok(default_config(home)?.0)
}

fn default_config(home: &Path) -> Result<(SeatbeltConfig, String)> {
    let path = home.join(DEFAULT_CONFIG_SUFFIX);
    if config_present(&path)? {
        return read_config(&path);
    }
    Ok((SeatbeltConfig::default(), MINIMAL_CONFIG.to_owned()))
}

// Only a missing directory entry permits fallback. A broken symlink, invalid
// configuration or unreadable file must not select a different policy.
fn config_present(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => {
            Err(error).wrap_err_with(|| format!("failed to inspect config: {}", path.display()))
        }
    }
}

// Keep the original text so init can preserve comments and formatting.
fn read_config(path: &Path) -> Result<(SeatbeltConfig, String)> {
    let metadata = fs::metadata(path)
        .wrap_err_with(|| format!("failed to inspect config file: {}", path.display()))?;
    if !metadata.is_file() {
        bail!("config is not a regular file: {}", path.display());
    }
    let contents = fs::read_to_string(path)
        .wrap_err_with(|| format!("failed to read config file: {}", path.display()))?;
    let config = yaml_serde::from_str(&contents)
        .wrap_err_with(|| format!("failed to parse config file: {}", path.display()))?;
    Ok((config, contents))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    #[test]
    fn no_configuration_uses_the_baseline_without_forwarding_the_ssh_socket() {
        let temp = temp_dir();
        let home = temp.path();
        let project = home.join("project");
        create_dir_all(&project);

        let invocation = must(load_invocation_config(
            home,
            &project,
            PolicyArgs::default(),
        ));

        assert!(!invocation.forward_ssh_auth_sock);
        assert!(profile_text_contains(&invocation.profile, "(deny default)"));
        assert!(profile_text_contains(
            &invocation.profile,
            "(subpath project-dir)"
        ));
    }

    #[test]
    fn ssh_capability_enables_optional_socket_forwarding() {
        let temp = temp_dir();
        let home = temp.path();
        let project = home.join("project");
        create_dir_all(&project);
        write_file(project.join("sb.yaml"), "capabilities: [ssh]\n");

        let invocation = must(load_invocation_config(
            home,
            &project,
            PolicyArgs::default(),
        ));

        assert!(invocation.forward_ssh_auth_sock);
        assert!(invocation.allow_env.is_empty());
    }

    #[test]
    fn yaml_paths_resolve_at_the_project_root() {
        let temp = temp_dir();
        let home = temp.path().join("home");
        let project = home.join("project");
        create_dir_all(&project.join("docs"));
        create_dir_all(&home.join("shared"));
        write_file(
            project.join("sb.yaml"),
            "allow:\n  read: [docs]\n  write: [../shared]\n",
        );

        let invocation = must(load_invocation_config(
            &home,
            &project,
            PolicyArgs::default(),
        ));

        let docs = canonicalized(project.join("docs"), "resolve docs");
        let shared = canonicalized(home.join("shared"), "resolve shared");
        assert!(matches!(invocation.allow_read_paths.as_slice(), [path] if path.path() == &docs));
        assert!(
            matches!(invocation.allow_write_paths.as_slice(), [path] if path.path() == &shared)
        );
    }

    #[test]
    fn load_invocation_config_combines_config_and_cli_allow_read_paths() {
        let temp = temp_dir();
        let home = temp.path().join("home");
        let project = home.join("project");
        let config_read_dir = home.join("src/pi");
        let cli_read_file = temp.path().join("obscura.json");
        create_dir_all(&project);
        create_dir_all(&config_read_dir);
        write_file(&cli_read_file, "{}\n");
        write_file(project.join("sb.yaml"), "allow:\n  read:\n    - ~/src/pi\n");

        let expected_config_read_dir = canonicalized(
            config_read_dir,
            "failed to resolve expected config allow-read directory",
        );
        let expected_cli_read_file = canonicalized(
            &cli_read_file,
            "failed to resolve expected CLI allow-read file",
        );

        let invocation = must(load_invocation_config(
            &home,
            &project,
            PolicyArgs {
                allow_read: vec![cli_read_file],
                ..PolicyArgs::default()
            },
        ));

        assert_eq!(invocation.allow_env, Vec::<EnvName>::new());
        assert!(invocation.allow_write_paths.is_empty());
        assert!(matches!(
            invocation.allow_read_paths.as_slice(),
            [dir, file] if dir.path() == &expected_config_read_dir
                && dir.is_directory()
                && file.path() == &expected_cli_read_file
                && !file.is_directory()
        ));
        assert!(profile_text_contains(
            &invocation.profile,
            &format!("(literal \"{}\")", expected_config_read_dir.display())
        ));
        assert!(profile_text_contains(
            &invocation.profile,
            &format!("(subpath \"{}\")", expected_config_read_dir.display())
        ));
        assert!(profile_text_contains(
            &invocation.profile,
            &format!("(literal \"{}\")", expected_cli_read_file.display())
        ));
        assert!(profile_text_excludes(
            &invocation.profile,
            &format!("(subpath \"{}\")", expected_cli_read_file.display())
        ));
    }

    #[test]
    fn load_invocation_config_combines_config_and_cli_allow_write_paths() {
        let temp = temp_dir();
        let home = temp.path().join("home");
        let project = home.join("project");
        let config_write_dir = home.join("dist");
        let cli_write_file = temp.path().join("output.log");
        create_dir_all(&project);
        create_dir_all(&config_write_dir);
        write_file(&cli_write_file, "existing\n");
        write_file(project.join("sb.yaml"), "allow:\n  write:\n    - ~/dist\n");

        let expected_config_write_dir = canonicalized(
            config_write_dir,
            "failed to resolve expected config allow-write directory",
        );
        let expected_cli_write_file = canonicalized(
            &cli_write_file,
            "failed to resolve expected CLI allow-write file",
        );

        let invocation = must(load_invocation_config(
            &home,
            &project,
            PolicyArgs {
                allow_write: vec![cli_write_file],
                ..PolicyArgs::default()
            },
        ));

        assert_eq!(invocation.allow_env, Vec::<EnvName>::new());
        assert!(invocation.allow_read_paths.is_empty());
        assert!(matches!(
            invocation.allow_write_paths.as_slice(),
            [dir, file] if dir.path() == &expected_config_write_dir
                && dir.is_directory()
                && file.path() == &expected_cli_write_file
                && !file.is_directory()
        ));
        assert!(profile_text_contains(
            &invocation.profile,
            "; Additional read/write paths from allow.write/--allow-write"
        ));
        assert!(profile_text_contains(
            &invocation.profile,
            "(allow file-read* file-write*"
        ));
        assert!(profile_text_contains(
            &invocation.profile,
            &format!("(literal \"{}\")", expected_config_write_dir.display())
        ));
        assert!(profile_text_contains(
            &invocation.profile,
            &format!("(subpath \"{}\")", expected_config_write_dir.display())
        ));
        assert!(profile_text_contains(
            &invocation.profile,
            &format!("(literal \"{}\")", expected_cli_write_file.display())
        ));
        assert!(profile_text_excludes(
            &invocation.profile,
            &format!("(subpath \"{}\")", expected_cli_write_file.display())
        ));
    }

    #[test]
    fn raw_profile_stays_a_file_without_allow_paths() {
        let temp = temp_dir();
        let home = temp.path().join("home");
        let raw_profile = temp.path().join("raw.sb");
        create_dir_all(&home);
        write_file(&raw_profile, "(version 1)\n");
        let expected = canonicalized(&raw_profile, "failed to resolve expected raw profile");

        let invocation = must(load_invocation_config(
            &home,
            &home,
            PolicyArgs {
                profile: Some(raw_profile),
                allow_env: vec![env_name("TOKEN")],
                ..PolicyArgs::default()
            },
        ));

        assert_eq!(invocation.allow_env, vec![env_name("TOKEN")]);
        assert!(matches!(
            invocation.profile,
            SandboxProfile::File(actual) if actual == expected
        ));
    }

    #[test]
    fn combines_config_and_cli_environment_and_path_permissions() {
        let temp = temp_dir();
        let home = temp.path().join("home");
        let config_read_dir = home.join("docs");
        let cli_write_file = temp.path().join("output.log");
        create_dir_all(&config_read_dir);
        write_file(&cli_write_file, "existing\n");
        write_file(
            home.join("pi.yaml"),
            "capabilities: [pi]\nallow:\n  env:\n    - TOKEN\n  read:\n    - ~/docs\n",
        );

        let expected_read_dir = canonicalized(
            config_read_dir,
            "failed to resolve expected allow-read directory",
        );
        let expected_write_file = canonicalized(
            &cli_write_file,
            "failed to resolve expected allow-write file",
        );

        let invocation = must(load_invocation_config(
            &home,
            &home,
            PolicyArgs {
                config: Some(home.join("pi.yaml")),
                allow_env: vec![env_name("CLI_TOKEN")],
                allow_write: vec![cli_write_file],
                ..PolicyArgs::default()
            },
        ));

        assert_eq!(
            invocation.allow_env,
            vec![env_name("TOKEN"), env_name("CLI_TOKEN")]
        );
        assert!(profile_text_contains(
            &invocation.profile,
            &format!("(subpath \"{}\")", expected_read_dir.display())
        ));
        assert!(profile_text_contains(
            &invocation.profile,
            &format!("(literal \"{}\")", expected_write_file.display())
        ));
    }
}
