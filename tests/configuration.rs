use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::PathBuf,
    process::{Command, Output},
};

use tempfile::TempDir;

struct Project {
    home: TempDir,
    root: PathBuf,
    default: PathBuf,
}

impl Project {
    fn new() -> Self {
        let home = tempfile::tempdir().expect("create isolated home");
        let root = home.path().join("project");
        let config = home.path().join(".config/seatbelt");
        fs::create_dir(&root).expect("create project");
        fs::create_dir_all(&config).expect("create config directory");
        Self {
            home,
            root,
            default: config.join("default.yaml"),
        }
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_seatbelt"));
        command
            .env_clear()
            .env("HOME", self.home.path())
            .env("PATH", self.home.path().join("bin"))
            .current_dir(&self.root);
        command
    }

    fn simulate_git_root(&self) {
        let bin = self.home.path().join("bin");
        fs::create_dir(&bin).expect("create bin directory");
        let git = bin.join("git");
        fs::write(&git, "#!/bin/sh\necho \"$HOME/project\"\n").expect("write Git stub");
        fs::set_permissions(git, fs::Permissions::from_mode(0o700)).expect("make stub executable");
    }
}

#[track_caller]
fn stdout(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("UTF-8 output")
}

#[test]
fn init_without_a_user_default_creates_a_minimal_policy() {
    let project = Project::new();

    let result = project.command().arg("init").output().expect("run init");

    assert!(result.status.success());
    assert_eq!(
        fs::read_to_string(project.root.join("sb.yaml")).expect("read sb.yaml"),
        "capabilities: []\n"
    );
    assert!(!project.default.exists());
}

#[test]
fn init_in_a_subdirectory_snapshots_the_user_default_at_the_git_root() {
    let project = Project::new();
    project.simulate_git_root();
    let nested = project.root.join("src");
    fs::create_dir(&nested).expect("create subdirectory");
    let yaml = "# My settings\ncapabilities: [git]\nallow:\n  env: [TOKEN]\n";
    fs::write(&project.default, yaml).expect("write default");

    let result = project
        .command()
        .current_dir(&nested)
        .arg("init")
        .output()
        .expect("run init");

    assert!(result.status.success());
    assert_eq!(
        fs::read_to_string(project.root.join("sb.yaml")).expect("read sb.yaml"),
        yaml
    );
    assert!(!nested.join("sb.yaml").exists());
}

#[test]
fn init_never_overwrites_a_project_config() {
    let project = Project::new();
    let path = project.root.join("sb.yaml");
    fs::write(&path, "capabilities: [cargo]\n").expect("write project config");

    let result = project.command().arg("init").output().expect("run init");

    assert!(!result.status.success());
    assert_eq!(
        fs::read_to_string(path).expect("read sb.yaml"),
        "capabilities: [cargo]\n"
    );
}

#[test]
fn init_does_not_copy_an_invalid_user_default() {
    let project = Project::new();
    fs::write(&project.default, "capabilities: [typo]\n").expect("write invalid default");

    let result = project.command().arg("init").output().expect("run init");

    assert!(!result.status.success());
    assert!(!project.root.join("sb.yaml").exists());
}

#[test]
fn nested_invocation_uses_root_config_not_subdirectory_or_user_defaults() {
    let project = Project::new();
    project.simulate_git_root();
    let nested = project.root.join("src");
    fs::create_dir(&nested).expect("create subdirectory");
    fs::create_dir(project.root.join("data")).expect("create data directory");
    fs::write(
        &project.default,
        "capabilities: [cargo]\nallow:\n  read: [missing]\n",
    )
    .expect("write default");
    fs::write(nested.join("sb.yaml"), "capabilities: [docker]\n").expect("write nested config");
    fs::write(
        project.root.join("sb.yaml"),
        "capabilities: [git]\nallow:\n  read: [data]\n",
    )
    .expect("write root config");

    let result = project
        .command()
        .current_dir(nested)
        .arg("print-profile")
        .output()
        .expect("print policy");

    let profile = stdout(result);
    assert!(profile.contains("/.gitconfig"));
    assert!(profile.contains("/project/data\""));
    assert!(!profile.contains("/.cargo"));
    assert!(!profile.contains("/.docker"));
}

#[test]
fn missing_project_file_uses_the_user_default_and_one_run_capabilities() {
    let project = Project::new();
    fs::write(&project.default, "capabilities: [git, git]\n").expect("write default");

    let result = project
        .command()
        .args(["--with", "ssh,python", "--with", "ssh", "print-profile"])
        .output()
        .expect("print policy");

    let profile = stdout(result);
    assert_eq!(profile.matches("/.gitconfig").count(), 1);
    assert_eq!(profile.matches("/known_hosts").count(), 1);
    assert!(profile.contains("/.cache/uv"));
    assert!(!project.root.join("sb.yaml").exists());
}

#[test]
fn capability_order_and_repetition_do_not_change_the_policy() {
    let project = Project::new();
    fs::write(
        project.root.join("sb.yaml"),
        "capabilities: [ssh, git, ssh]\n",
    )
    .expect("write project config");
    fs::write(
        project.root.join("ordered.yaml"),
        "capabilities: [git, ssh]\n",
    )
    .expect("write explicit config");

    let discovered = project
        .command()
        .arg("print-profile")
        .output()
        .expect("print policy");
    let explicit = project
        .command()
        .args(["--config", "ordered.yaml", "print-profile"])
        .output()
        .expect("print policy");

    assert_eq!(stdout(discovered), stdout(explicit));
}

#[test]
fn capabilities_can_be_listed_without_loading_a_project_configuration() {
    let project = Project::new();
    fs::write(project.root.join("sb.yaml"), "invalid: true\n").expect("write invalid config");

    let result = project
        .command()
        .arg("capabilities")
        .output()
        .expect("list capabilities");

    let names = stdout(result);
    assert!(names.lines().any(|name| name == "playwright-cli"));
    assert!(names.lines().any(|name| name == "keychain-read"));
    assert!(!names.contains(".sb"));
}

#[test]
fn explicit_path_takes_precedence_over_a_broken_project_file() {
    let project = Project::new();
    fs::write(project.root.join("sb.yaml"), "invalid: true\n").expect("write broken config");
    fs::write(project.root.join("custom.yaml"), "capabilities: [git]\n")
        .expect("write explicit config");

    let result = project
        .command()
        .args(["--config", "custom.yaml", "print-profile"])
        .output()
        .expect("print policy");

    assert!(stdout(result).contains("/.gitconfig"));
}

#[test]
fn missing_explicit_path_does_not_search_for_global_named_configs() {
    let project = Project::new();
    fs::write(&project.default, "capabilities: [git]\n").expect("write default");

    let result = project
        .command()
        .args(["--config", "default", "print-profile"])
        .output()
        .expect("print policy");

    assert!(!result.status.success());
}

#[test]
fn unknown_project_capability_is_an_error_not_a_fallback() {
    let project = Project::new();
    fs::write(&project.default, "capabilities: [docker]\n").expect("write default");
    fs::write(
        project.root.join("sb.yaml"),
        "capabilities: [unknown-tool]\n",
    )
    .expect("write project config");

    let result = project
        .command()
        .arg("print-profile")
        .output()
        .expect("print policy");

    let error = String::from_utf8_lossy(&result.stderr);
    assert!(!result.status.success());
    assert!(error.contains("sb.yaml"));
    assert!(error.contains("unknown-tool"));
}

#[test]
fn dangling_project_config_is_an_error_not_a_fallback() {
    let project = Project::new();
    symlink("missing.yaml", project.root.join("sb.yaml")).expect("create dangling link");

    let result = project
        .command()
        .arg("print-profile")
        .output()
        .expect("print policy");

    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("sb.yaml"));
}
