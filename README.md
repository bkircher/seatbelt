# Seatbelt

Seatbelt runs a command inside a macOS `sandbox-exec` profile. It is meant for
wrapping coding agents and other developer tools with an OS-level filesystem
policy that applies to the whole process tree.

## The problem Seatbelt solves

Agents usually come with a sandboxing mechanism. However, the process you start
is usually not sandboxed, and both the agent itself and its extensions have to
adhere to a calling convention in order to have tool calls sandboxed. As a
result, an agent can theoretically escape the sandbox fairly easily.

Example using pi:

```raw
pi Node.js process       unsandboxed
└─ outer shell           effectively just runs the wrapper
   └─ sandbox-exec
      └─ inner shell     sandboxed
         └─ node         sandboxed
            └─ curl      sandboxed
```

A typical Codex runtime looks like:

```raw
node codex.js                  unsandboxed launcher
└─ codex native binary         unsandboxed agent/core
   └─ /usr/bin/sandbox-exec    sandbox launcher
      └─ shell/tool command    sandboxed
         └─ child processes    sandboxed
```

A better approach is to have the sandboxing process start the agent, so the
agent and its child processes cannot escape.

This can even work as an outer layer around any agent's own sandbox:

```raw
seatbelt                         OS-level
└─ agent's built-in sandbox      if any
    └─ your agent's process tree
```

In addition, the outer sandbox must allow whatever the agent needs: API and
network access, configuration, credentials, logs, temporary directories,
sockets, etc. Any inner sandbox can only further restrict access; it cannot
grant permissions denied by the outer sandbox. This makes the outer sandbox the
baseline permission boundary.

## Usage

```bash
cd ~/my-project
seatbelt capabilities            # List built-in capabilities
seatbelt init                    # Optional: create sb.yaml for this project
seatbelt --with pi run pi        # Add a capability for one invocation
seatbelt print-profile           # Inspect the composed SBPL policy
```

## Configuration

**Review `sb.yaml` before running Seatbelt.** Seatbelt automatically applies
the file, even if it came from a checkout or was changed by an agent. It can
grant access outside the project or pass secrets to the command. An
[approval mechanism](docs/project-config-trust.md) is planned, not implemented.

`run` and `print-profile` select **one** configuration, in order:

1. An explicit `--config PATH`, if supplied.
2. `sb.yaml` at the Git worktree root, or in the current directory outside Git.
3. `~/.config/seatbelt/default.yaml`.
4. The built-in baseline, with no optional capabilities.

There is no merging. A malformed or unreadable file is an error, not a reason
to try the next file. `seatbelt init` creates the project's `sb.yaml` from the
current user default or, if absent, `capabilities: []`. It never overwrites an
existing file. Later changes to the default do not affect that project.
To keep this file local, add `/sb.yaml` to your personal Git excludes.

For example, to run Pi with Git and Python, edit `sb.yaml`:

```yaml
capabilities: [pi, git, python]

allow:
  env: [FIGMA_PAT]
  read: [~/src/shared]
  write: [../project-output]
```

YAML paths are relative to the project root, even when running from a
subdirectory. `~` expands to the user's home. Paths must already exist; broad
directories such as `/`, `/Users`, `$HOME`, and `$HOME/src` are rejected.
Environment entries name variables to pass through, not values to store.

Use `--with git,ssh`, `--allow-read PATH`, `--allow-write PATH`, and
`--allow-env NAME` to add permissions for a single run. CLI paths are relative
to the current directory. `seatbelt run --dry-run ...` prints the final command,
including the values of forwarded environment variables.

### Capabilities

The baseline includes the macOS runtime, writable project and temporary space,
cache access, and networking. Capabilities are named sets of permissions for
the **entire process tree**, not restrictions to a particular executable.
Order and duplicates do not matter. For example:

- `git` reads Git settings. `ssh` reads SSH client configuration and known hosts
  and forwards `SSH_AUTH_SOCK` when set.
- `gh` reads GitHub CLI configuration, which may contain plaintext tokens.
  Add `keychain-read` for Keychain-backed credentials. `keychain` grants broader
  read/write access for tools such as `pup` and `pas-cli`.
- `docker` enables Docker configuration and daemon socket access. `azure-cli`
  and `kubectl` lift restrictions on known installations, not on credentials.

For a custom policy, `--profile PATH` selects a raw
[SBPL](https://reverse.put.as/wp-content/uploads/2011/09/Apple-Sandbox-Guide-v1.0.pdf)
profile instead of discovery and the built-in policy. It cannot be combined
with `--with` or `--config`.

### Migrating from named configs

Replace `profiles:` with `capabilities:` in your user default or project file.
Omit `base.sb`, `project.sb`, and `no-*.sb`. Use names such as `git` instead of
`tools/git.sb` and `pi` instead of `agents/pi.sb`. Opt in to Keychain access
separately. Keep any `allow:` entries you need. See the
[example user default](configs/default.yaml). `--config` now takes a file path,
not a name looked up in the user configuration directory.

## Notes

- Seatbelt is an outer sandbox. It can be used alongside an agent's built-in
  sandbox; the effective access is the intersection of both policies.
- Run it from a project directory. Seatbelt refuses to run from `$HOME` (and
  other too broad paths) because that would expose everything in it, defeating
  the purpose.
- Network access is not a domain-aware firewall. Profiles can deny or broadly
  allow networking, but host-level policy needs a proxy or another tool.
- macOS only. `sandbox-exec` is deprecated by Apple, but it is still shipped and
  receives security fixes in current macOS releases.

## Install

```bash
cargo build --release
make install
```

`make install` installs the binary in `~/bin`. The built-in policies are
embedded in the binary. Installation and removal leave your configuration
files untouched.

## References

- `man sandbox-exec`, `man sandbox`, `man sandbox_init`, and `man sandboxd`
- Chromium's macOS sandbox documentation:
  <https://chromium.googlesource.com/chromium/src/+/HEAD/sandbox/mac/README.md>
- Prior art: <https://github.com/CJHwong/agent-seatbelt>
