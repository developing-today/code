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
    /// Prove to an authorizer that this node's ID key is the one bound to a login account.
    ///
    /// Asks for a fresh login challenge (`POST /login/challenges`), signs it with the local ID
    /// key and sends the answer back (`POST /login/challenges/verify`). The challenge is signed
    /// only if it is a login challenge for the named account and the `--audience` you expect,
    /// so a server cannot pass on another relying party's challenge. Nothing is enrolled or
    /// changed; the key never leaves this machine.
    ///
    /// # Examples
    ///
    /// ```bash
    /// id login prove --server https://login.example --audience id-login --opaque alice
    /// ```
    Prove(LoginProveArgs),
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

/// The authorizer, account and expected audience for `id login prove`.
#[derive(Args, Debug)]
pub struct LoginProveArgs {
    /// The authorizer and the account to prove.
    #[command(flatten)]
    pub target: LoginBindingArgs,
    /// The relying party the challenge must name; any other is refused unsigned.
    #[arg(long, value_name = "AUDIENCE")]
    pub audience: String,
    /// Sign with the client key instead of the server key.
    #[arg(long)]
    pub client: bool,
}
