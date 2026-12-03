//! `id login` subcommand definitions: talk to an authorizer's login routes (#13710).

use clap::{ArgGroup, Args, Subcommand};

/// Subcommands for `id login`.
#[derive(Subcommand, Debug)]
pub enum LoginCommand {
    /// Read the ID key currently bound to one login account at an authorizer.
    ///
    /// Read-only: sends `GET /login/bindings` and prints the binding, or says the account is
    /// unbound. Nothing is signed and no session is opened.
    ///
    /// # Examples
    ///
    /// ```bash
    /// id login binding --server https://login.example --opaque alice
    /// id login binding --server https://login.example \
    ///     --oidc-issuer https://accounts.google.com --oidc-subject 1234 --json
    /// ```
    Binding(LoginBindingArgs),
}

/// The authorizer and account for `id login binding`.
#[derive(Args, Debug)]
#[command(group(
    ArgGroup::new("account")
        .required(true)
        .args(["opaque", "oidc_issuer"])
))]
pub struct LoginBindingArgs {
    /// The authorizer's base URL: https, or http on a loopback host.
    #[arg(long, value_name = "URL")]
    pub server: String,
    /// An OPAQUE (password) account identifier.
    #[arg(long, value_name = "ACCOUNT_ID")]
    pub opaque: Option<String>,
    /// An OIDC account's issuer (`iss`); needs `--oidc-subject`.
    #[arg(long, value_name = "ISSUER", requires = "oidc_subject")]
    pub oidc_issuer: Option<String>,
    /// An OIDC account's subject (`sub`); only its hash is sent.
    #[arg(long, value_name = "SUBJECT", requires = "oidc_issuer")]
    pub oidc_subject: Option<String>,
}
