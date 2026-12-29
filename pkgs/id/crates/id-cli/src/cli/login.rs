//! `id login` subcommand definitions: talk to an authorizer's login routes (#13710).

use clap::{ArgGroup, Args, Subcommand, ValueEnum};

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
    /// With `--device-key` and `--scope`, the challenge is a new-device enrolment instead: the
    /// bound key signs a challenge naming the new device's public key and the pseudo-login scope
    /// it requests, and nothing else is signed. The proof does not itself grant the scope.
    ///
    /// # Examples
    ///
    /// ```bash
    /// id login prove --server https://login.example --audience id-login --opaque alice
    /// id login prove --server https://login.example --audience id-login --opaque alice \
    ///     --device-key <64 hex digits> --scope world:alpha:read --scope world:alpha:post
    /// ```
    Prove(LoginProveArgs),
    /// Set up (or change) the password login for an OPAQUE account.
    ///
    /// Prompts for the password twice, runs OPAQUE registration with the authorizer and uploads
    /// this node's ID key wrapped under a key only the password can rebuild. The password and
    /// the unwrapped key never leave this machine. When the account is already bound to this
    /// node's key, the change is authorised by signing a password-replacement challenge, which
    /// must name the `--audience` you expect.
    ///
    /// # Examples
    ///
    /// ```bash
    /// id login register --server https://login.example --opaque alice
    /// id login register --server https://login.example --opaque alice --audience id-login
    /// ```
    Register(LoginRegisterArgs),
    /// Log in with a password and save the ID key the authorizer holds for the account.
    ///
    /// Prompts for the password once, runs an OPAQUE login and opens the wrapped ID key the
    /// server returns with a key only the password can rebuild. The password and the opened key
    /// never leave this machine. When the account is bound, the opened key must be the bound
    /// one. The key is written to the key file only if none exists; an existing different key
    /// is never replaced.
    ///
    /// # Examples
    ///
    /// ```bash
    /// id login unlock --server https://login.example --opaque alice
    /// id login unlock --server https://login.example --opaque alice --client --json
    /// ```
    Unlock(LoginUnlockArgs),
    /// Bind this node's ID key to a login account, after a password or OIDC login.
    ///
    /// With `--opaque`, prompts for the password once and runs an OPAQUE login. The wrapped key
    /// the account's password opens must be this node's ID key; any other refuses the
    /// enrolment.
    ///
    /// With `--oidc`, asks the authorizer to start a login with its OIDC provider
    /// (authorization code with PKCE), prints the provider's URL, and reads back the URL the
    /// browser was sent to after the login. Its `state` must be the one this login started;
    /// any other is refused before the code is sent. The account is the `(iss, sub)` pointer
    /// the provider's ID Token names.
    ///
    /// Either way, then signs the first `id/login-binding/v1` statement with this node's key
    /// and enrols it with the login's single-use session (`POST /login/session/bindings`). An
    /// account that is already bound is refused by the server: a login never replaces a
    /// binding.
    ///
    /// # Examples
    ///
    /// ```bash
    /// id login enrol --server https://login.example --opaque alice \
    ///     --recovery-commitment 5f1c…e2 --custody b-user-held
    /// id login enrol --server https://login.example --oidc --recovery-commitment 5f1c…e2
    /// ```
    Enrol(LoginEnrolArgs),
    /// Run a login authorizer: serve the login routes for one audience over HTTP.
    ///
    /// Keeps its binding and OPAQUE account database and its OPAQUE server secrets under
    /// `--dir`; the secrets file is created owner-only on first start and reused after, so
    /// passwords registered once keep working across restarts. With `--oidc-issuer`, also
    /// takes OIDC logins from that provider, whose endpoints are discovered at start; the
    /// client secret, if the provider issued one, is read from `--oidc-client-secret-file`.
    /// The listener speaks plain HTTP: clients accept it only on a loopback address, so put an
    /// HTTPS proxy in front of any other bind.
    ///
    /// # Examples
    ///
    /// ```bash
    /// id login serve --audience id-login
    /// id login serve --audience id-login --bind 127.0.0.1:8787 --dir /var/lib/id-login
    /// id login serve --audience id-login --oidc-issuer https://accounts.google.com \
    ///     --oidc-client-id 1234.apps.googleusercontent.com \
    ///     --oidc-redirect-uri https://login.example/callback \
    ///     --oidc-client-secret-file /etc/id-login/oidc-secret
    /// ```
    #[cfg(feature = "web")]
    Serve(LoginServeArgs),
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
    /// Prove a new-device enrolment for this device public key (64 hex digits) instead of a
    /// login.
    #[arg(long, value_name = "HEX", requires = "scope")]
    pub device_key: Option<String>,
    /// A pseudo-login scope entry the new device requests; repeat for several.
    #[arg(long, value_name = "ENTRY", requires = "device_key")]
    pub scope: Vec<String>,
}

/// The authorizer and OPAQUE account for `id login register`.
#[derive(Args, Debug)]
pub struct LoginRegisterArgs {
    /// The authorizer's base URL: https, or http on a loopback host.
    #[arg(long, value_name = "URL")]
    pub server: String,
    /// The OPAQUE (password) account identifier.
    #[arg(long, value_name = "ACCOUNT_ID")]
    pub opaque: String,
    /// The relying party a password-replacement challenge must name; needed once the account
    /// is bound.
    #[arg(long, value_name = "AUDIENCE")]
    pub audience: Option<String>,
    /// Wrap the client key instead of the server key.
    #[arg(long)]
    pub client: bool,
}

/// The authorizer and OPAQUE account for `id login unlock`.
#[derive(Args, Debug)]
pub struct LoginUnlockArgs {
    /// The authorizer's base URL: https, or http on a loopback host.
    #[arg(long, value_name = "URL")]
    pub server: String,
    /// The OPAQUE (password) account identifier.
    #[arg(long, value_name = "ACCOUNT_ID")]
    pub opaque: String,
    /// Save to the client key file instead of the server key file.
    #[arg(long)]
    pub client: bool,
}

/// Where and for whom `id login serve` runs.
#[derive(Args, Debug)]
pub struct LoginServeArgs {
    /// The address to listen on.
    #[arg(long, value_name = "ADDR", default_value = "127.0.0.1:8787")]
    pub bind: std::net::SocketAddr,
    /// The relying-party name every challenge names; clients refuse to sign any other.
    #[arg(long, value_name = "AUDIENCE")]
    pub audience: String,
    /// The directory holding the login database and the OPAQUE server secrets.
    #[arg(long, value_name = "DIR", default_value = ".id-login")]
    pub dir: std::path::PathBuf,
    /// Seconds a challenge, a pending login and a login session stay valid.
    #[arg(long, value_name = "SECONDS", default_value_t = 300)]
    pub ttl: u64,
    /// Also take OIDC logins from this provider (its exact issuer); its endpoints are
    /// discovered from `<ISSUER>/.well-known/openid-configuration` at start.
    #[arg(
        long,
        value_name = "ISSUER",
        requires_all = ["oidc_client_id", "oidc_redirect_uri"]
    )]
    pub oidc_issuer: Option<String>,
    /// The client id registered with the OIDC provider.
    #[arg(long, value_name = "CLIENT_ID", requires = "oidc_issuer")]
    pub oidc_client_id: Option<String>,
    /// The redirect URI registered with the OIDC provider.
    #[arg(long, value_name = "URI", requires = "oidc_issuer")]
    pub oidc_redirect_uri: Option<String>,
    /// A file holding the OIDC client secret, for providers that issue one. The secret is
    /// never taken on the command line.
    #[arg(long, value_name = "FILE", requires = "oidc_issuer")]
    pub oidc_client_secret_file: Option<std::path::PathBuf>,
    /// Seconds of clock skew allowed when checking an ID Token's times,
    /// at most 300.
    #[arg(
        long,
        value_name = "SECONDS",
        default_value_t = 60,
        value_parser = clap::value_parser!(u64).range(0..=300),
        requires = "oidc_issuer"
    )]
    pub oidc_leeway: u64,
}

/// The authorizer, login and statement fields for `id login enrol`.
#[derive(Args, Debug)]
#[command(group(
    ArgGroup::new("login")
        .required(true)
        .args(["opaque", "oidc"])
))]
pub struct LoginEnrolArgs {
    /// The authorizer's base URL: https, or http on a loopback host.
    #[arg(long, value_name = "URL")]
    pub server: String,
    /// Log in with this OPAQUE (password) account identifier.
    #[arg(long, value_name = "ACCOUNT_ID")]
    pub opaque: Option<String>,
    /// Log in with the authorizer's OIDC provider instead of a password.
    #[arg(long)]
    pub oidc: bool,
    /// SHA-256 of the identity's current recovery set, as 64 hex digits.
    #[arg(long, value_name = "HEX")]
    pub recovery_commitment: String,
    /// The custody profile the identity was set up under.
    #[arg(long, value_enum, default_value_t = LoginCustody::UserHeld)]
    pub custody: LoginCustody,
    /// Enrol the client key instead of the server key.
    #[arg(long)]
    pub client: bool,
}

/// A custody profile, by its statement token.
#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginCustody {
    /// (a) Service-held key.
    #[value(name = "a-service-held")]
    ServiceHeld,
    /// (b) User-held key.
    #[value(name = "b-user-held")]
    UserHeld,
    /// (c) Security-code recovery.
    #[value(name = "c-security-code")]
    SecurityCode,
    /// (d) Pseudo-login with scoped delegation.
    #[value(name = "d-pseudo-login")]
    PseudoLogin,
}
