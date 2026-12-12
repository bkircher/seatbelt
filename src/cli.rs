use std::{env, ffi::OsString, path::PathBuf};

use clap::{Args, CommandFactory, Parser, Subcommand};

use crate::env_name::EnvName;

#[derive(Debug, PartialEq, Eq, Parser)]
#[command(
    name = "seatbelt",
    about = "Run commands inside a macOS sandbox-exec jail",
    subcommand_required = true,
    arg_required_else_help = true
)]
pub(crate) struct Cli {
    #[arg(
        long = "allow-env",
        value_name = "NAME",
        help = "Pass through one additional environment variable"
    )]
    pub(crate) allow_env: Vec<EnvName>,

    #[arg(
        long = "allow-read",
        value_name = "PATH",
        help = "Allow read-only access to an additional file or directory"
    )]
    pub(crate) allow_read: Vec<PathBuf>,

    #[arg(
        long = "allow-write",
        value_name = "PATH",
        help = "Allow read/write access to an additional file or directory"
    )]
    pub(crate) allow_write: Vec<PathBuf>,

    #[arg(
        long,
        conflicts_with = "profile",
        value_name = "NAME_OR_PATH",
        help = "Use a YAML config by name or path"
    )]
    pub(crate) config: Option<PathBuf>,

    #[arg(
        long,
        value_name = "PATH",
        help = "Use an explicit raw sandbox profile path"
    )]
    pub(crate) profile: Option<PathBuf>,

    #[command(subcommand)]
    pub(crate) command: Command,
}

#[derive(Debug, PartialEq, Eq, Subcommand)]
pub(crate) enum Command {
    /// Print the sandbox profile that would be loaded.
    PrintProfile,

    /// Run a command inside the sandbox.
    Run(RunArgs),
}

#[derive(Debug, PartialEq, Eq, Args)]
pub(crate) struct RunArgs {
    #[arg(
        long,
        help = "Print the final sandbox-exec command without executing it"
    )]
    pub(crate) dry_run: bool,

    #[arg(
        required = true,
        value_name = "COMMAND",
        trailing_var_arg = true,
        allow_hyphen_values = true
    )]
    pub(crate) command: Vec<OsString>,
}

pub(crate) fn parse() -> Cli {
    try_parse_from(env::args_os()).unwrap_or_else(|error| error.exit())
}

fn try_parse_from<I, T>(args: I) -> Result<Cli, clap::Error>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let cli = Cli::try_parse_from(args)?;
    match cli.command {
        Command::PrintProfile if !cli.allow_env.is_empty() => {
            return Err(Cli::command().error(
                clap::error::ErrorKind::ArgumentConflict,
                "the argument '--allow-env <NAME>' cannot be used with 'print-profile'",
            ));
        }
        Command::PrintProfile | Command::Run(_) => {}
    }

    Ok(cli)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::must;

    #[test]
    fn parses_repeated_allow_env_options() {
        let actual = must(try_parse_from([
            "seatbelt",
            "--allow-env",
            "TOKEN",
            "--allow-env",
            "_TOKEN_1",
            "run",
            "true",
        ]));

        let actual_names = actual
            .allow_env
            .iter()
            .map(EnvName::as_str)
            .collect::<Vec<_>>();
        assert_eq!(actual_names, vec!["TOKEN", "_TOKEN_1"]);
    }

    #[test]
    fn rejects_invalid_allow_env_options() {
        let result = try_parse_from(["seatbelt", "--allow-env", "1TOKEN", "run", "true"]);

        assert_eq!(
            result.err().map(|error| error.kind()),
            Some(clap::error::ErrorKind::ValueValidation)
        );
    }

    #[test]
    fn parses_repeated_allow_read_options() {
        let actual = must(try_parse_from([
            "seatbelt",
            "--allow-read",
            "docs",
            "--allow-read",
            "/opt/shared",
            "run",
            "true",
        ]));

        assert_eq!(
            actual.allow_read,
            vec![PathBuf::from("docs"), PathBuf::from("/opt/shared")]
        );
    }

    #[test]
    fn parses_repeated_allow_write_options() {
        let actual = must(try_parse_from([
            "seatbelt",
            "--allow-write",
            "dist",
            "--allow-write",
            "/opt/output",
            "run",
            "true",
        ]));

        assert_eq!(
            actual.allow_write,
            vec![PathBuf::from("dist"), PathBuf::from("/opt/output")]
        );
    }

    #[test]
    fn rejects_config_and_profile_together() {
        let args = [
            "seatbelt",
            "--config",
            "acme",
            "--profile",
            "raw.sb",
            "print-profile",
        ];

        let result = try_parse_from(args);

        assert_eq!(
            result.err().map(|error| error.kind()),
            Some(clap::error::ErrorKind::ArgumentConflict)
        );
    }

    #[test]
    fn parses_dry_run_on_run_subcommand() {
        let actual = must(try_parse_from(["seatbelt", "run", "--dry-run", "true"]));

        assert_eq!(
            actual.command,
            Command::Run(RunArgs {
                dry_run: true,
                command: vec![OsString::from("true")]
            })
        );
    }

    #[test]
    fn rejects_dry_run_on_print_profile_command() {
        let result = try_parse_from(["seatbelt", "--dry-run", "print-profile"]);

        assert_eq!(
            result.err().map(|error| error.kind()),
            Some(clap::error::ErrorKind::UnknownArgument)
        );
    }

    #[test]
    fn rejects_allow_env_on_print_profile_command() {
        let result = try_parse_from(["seatbelt", "--allow-env", "TOKEN", "print-profile"]);

        let error = result.err();
        assert_eq!(
            error.as_ref().map(clap::Error::kind),
            Some(clap::error::ErrorKind::ArgumentConflict)
        );
        assert!(error.is_some_and(|error| {
            error
                .to_string()
                .contains("the argument '--allow-env <NAME>' cannot be used with 'print-profile'")
        }));
    }

    #[test]
    fn parses_print_profile_with_config_and_allow_paths() {
        let actual = must(try_parse_from([
            "seatbelt",
            "--config",
            "acme",
            "--allow-read",
            "docs",
            "--allow-write",
            "dist",
            "print-profile",
        ]));

        assert_eq!(actual.allow_env, Vec::<EnvName>::new());
        assert_eq!(actual.config, Some(PathBuf::from("acme")));
        assert_eq!(actual.allow_read, vec![PathBuf::from("docs")]);
        assert_eq!(actual.allow_write, vec![PathBuf::from("dist")]);
        assert_eq!(actual.command, Command::PrintProfile);
    }
}
