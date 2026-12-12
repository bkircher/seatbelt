use std::{
    env,
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command as ProcessCommand,
};

use eyre::{Context, Result, bail, eyre};

use crate::{
    allow_paths::{AllowAccess, is_overly_broad_directory, project_dir_redundancy_warnings},
    cli,
    config::{InvocationConfig, load_invocation_config, load_profile},
    paths::CanonicalPathBuf,
    profile::print_profile,
    sandbox_exec::{ProcessEnv, SandboxContext, build_final_command, exec_command},
    shell_quote::shell_words,
};

const REQUIRED_TMPDIR_PREFIX: &str = "/private/var/folders";

pub(crate) fn run_cli(cli: cli::Cli) -> Result<()> {
    match cli.command {
        cli::Command::PrintProfile => {
            if !cli.allow_env.is_empty() {
                bail!("--allow-env cannot be used with print-profile");
            }

            let home = required_env_path("HOME")?;
            let profile = load_profile(
                &home,
                cli.config,
                cli.profile,
                cli.allow_read,
                cli.allow_write,
            )?;
            print_profile(&profile).wrap_err("print-profile command failed")
        }
        cli::Command::Run(run_args) => {
            let home = required_env_path("HOME")?;
            let invocation = load_invocation_config(
                &home,
                cli.config,
                cli.profile,
                cli.allow_env,
                cli.allow_read,
                cli.allow_write,
            )?;
            run(invocation, run_args.dry_run, &run_args.command).wrap_err("run command failed")
        }
    }
}

fn run(invocation: InvocationConfig, dry_run: bool, command: &[OsString]) -> Result<()> {
    let home = required_env_path("HOME")?;
    let resolved_home = CanonicalPathBuf::new(&home)
        .wrap_err_with(|| format!("failed to resolve HOME: {}", home.display()))?;
    let users_dir = resolved_home
        .parent()
        .ok_or_else(|| eyre!("resolved HOME has no parent: {}", resolved_home.display()))?;
    let resolved_users_dir = CanonicalPathBuf::new(users_dir)
        .wrap_err_with(|| format!("failed to resolve users directory: {}", users_dir.display()))?;
    let current_dir = env::current_dir().wrap_err("failed to read current directory")?;
    let mut project_dir = CanonicalPathBuf::new(&current_dir).wrap_err_with(|| {
        format!(
            "failed to resolve current directory: {}",
            current_dir.display()
        )
    })?;

    if let Some(git_root) = git_root(&project_dir)? {
        project_dir = CanonicalPathBuf::new(&git_root)
            .wrap_err_with(|| format!("failed to resolve Git root: {}", git_root.display()))?;
    }

    if is_overly_broad_directory(&resolved_home, &project_dir)? {
        bail!("project directory is too broad: {}", project_dir.display());
    }

    for warning in project_dir_redundancy_warnings(
        AllowAccess::Read,
        &invocation.allow_read_paths,
        &project_dir,
    ) {
        eprintln!("{warning}");
    }
    for warning in project_dir_redundancy_warnings(
        AllowAccess::Write,
        &invocation.allow_write_paths,
        &project_dir,
    ) {
        eprintln!("{warning}");
    }

    let tmpdir = required_env_path("TMPDIR")?;
    let resolved_tmpdir = CanonicalPathBuf::new(&tmpdir)
        .wrap_err_with(|| format!("failed to resolve TMPDIR: {}", tmpdir.display()))?;
    validate_tmpdir(&resolved_tmpdir)?;

    let sandbox_context = SandboxContext {
        profile: invocation.profile,
        resolved_users_dir,
        resolved_home,
        project_dir,
        resolved_tmpdir,
    };
    let final_command = build_final_command(
        &sandbox_context,
        &ProcessEnv,
        &invocation.allow_env,
        command,
    )?;

    if dry_run {
        println!("{}", shell_words(&final_command));
        return Ok(());
    }

    exec_command(&final_command)
}

fn required_env_path(name: &str) -> Result<PathBuf> {
    env::var_os(name)
        .map(PathBuf::from)
        .ok_or_else(|| eyre!("required environment variable is not set: {name}"))
}

fn validate_tmpdir(path: &CanonicalPathBuf) -> Result<()> {
    if !path.starts_with(REQUIRED_TMPDIR_PREFIX) {
        bail!(
            "TMPDIR must resolve under {REQUIRED_TMPDIR_PREFIX}: {}",
            path.display()
        );
    }

    Ok(())
}

fn git_root(project_dir: &Path) -> Result<Option<PathBuf>> {
    let output = ProcessCommand::new("git")
        .arg("-C")
        .arg(project_dir)
        .args(["rev-parse", "--show-toplevel"])
        .output();

    let Ok(output) = output else {
        return Ok(None);
    };

    if !output.status.success() {
        return Ok(None);
    }

    let stdout = String::from_utf8(output.stdout).wrap_err("git root path was not valid UTF-8")?;
    let trimmed = stdout.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }

    Ok(Some(PathBuf::from(trimmed)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    #[test]
    fn accepts_system_per_user_tmpdir() {
        let result = validate_tmpdir(&canonical_path(
            "/private/var/folders/zz/zyxvpxvq6csfxvn_n0000000000000/T",
        ));

        assert_eq!(result.map_err(|error| error.to_string()), Ok(()));
    }

    #[test]
    fn rejects_global_tmpdir() {
        let result = validate_tmpdir(&canonical_path("/private/tmp"));

        assert_eq!(
            result.err().map(|error| error.to_string()),
            Some("TMPDIR must resolve under /private/var/folders: /private/tmp".to_owned())
        );
    }

    #[test]
    fn run_cli_rejects_allow_env_for_print_profile() {
        let cli = cli::Cli {
            allow_env: vec![env_name("TOKEN")],
            allow_read: vec![],
            allow_write: vec![],
            config: None,
            profile: None,
            command: cli::Command::PrintProfile,
        };

        let result = run_cli(cli);

        assert_eq!(
            result.err().map(|error| error.to_string()),
            Some("--allow-env cannot be used with print-profile".to_owned())
        );
    }
}
