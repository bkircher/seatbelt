use clap::ValueEnum;
use serde::Deserialize;

/// Configuration and CLI names refer to built-ins, never to paths in a checkout.
/// Declaration order determines composition order, not the order in the YAML.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Capability {
    Astro,
    AzureCli,
    Cargo,
    Cf,
    Curl,
    Docker,
    Dprint,
    Gh,
    Git,
    Homebrew,
    Keychain,
    KeychainRead,
    Kubectl,
    Mix,
    Node,
    Nvim,
    Open,
    PasCli,
    Pi,
    Plannotator,
    PlaywrightCli,
    Pnpm,
    Postgres,
    Pup,
    Python,
    SnykCli,
    Sonar,
    Ssh,
    Terraform,
    Texmf,
}

impl Capability {
    pub(crate) fn profile(self) -> &'static str {
        match self {
            // These capabilities lift a baseline restriction without granting
            // access to any additional credentials or configuration.
            Self::AzureCli | Self::Kubectl => "",
            Self::Astro => include_str!("../profiles/tools/astro.sb"),
            Self::Cargo => include_str!("../profiles/tools/cargo.sb"),
            Self::Cf => include_str!("../profiles/tools/cf.sb"),
            Self::Curl => include_str!("../profiles/tools/curl.sb"),
            Self::Docker => include_str!("../profiles/tools/docker.sb"),
            Self::Dprint => include_str!("../profiles/tools/dprint.sb"),
            Self::Gh => include_str!("../profiles/tools/gh.sb"),
            Self::Git => include_str!("../profiles/tools/git.sb"),
            Self::Homebrew => include_str!("../profiles/homebrew.sb"),
            Self::Keychain => include_str!("../profiles/keychain.sb"),
            Self::KeychainRead => include_str!("../profiles/keychain-read.sb"),
            Self::Mix => include_str!("../profiles/tools/mix.sb"),
            Self::Node => include_str!("../profiles/tools/node.sb"),
            Self::Nvim => include_str!("../profiles/tools/nvim.sb"),
            Self::Open => include_str!("../profiles/tools/open.sb"),
            Self::PasCli => include_str!("../profiles/tools/pas-cli.sb"),
            Self::Pi => include_str!("../profiles/agents/pi.sb"),
            Self::Plannotator => include_str!("../profiles/tools/plannotator.sb"),
            Self::PlaywrightCli => include_str!("../profiles/tools/playwright-cli.sb"),
            Self::Pnpm => include_str!("../profiles/tools/pnpm.sb"),
            Self::Postgres => include_str!("../profiles/tools/postgres.sb"),
            Self::Pup => include_str!("../profiles/tools/pup.sb"),
            Self::Python => include_str!("../profiles/tools/python.sb"),
            Self::SnykCli => include_str!("../profiles/tools/snyk-cli.sb"),
            Self::Sonar => include_str!("../profiles/tools/sonar.sb"),
            Self::Ssh => include_str!("../profiles/tools/ssh.sb"),
            Self::Terraform => include_str!("../profiles/tools/terraform.sb"),
            Self::Texmf => include_str!("../profiles/tools/texmf.sb"),
        }
    }
}
