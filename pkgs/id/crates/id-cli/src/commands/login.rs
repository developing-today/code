//! `id login`: talk to an authorizer's login routes over HTTP (#13710).
//!
//! The command builds a [`LoginRequest`], sends it with
//! [`LoginHttpClient`] (the canonical CBOR wire the server decodes) and
//! prints the answer. The client blocks, so it runs off the async
//! runtime's workers.

use anyhow::{Context as _, Result, anyhow, bail};
use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_core::key_envelope::MIN_PASSPHRASE_BYTES;
use id_core::login_binding::{
    AuthAccount, BindingAuthority, BindingStatement, Challenge, ChallengePurpose, CustodyProfile,
    SignedBinding, StoredBinding, VerifiedChallenge,
};
use id_core::opaque_login::{
    OFFLINE_GUESSING_DISCLOSURE, client_login_start, client_registration_start,
};
use id_store::LoginHttpClient;
use id_store::login_authorizer::{LoginRequest, LoginResponse};
use id_store::store::{load_or_create_keypair, write_private_file};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::cli::login::{
    LoginBindingArgs, LoginCommand, LoginCustody, LoginEnrolArgs, LoginRegisterArgs,
    LoginUnlockArgs,
};
use crate::{CLIENT_KEY_FILE, KEY_FILE};

/// Run an `id login` command.
///
/// # Errors
///
/// A bad account or server URL, a failed request, or an answer that is
/// not the route's response.
pub async fn cmd_login(command: LoginCommand, json: bool) -> Result<()> {
    match command {
        LoginCommand::Binding(args) => {
            let binding = read_binding(&args).await?;
            println!("{}", render_binding(binding.as_ref(), json));
            Ok(())
        }
        LoginCommand::Prove(args) => {
            let path = if args.client {
                CLIENT_KEY_FILE
            } else {
                KEY_FILE
            };
            let secret = load_or_create_keypair(path).await?;
            let key = SigningKey::from_bytes(&secret.to_bytes());
            let purpose = prove_purpose(args.device_key.as_deref(), &args.scope)?;
            let verified = prove(&args.target, &args.audience, key, purpose).await?;
            println!("{}", render_verified(&verified, json));
            Ok(())
        }
        LoginCommand::Register(args) => {
            let path = if args.client {
                CLIENT_KEY_FILE
            } else {
                KEY_FILE
            };
            let secret = load_or_create_keypair(path).await?;
            let key = SigningKey::from_bytes(&secret.to_bytes());
            eprintln!("{OFFLINE_GUESSING_DISCLOSURE}");
            let password = prompt_new_password()?;
            let replaced = register(&args, password.as_bytes(), key).await?;
            let account = format!("opaque:{}", args.opaque);
            if json {
                println!("{}", json!({ "account": account, "replaced": replaced }));
            } else if replaced {
                println!("password replaced account={account}");
            } else {
                println!("registered account={account}");
            }
            Ok(())
        }
        LoginCommand::Unlock(args) => {
            let path = if args.client {
                CLIENT_KEY_FILE
            } else {
                KEY_FILE
            };
            let password = Zeroizing::new(rpassword::prompt_password("Login password: ")?);
            let unlocked = unlock(&args, password.as_bytes()).await?;
            let saved = save_unlocked(path, &unlocked.key).await?;
            println!(
                "{}",
                render_unlocked(&args.opaque, &unlocked, saved, path, json)
            );
            Ok(())
        }
        LoginCommand::Enrol(args) => {
            let path = if args.client {
                CLIENT_KEY_FILE
            } else {
                KEY_FILE
            };
            let secret = load_or_create_keypair(path).await?;
            let key = SigningKey::from_bytes(&secret.to_bytes());
            let stored = if args.oidc {
                enrol_oidc(&args, key, prompt_redirect).await?
            } else {
                let password = Zeroizing::new(rpassword::prompt_password("Login password: ")?);
                enrol(&args, password.as_bytes(), key).await?
            };
            println!("{}", render_binding(Some(&stored), json));
            Ok(())
        }
        #[cfg(feature = "web")]
        LoginCommand::Serve(args) => serve(&args).await,
    }
}

/// File name of the login database under `id login serve --dir`.
#[cfg(feature = "web")]
pub const LOGIN_DATABASE_FILE: &str = "login.redb";

/// File name of the OPAQUE server secrets under `id login serve --dir`.
#[cfg(feature = "web")]
pub const OPAQUE_SECRETS_FILE: &str = "opaque-server.key";

/// Run a login authorizer until the listener fails.
///
/// # Errors
///
/// As [`open_authorizer`], or the address cannot be bound.
#[cfg(feature = "web")]
pub async fn serve(args: &crate::cli::login::LoginServeArgs) -> Result<()> {
    let oidc = oidc_settings(args).await?;
    let provider = oidc
        .as_ref()
        .map(|oidc| format!("{} (redirecting to {})", oidc.issuer, oidc.redirect_uri));
    let authorizer = open_authorizer(&args.dir, &args.audience, args.ttl, oidc).await?;
    let listener = tokio::net::TcpListener::bind(args.bind)
        .await
        .with_context(|| format!("could not listen on {}", args.bind))?;
    let address = listener.local_addr()?;
    eprintln!(
        "login authorizer for audience {} on http://{address}",
        args.audience
    );
    if let Some(provider) = provider {
        eprintln!("OIDC logins with {provider}");
    }
    if !address.ip().is_loopback() {
        eprintln!("this listener is plain HTTP; serve it to clients through an HTTPS proxy");
    }
    axum::serve(
        listener,
        id_web::login_router(std::sync::Arc::new(authorizer)),
    )
    .await
    .context("login listener failed")
}

/// The OIDC provider `id login serve` takes logins from.
#[cfg(feature = "web")]
pub struct OidcSettings {
    /// The provider's exact issuer; its endpoints are discovered from it.
    pub issuer: String,
    /// The client id registered with the provider.
    pub client_id: String,
    /// The redirect URI registered with the provider.
    pub redirect_uri: String,
    /// The client secret, for providers that issue one.
    pub client_secret: Option<Zeroizing<String>>,
    /// Seconds of clock skew allowed on an ID Token's times.
    pub leeway_secs: u64,
}

#[cfg(feature = "web")]
impl std::fmt::Debug for OidcSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OidcSettings")
            .field("issuer", &self.issuer)
            .field("client_id", &self.client_id)
            .field("redirect_uri", &self.redirect_uri)
            .field(
                "client_secret",
                &self.client_secret.as_ref().map(|_secret| ".."),
            )
            .field("leeway_secs", &self.leeway_secs)
            .finish()
    }
}

/// The OIDC settings `args` asks for, with the client secret read from
/// its file (one line; surrounding whitespace is dropped).
///
/// # Errors
///
/// The secret file cannot be read, is not UTF-8 or holds no secret.
#[cfg(feature = "web")]
pub async fn oidc_settings(
    args: &crate::cli::login::LoginServeArgs,
) -> Result<Option<OidcSettings>> {
    let (Some(issuer), Some(client_id), Some(redirect_uri)) = (
        args.oidc_issuer.as_ref(),
        args.oidc_client_id.as_ref(),
        args.oidc_redirect_uri.as_ref(),
    ) else {
        return Ok(None);
    };
    let client_secret = match &args.oidc_client_secret_file {
        None => None,
        Some(path) => {
            let text = Zeroizing::new(
                tokio::fs::read_to_string(path)
                    .await
                    .with_context(|| format!("could not read {}", path.display()))?,
            );
            let secret = text.trim();
            if secret.is_empty() {
                bail!("{} holds no OIDC client secret", path.display());
            }
            Some(Zeroizing::new(secret.to_owned()))
        }
    };
    Ok(Some(OidcSettings {
        issuer: issuer.clone(),
        client_id: client_id.clone(),
        redirect_uri: redirect_uri.clone(),
        client_secret,
        leeway_secs: args.oidc_leeway,
    }))
}

/// The authorizer `id login serve` runs.
///
/// Bindings and OPAQUE accounts live in `dir`'s login database, OPAQUE
/// logins use the secrets in `dir` (created owner-only on first use),
/// and challenges name `audience`. With `oidc`, it also takes OIDC
/// logins with that provider, whose endpoints are discovered first.
///
/// # Errors
///
/// The directory, database or secrets cannot be opened or created, the
/// secrets do not decode, `audience` or `ttl_secs` is refused, or the
/// OIDC provider's discovery fails or its configuration is refused.
#[cfg(feature = "web")]
pub async fn open_authorizer(
    dir: &std::path::Path,
    audience: &str,
    ttl_secs: u64,
    oidc: Option<OidcSettings>,
) -> Result<id_store::login_authorizer::LoginAuthorizer> {
    use id_store::login_authorizer::LoginAuthorizer;
    use id_store::login_binding::LoginBindingStore;
    use id_store::opaque_accounts::OpaqueAccountStore;

    tokio::fs::create_dir_all(dir)
        .await
        .with_context(|| format!("could not create {}", dir.display()))?;
    let server = load_or_create_opaque_server(&dir.join(OPAQUE_SECRETS_FILE)).await?;
    let path = dir.join(LOGIN_DATABASE_FILE);
    let database = tokio::task::spawn_blocking(move || redb::Database::create(&path))
        .await
        .context("login database task failed")?
        .context("could not open the login database")?;
    let database = std::sync::Arc::new(database);
    let store = LoginBindingStore::new(std::sync::Arc::clone(&database))?;
    let accounts = OpaqueAccountStore::new(database)?;
    let authorizer = LoginAuthorizer::new(store, audience, ttl_secs)?.with_opaque(server, accounts);
    let Some(oidc) = oidc else {
        return Ok(authorizer);
    };
    // Discovery is a blocking HTTPS fetch.
    let (config, provider) = tokio::task::spawn_blocking(move || {
        id_store::oidc_http::HttpOidcProvider::discover(
            &oidc.issuer,
            &oidc.client_id,
            oidc.client_secret
                .as_ref()
                .map(|secret| secret.as_str().to_owned()),
            &oidc.redirect_uri,
            oidc.leeway_secs,
        )
    })
    .await
    .context("OIDC discovery task failed")?
    .context("could not set up OIDC logins")?;
    authorizer.with_oidc(config, Box::new(provider))
}

/// The OPAQUE server secrets at `path`, generated and written
/// owner-only if the file does not exist. An existing file is never
/// replaced.
#[cfg(feature = "web")]
async fn load_or_create_opaque_server(
    path: &std::path::Path,
) -> Result<id_core::opaque_login::OpaqueServer> {
    use id_core::opaque_login::OpaqueServer;

    let text = path
        .to_str()
        .ok_or_else(|| anyhow!("{} is not valid UTF-8", path.display()))?;
    match tokio::fs::read(path).await {
        Ok(bytes) => {
            let bytes = Zeroizing::new(bytes);
            OpaqueServer::from_secret_bytes(&bytes)
                .map_err(|err| anyhow!("{}: {err}", path.display()))
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let server = OpaqueServer::generate();
            write_private_file(text, &server.to_secret_bytes())
                .await
                .with_context(|| format!("could not write {}", path.display()))?;
            Ok(server)
        }
        Err(err) => Err(anyhow!(err).context(format!("could not read {}", path.display()))),
    }
}

/// The ID key an OPAQUE login opened.
pub struct UnlockedKey {
    /// The opened ID signing key.
    pub key: SigningKey,
    /// Whether the account is bound (to this key; any other is refused).
    pub bound: bool,
}

impl std::fmt::Debug for UnlockedKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UnlockedKey")
            .field("bound", &self.bound)
            .finish_non_exhaustive()
    }
}

/// Log in to the OPAQUE account with `password` and open the ID key
/// the server holds for it, wrapped under the login's export key.
///
/// The login's single-use session is not used: unlocking enrols
/// nothing. When the account is bound, the opened key must be the
/// bound one.
///
/// # Errors
///
/// A bad account or server, a failed request (a wrong password fails
/// the login), a wrapped key that does not open, or an opened key that
/// is not the account's bound key.
pub async fn unlock(args: &LoginUnlockArgs, password: &[u8]) -> Result<UnlockedKey> {
    let account = AuthAccount::opaque(&args.opaque).map_err(|err| anyhow!("--opaque: {err}"))?;
    let server = args.server.clone();
    let password = Zeroizing::new(password.to_vec());
    tokio::task::spawn_blocking(move || {
        let client = LoginHttpClient::new(&server)?;
        let (_session, key) = opaque_login(&client, &account, &password)?;
        let LoginResponse::CurrentBinding(binding) =
            client.call(&LoginRequest::Read { account })?
        else {
            bail!("login server answered a binding read with another response");
        };
        let bound = check_unlocked(binding.as_ref(), &key)?;
        Ok(UnlockedKey { key, bound })
    })
    .await
    .context("login request task failed")?
}

/// Run an OPAQUE login for `account` and open the wrapped ID key the
/// server returns: the login's single-use session and the opened key.
/// Blocks.
fn opaque_login(
    client: &LoginHttpClient,
    account: &AuthAccount,
    password: &[u8],
) -> Result<(String, SigningKey)> {
    let (request, pending) = client_login_start(password)
        .map_err(|err| anyhow!("could not start the OPAQUE login: {err}"))?;
    let LoginResponse::OpaqueLoginStarted { handle, response } =
        client.call(&LoginRequest::OpaqueLoginStart {
            account: account.clone(),
            request,
        })?
    else {
        bail!("login server answered a login start with another response");
    };
    let (finalization, unwrapper) = pending
        .finish(password, &response)
        .map_err(|err| anyhow!("the OPAQUE login failed: {err}"))?;
    let LoginResponse::OpaqueLoggedIn {
        session,
        wrapped_id_key,
    } = client.call(&LoginRequest::OpaqueLoginFinish {
        handle,
        finalization,
    })?
    else {
        bail!("login server answered a login finish with another response");
    };
    let key = unwrapper
        .unwrap_id_key(&wrapped_id_key)
        .map_err(|err| anyhow!("could not open the wrapped ID key: {err}"))?;
    Ok((session, key))
}

/// Log in to the OPAQUE account with `password` and enrol the first
/// binding of `key` to it with the login's session.
///
/// The key the password opens must be `key`, so the binding never names
/// a key other than the one the server holds wrapped for the account.
///
/// # Errors
///
/// A bad account, server or `--recovery-commitment`, a failed login, an
/// opened key that is not `key`, or a refused enrolment (the account is
/// already bound).
pub async fn enrol(
    args: &LoginEnrolArgs,
    password: &[u8],
    key: SigningKey,
) -> Result<StoredBinding> {
    let Some(opaque) = args.opaque.as_deref() else {
        bail!("a password enrolment needs --opaque");
    };
    let account = AuthAccount::opaque(opaque).map_err(|err| anyhow!("--opaque: {err}"))?;
    let recovery_commitment = parse_commitment(&args.recovery_commitment)?;
    let statement = BindingStatement {
        id_public_key: key.verifying_key().to_bytes(),
        account: account.clone(),
        custody: custody_profile(args.custody),
        recovery_commitment,
        generation: 1,
        prev: None,
    };
    let signed = SignedBinding::enrol(statement, &key)
        .map_err(|err| anyhow!("could not sign the binding: {err}"))?;
    let server = args.server.clone();
    let password = Zeroizing::new(password.to_vec());
    tokio::task::spawn_blocking(move || {
        let client = LoginHttpClient::new(&server)?;
        let (session, opened) = opaque_login(&client, &account, &password)?;
        if opened.verifying_key() != key.verifying_key() {
            bail!(
                "this account's password opens a different ID key than this node's; nothing \
                 was enrolled"
            );
        }
        let expected = signed.statement.clone();
        let LoginResponse::Binding(stored) =
            client.call(&LoginRequest::EnrolWithSession { session, signed })?
        else {
            bail!("login server answered an enrolment with another response");
        };
        if stored.statement != expected {
            bail!("login server stored a different binding than the one signed");
        }
        Ok(stored)
    })
    .await
    .context("login request task failed")?
}

/// Bind `key` as the first binding of the account an OIDC login authenticates.
///
/// Starts the login, hands the provider's authorization URL to `redirect`
/// (which answers with the URL the browser was sent back to), finishes the
/// login with its code, then signs and enrols the statement with the
/// login's single-use session.
///
/// # Errors
///
/// A bad recovery commitment (before anything is sent), an
/// authorization URL that is not https (or http on a loopback host),
/// a returned URL for another login, a provider error or no code in
/// it, a failed request (the server refuses a bound account), or a
/// stored binding other than the one signed.
pub async fn enrol_oidc(
    args: &LoginEnrolArgs,
    key: SigningKey,
    redirect: impl FnOnce(&str) -> Result<String> + Send + 'static,
) -> Result<StoredBinding> {
    let recovery_commitment = parse_commitment(&args.recovery_commitment)?;
    let custody = custody_profile(args.custody);
    let server = args.server.clone();
    tokio::task::spawn_blocking(move || {
        let client = LoginHttpClient::new(&server)?;
        let LoginResponse::OidcLoginStarted {
            authorization_url,
            state,
        } = client.call(&LoginRequest::OidcLoginStart)?
        else {
            bail!("login server answered an OIDC start with another response");
        };
        if !secure_url(&authorization_url) {
            bail!(
                "login server sent an authorization URL that is not https (or http on a \
                 loopback host); nothing was opened"
            );
        }
        let returned = redirect(&authorization_url)?;
        let code = redirect_code(&returned, &state)?;
        let LoginResponse::OidcLoggedIn { session, account } =
            client.call(&LoginRequest::OidcLoginFinish { state, code })?
        else {
            bail!("login server answered an OIDC finish with another response");
        };
        let statement = BindingStatement {
            id_public_key: key.verifying_key().to_bytes(),
            account,
            custody,
            recovery_commitment,
            generation: 1,
            prev: None,
        };
        let signed = SignedBinding::enrol(statement, &key)
            .map_err(|err| anyhow!("could not sign the binding: {err}"))?;
        let expected = signed.statement.clone();
        let LoginResponse::Binding(stored) =
            client.call(&LoginRequest::EnrolWithSession { session, signed })?
        else {
            bail!("login server answered an enrolment with another response");
        };
        if stored.statement != expected {
            bail!("login server stored a different binding than the one signed");
        }
        Ok(stored)
    })
    .await
    .context("login request task failed")?
}

/// Show the provider's authorization URL and read back the URL the
/// browser was sent to after the login.
fn prompt_redirect(authorization_url: &str) -> Result<String> {
    use std::io::Write as _;
    eprintln!("Open this URL in a browser and log in:\n\n  {authorization_url}\n");
    eprint!("Then paste the full URL the browser was sent back to: ");
    std::io::stderr().flush()?;
    let mut line = String::new();
    std::io::stdin()
        .read_line(&mut line)
        .context("could not read the returned URL")?;
    Ok(line.trim().to_owned())
}

/// Whether `url` is https, or plain http on a loopback host.
fn secure_url(url: &str) -> bool {
    if url.starts_with("https://") {
        return true;
    }
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host.rsplit_once('@').map_or(host, |(_user, host)| host);
    let host = if let Some(inner) = host.strip_prefix('[') {
        inner
            .split_once(']')
            .map_or(inner, |(address, _port)| address)
    } else {
        host.split(':').next().unwrap_or_default()
    };
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

/// The authorization code in the URL (or bare query) the browser was
/// sent back to, refusing one whose `state` is not `state`.
///
/// # Errors
///
/// The provider's `error` answer, a `state` for another login, no
/// code, or a malformed %-escape.
fn redirect_code(returned: &str, state: &str) -> Result<String> {
    let query = returned
        .split_once('?')
        .map_or(returned, |(_url, query)| query);
    let query = query
        .split_once('#')
        .map_or(query, |(query, _fragment)| query);
    let (mut code, mut returned_state, mut error) = (None, None, None);
    for pair in query.split('&') {
        let Some((name, value)) = pair.split_once('=') else {
            continue;
        };
        match name {
            "code" => code = Some(percent_decode(value)?),
            "state" => returned_state = Some(percent_decode(value)?),
            "error" => error = Some(percent_decode(value)?),
            _ => {}
        }
    }
    if let Some(error) = error {
        bail!("the provider refused the login: {error}");
    }
    if returned_state.as_deref() != Some(state) {
        bail!("the returned URL is for another login (its state does not match); nothing was sent");
    }
    code.filter(|code| !code.is_empty())
        .ok_or_else(|| anyhow!("the returned URL has no authorization code"))
}

/// Decode a query value's %-escapes and `+` spaces.
fn percent_decode(text: &str) -> Result<String> {
    let digit = |byte: Option<u8>| byte.and_then(|byte| char::from(byte).to_digit(16));
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        match byte {
            b'+' => out.push(b' '),
            b'%' => {
                let (Some(high), Some(low)) = (digit(bytes.next()), digit(bytes.next())) else {
                    bail!("a malformed %-escape in the returned URL");
                };
                out.push(u8::try_from(high * 16 + low)?);
            }
            byte => out.push(byte),
        }
    }
    String::from_utf8(out).map_err(|_err| anyhow!("the returned URL is not UTF-8"))
}

/// What `id login prove` asks to sign: a login, or a new-device
/// enrolment for `device_key` naming the requested `scope`.
///
/// # Errors
///
/// A device key that is not 32 bytes of hex or not a valid Ed25519
/// public key, or a device key without a scope.
fn prove_purpose(device_key: Option<&str>, scope: &[String]) -> Result<ChallengePurpose> {
    let Some(device_key) = device_key else {
        if !scope.is_empty() {
            bail!("--scope needs --device-key");
        }
        return Ok(ChallengePurpose::LoginAcceptance);
    };
    if scope.is_empty() {
        bail!("--device-key needs at least one --scope");
    }
    let bytes = crate::commands::tag::hex_decode(device_key)
        .map_err(|err| anyhow!("--device-key: {err}"))?;
    let device_key: [u8; 32] = bytes
        .try_into()
        .map_err(|_bytes| anyhow!("--device-key must be 32 bytes (64 hex digits)"))?;
    ed25519_dalek::VerifyingKey::from_bytes(&device_key)
        .map_err(|_err| anyhow!("--device-key is not an Ed25519 public key"))?;
    Ok(ChallengePurpose::DeviceEnrolment {
        device_key,
        scope: scope.to_vec(),
    })
}

/// A 32-byte recovery commitment from 64 hex digits.
fn parse_commitment(text: &str) -> Result<[u8; 32]> {
    let bytes = crate::commands::tag::hex_decode(text)
        .map_err(|err| anyhow!("--recovery-commitment: {err}"))?;
    bytes
        .try_into()
        .map_err(|_bytes| anyhow!("--recovery-commitment must be 32 bytes (64 hex digits)"))
}

const fn custody_profile(custody: LoginCustody) -> CustodyProfile {
    match custody {
        LoginCustody::ServiceHeld => CustodyProfile::ServiceHeld,
        LoginCustody::UserHeld => CustodyProfile::UserHeld,
        LoginCustody::SecurityCode => CustodyProfile::SecurityCode,
        LoginCustody::PseudoLogin => CustodyProfile::PseudoLogin,
    }
}

/// Whether the account is bound, refusing an opened key that is not
/// the bound one.
///
/// # Errors
///
/// The account is bound to another key.
pub fn check_unlocked(binding: Option<&StoredBinding>, key: &SigningKey) -> Result<bool> {
    match binding {
        None => Ok(false),
        Some(binding) if binding.statement.id_public_key == key.verifying_key().to_bytes() => {
            Ok(true)
        }
        Some(_) => bail!(
            "the key the server returned is not the account's bound ID key; nothing was saved"
        ),
    }
}

/// Write `key` to `path` if no key file exists. Returns `false` when
/// the same key is already there.
///
/// # Errors
///
/// A different key is already at `path` (it is never replaced), or the
/// file cannot be read or written.
pub async fn save_unlocked(path: &str, key: &SigningKey) -> Result<bool> {
    match write_private_file(path, &key.to_bytes()).await {
        Ok(()) => Ok(true),
        Err(err)
            if err
                .downcast_ref::<std::io::Error>()
                .is_some_and(|err| err.kind() == std::io::ErrorKind::AlreadyExists) =>
        {
            let existing = load_or_create_keypair(path).await?;
            if existing.to_bytes() == key.to_bytes() {
                Ok(false)
            } else {
                bail!("a different ID key is already at {path}; refusing to replace it")
            }
        }
        Err(err) => Err(err.context(format!("could not write {path}"))),
    }
}

/// The result of `id login unlock` as one line, or as JSON.
pub fn render_unlocked(
    account_id: &str,
    unlocked: &UnlockedKey,
    saved: bool,
    path: &str,
    json: bool,
) -> String {
    let public_key = hex_encode(&unlocked.key.verifying_key().to_bytes());
    if json {
        json!({
            "account": format!("opaque:{account_id}"),
            "public_key": public_key,
            "bound": unlocked.bound,
            "saved": saved,
            "path": path,
        })
        .to_string()
    } else {
        let what = if saved { "saved to" } else { "already at" };
        let bound = if unlocked.bound { "bound" } else { "unbound" };
        format!("unlocked account=opaque:{account_id} key={public_key} ({bound}) {what} {path}")
    }
}

/// Ask for a new password twice on the terminal.
fn prompt_new_password() -> Result<Zeroizing<String>> {
    let password = Zeroizing::new(rpassword::prompt_password("Login password: ")?);
    if password.len() < MIN_PASSPHRASE_BYTES {
        bail!("password must be at least {MIN_PASSPHRASE_BYTES} bytes");
    }
    let confirmation = Zeroizing::new(rpassword::prompt_password("Confirm password: ")?);
    if password.as_bytes() != confirmation.as_bytes() {
        bail!("passwords do not match");
    }
    Ok(password)
}

/// Register `password` for the OPAQUE account and upload `key`, wrapped
/// under the registration's export key. Returns whether an existing
/// password was replaced.
///
/// An account bound to `key` needs a password-replacement challenge
/// signed by `key`; it is asked for, checked against `--audience` and
/// signed first. An account bound to another key is refused before
/// anything is sent.
///
/// # Errors
///
/// A bad account or server, a bound account without `--audience` or
/// bound to another key, a challenge that fails [`check_challenge`], or
/// a failed request (the server refuses to replace an unbound
/// account's password without a signed challenge).
pub async fn register(args: &LoginRegisterArgs, password: &[u8], key: SigningKey) -> Result<bool> {
    let account = AuthAccount::opaque(&args.opaque).map_err(|err| anyhow!("--opaque: {err}"))?;
    let server = args.server.clone();
    let audience = args.audience.clone();
    let password = Zeroizing::new(password.to_vec());
    tokio::task::spawn_blocking(move || {
        let client = LoginHttpClient::new(&server)?;
        let LoginResponse::CurrentBinding(binding) = client.call(&LoginRequest::Read {
            account: account.clone(),
        })?
        else {
            bail!("login server answered a binding read with another response");
        };
        let authority = match binding {
            None => None,
            Some(binding) => {
                if binding.statement.id_public_key != key.verifying_key().to_bytes() {
                    bail!("this account is bound to another ID key");
                }
                let Some(audience) = audience else {
                    bail!(
                        "this account is bound; pass --audience to sign the \
                         password-replacement challenge"
                    );
                };
                let purpose = ChallengePurpose::PasswordReplacement;
                let LoginResponse::Challenge(challenge) =
                    client.call(&LoginRequest::IssueChallenge {
                        account: account.clone(),
                        purpose: purpose.clone(),
                    })?
                else {
                    bail!("login server answered a challenge request with another response");
                };
                check_challenge(&challenge, &account, &audience, &purpose)?;
                Some(
                    challenge
                        .sign(&key)
                        .map_err(|err| anyhow!("could not sign the challenge: {err}"))?,
                )
            }
        };
        let replaced = authority.is_some();
        let (request, pending) = client_registration_start(&password)
            .map_err(|err| anyhow!("could not start the OPAQUE registration: {err}"))?;
        let LoginResponse::OpaqueRegistrationResponse(response) =
            client.call(&LoginRequest::OpaqueRegistrationStart {
                account: account.clone(),
                request,
            })?
        else {
            bail!("login server answered a registration start with another response");
        };
        let upload = pending
            .finish(&password, &response, &key)
            .map_err(|err| anyhow!("could not finish the OPAQUE registration: {err}"))?;
        let LoginResponse::OpaqueRegistered =
            client.call(&LoginRequest::OpaqueRegistrationFinish {
                account,
                upload,
                authority,
            })?
        else {
            bail!("login server answered a registration finish with another response");
        };
        Ok(replaced)
    })
    .await
    .context("login request task failed")?
}

/// The login account the arguments name.
///
/// # Errors
///
/// Neither or both kinds of account are named, or the account is not
/// valid (an empty identifier, a non-https issuer and the like).
pub fn account(args: &LoginBindingArgs) -> Result<AuthAccount> {
    match (&args.opaque, &args.oidc_issuer, &args.oidc_subject) {
        (Some(account_id), None, None) => {
            AuthAccount::opaque(account_id).map_err(|err| anyhow!("--opaque: {err}"))
        }
        (None, Some(issuer), Some(subject)) => AuthAccount::oidc(issuer, subject)
            .map_err(|err| anyhow!("--oidc-issuer/--oidc-subject: {err}")),
        _ => bail!("name one account: --opaque, or --oidc-issuer with --oidc-subject"),
    }
}

/// Read the account's current binding from the server.
///
/// # Errors
///
/// As [`account`] and [`LoginHttpClient::call`], or an answer that is
/// not a binding read.
pub async fn read_binding(args: &LoginBindingArgs) -> Result<Option<StoredBinding>> {
    let account = account(args)?;
    let server = args.server.clone();
    let response = tokio::task::spawn_blocking(move || {
        LoginHttpClient::new(&server)?.call(&LoginRequest::Read { account })
    })
    .await
    .context("login request task failed")??;
    match response {
        LoginResponse::CurrentBinding(binding) => Ok(binding),
        _ => bail!("login server answered a binding read with another response"),
    }
}

/// Prove that `key` is the ID key bound to the account: ask for a
/// `purpose` challenge (a login, or a new-device enrolment naming its
/// scope), check it, sign it and have the server verify the answer.
///
/// # Errors
///
/// As [`account`] and [`check_challenge`], a failed request (the
/// server refuses an answer from a key other than the bound one, or a
/// malformed purpose), or a confirmation for another challenge or key.
pub async fn prove(
    target: &LoginBindingArgs,
    audience: &str,
    key: SigningKey,
    purpose: ChallengePurpose,
) -> Result<VerifiedChallenge> {
    let account = account(target)?;
    let server = target.server.clone();
    let audience = audience.to_owned();
    tokio::task::spawn_blocking(move || {
        let client = LoginHttpClient::new(&server)?;
        let LoginResponse::Challenge(challenge) = client.call(&LoginRequest::IssueChallenge {
            account: account.clone(),
            purpose: purpose.clone(),
        })?
        else {
            bail!("login server answered a challenge request with another response");
        };
        check_challenge(&challenge, &account, &audience, &purpose)?;
        let response = challenge
            .sign(&key)
            .map_err(|err| anyhow!("could not sign the challenge: {err}"))?;
        let LoginResponse::Verified(verified) =
            client.call(&LoginRequest::VerifyChallenge { response })?
        else {
            bail!("login server answered a challenge response with another response");
        };
        if verified.challenge != challenge {
            bail!("login server confirmed a different challenge");
        }
        if verified.signer != key.verifying_key().to_bytes() {
            bail!("login server confirmed a different key");
        }
        Ok(verified)
    })
    .await
    .context("login request task failed")?
}

/// Refuse to sign anything but a `purpose` challenge for `account` at `audience`.
///
/// A server could otherwise pass on a challenge another relying party
/// issued, or one that authorises more than the user asked for (a
/// device enrolment or a password replacement for a login).
///
/// # Errors
///
/// The challenge's purpose, account or audience is not the expected one.
pub fn check_challenge(
    challenge: &Challenge,
    account: &AuthAccount,
    audience: &str,
    purpose: &ChallengePurpose,
) -> Result<()> {
    if &challenge.purpose != purpose {
        bail!("refusing to sign: the server sent a challenge for another purpose");
    }
    if &challenge.account != account {
        bail!("refusing to sign: the server sent a challenge for another account");
    }
    if challenge.audience != audience {
        bail!("refusing to sign: the server sent a challenge for another audience");
    }
    Ok(())
}

/// A verified login challenge as one line, or as JSON.
pub fn render_verified(verified: &VerifiedChallenge, json: bool) -> String {
    let challenge = &verified.challenge;
    if json {
        let mut out = json!({
            "account": account_label(&challenge.account),
            "signer": hex_encode(&verified.signer),
            "audience": challenge.audience,
            "issued_at": challenge.issued_at,
            "expires_at": challenge.expires_at,
            "purpose": purpose_label(&challenge.purpose),
        });
        if let ChallengePurpose::DeviceEnrolment { device_key, scope } = &challenge.purpose {
            out["device_key"] = Value::String(hex_encode(device_key));
            out["scope"] = json!(scope);
        }
        out.to_string()
    } else {
        let enrolment = match &challenge.purpose {
            ChallengePurpose::DeviceEnrolment { device_key, scope } => format!(
                " purpose=device-enrolment device_key={} scope={}",
                hex_encode(device_key),
                scope.join(","),
            ),
            ChallengePurpose::LoginAcceptance | ChallengePurpose::PasswordReplacement => {
                String::new()
            }
        };
        format!(
            "verified account={} signer={} audience={} expires_at={}{enrolment}",
            account_label(&challenge.account),
            hex_encode(&verified.signer),
            challenge.audience,
            challenge.expires_at,
        )
    }
}

const fn purpose_label(purpose: &ChallengePurpose) -> &'static str {
    match purpose {
        ChallengePurpose::LoginAcceptance => "login",
        ChallengePurpose::DeviceEnrolment { .. } => "device-enrolment",
        ChallengePurpose::PasswordReplacement => "password-replacement",
    }
}

/// The binding as one line, or as JSON (`null` when unbound).
pub fn render_binding(binding: Option<&StoredBinding>, json: bool) -> String {
    match (binding, json) {
        (None, true) => Value::Null.to_string(),
        (None, false) => "unbound".to_owned(),
        (Some(binding), true) => binding_json(binding).to_string(),
        (Some(binding), false) => {
            let statement = &binding.statement;
            format!(
                "account={} id_key={} generation={} custody={} statement={} authority={}",
                account_label(&statement.account),
                hex_encode(&statement.id_public_key),
                statement.generation,
                statement.custody.token(),
                hex_encode(&binding.statement_hash),
                authority_label(binding.authority.as_ref()),
            )
        }
    }
}

fn binding_json(binding: &StoredBinding) -> Value {
    let statement = &binding.statement;
    json!({
        "account": account_label(&statement.account),
        "id_public_key": hex_encode(&statement.id_public_key),
        "generation": statement.generation,
        "custody": statement.custody.token(),
        "recovery_commitment": hex_encode(&statement.recovery_commitment),
        "prev": statement.prev.map(|prev| hex_encode(&prev)),
        "statement_hash": hex_encode(&binding.statement_hash),
        "authority": authority_label(binding.authority.as_ref()),
    })
}

fn account_label(account: &AuthAccount) -> String {
    match account {
        AuthAccount::Opaque { account_id } => format!("opaque:{account_id}"),
        AuthAccount::Oidc {
            issuer,
            subject_hash,
        } => format!("oidc:{issuer}#{}", hex_encode(subject_hash)),
    }
}

const fn authority_label(authority: Option<&BindingAuthority>) -> &'static str {
    match authority {
        None => "first",
        Some(BindingAuthority::CurrentKey { .. }) => "current-key",
        Some(BindingAuthority::Recovery(_)) => "recovery",
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::net::TcpListener;

    use id_core::login_binding::{AuthenticatedAccount, NoRecoveryThreshold};
    use id_core::opaque_login::{OpaqueServer, client_login_start};
    use id_store::login_authorizer::{LoginAuthorizer, LoginRoute};
    use id_store::login_binding::LoginBindingStore;
    use id_store::login_wire::{CONTENT_TYPE, encode_response, serve};
    use id_store::opaque_accounts::OpaqueAccountStore;

    use super::*;

    fn stored() -> StoredBinding {
        let key = SigningKey::from_bytes(&[9; 32]);
        let statement = BindingStatement {
            id_public_key: key.verifying_key().to_bytes(),
            account: AuthAccount::opaque("alice").unwrap(),
            custody: CustodyProfile::UserHeld,
            recovery_commitment: [4; 32],
            generation: 1,
            prev: None,
        };
        let signed = SignedBinding::enrol(statement, &key).unwrap();
        StoredBinding {
            statement_hash: signed.statement.hash().unwrap(),
            statement: signed.statement,
            self_signature: signed.self_signature,
            authority: None,
        }
    }

    fn args(server: &str, opaque: Option<&str>, oidc: Option<(&str, &str)>) -> LoginBindingArgs {
        LoginBindingArgs {
            server: server.to_owned(),
            opaque: opaque.map(str::to_owned),
            oidc_issuer: oidc.map(|(issuer, _)| issuer.to_owned()),
            oidc_subject: oidc.map(|(_, subject)| subject.to_owned()),
        }
    }

    /// A loopback server answering every request with `body` as CBOR,
    /// recording each request line.
    fn stub(body: Vec<u8>) -> (String, Seen) {
        answering(move |_, _| (200, body.clone()))
    }

    /// The request lines a stub has seen.
    type Seen = std::sync::Arc<std::sync::Mutex<Vec<String>>>;

    /// A loopback server answering each request with
    /// `answer(request_line, body)`: a status and a CBOR body.
    fn answering(
        answer: impl Fn(&str, &[u8]) -> (u16, Vec<u8>) + Send + 'static,
    ) -> (String, Seen) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let thread_seen = std::sync::Arc::clone(&seen);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut writer = stream.try_clone().unwrap();
                let mut reader = BufReader::new(stream);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let mut length = 0usize;
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header).unwrap();
                    let header = header.trim_end();
                    if header.is_empty() {
                        break;
                    }
                    if let Some((name, value)) = header.split_once(':')
                        && name.eq_ignore_ascii_case("content-length")
                    {
                        length = value.trim().parse().unwrap_or(0);
                    }
                }
                let mut request = vec![0; length];
                std::io::Read::read_exact(&mut reader, &mut request).unwrap();
                let line = line.trim_end().to_owned();
                thread_seen.lock().unwrap().push(line.clone());
                let (status, body) = answer(&line, &request);
                let mut reply = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: {CONTENT_TYPE}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                )
                .into_bytes();
                reply.extend_from_slice(&body);
                let _ = writer.write_all(&reply);
            }
        });
        (base, seen)
    }

    #[test]
    fn accounts_come_from_exactly_one_kind() {
        assert_eq!(
            account(&args("https://x", Some("alice"), None)).unwrap(),
            AuthAccount::opaque("alice").unwrap()
        );
        assert_eq!(
            account(&args(
                "https://x",
                None,
                Some(("https://accounts.google.com", "1234"))
            ))
            .unwrap(),
            AuthAccount::oidc("https://accounts.google.com", "1234").unwrap()
        );
        assert!(account(&args("https://x", None, None)).is_err());
        assert!(
            account(&args(
                "https://x",
                Some("alice"),
                Some(("https://accounts.google.com", "1234"))
            ))
            .is_err()
        );
        assert!(account(&args("https://x", Some(""), None)).is_err());
    }

    #[test]
    fn bindings_render_as_a_line_or_json() {
        let binding = stored();
        assert_eq!(render_binding(None, false), "unbound");
        assert_eq!(render_binding(None, true), "null");
        let line = render_binding(Some(&binding), false);
        assert!(line.starts_with("account=opaque:alice id_key="));
        assert!(line.ends_with(&format!(
            "generation=1 custody=b-user-held statement={} authority=first",
            hex_encode(&binding.statement_hash)
        )));
        let parsed: Value = serde_json::from_str(&render_binding(Some(&binding), true)).unwrap();
        assert_eq!(parsed["account"], "opaque:alice");
        assert_eq!(parsed["generation"], 1);
        assert_eq!(parsed["prev"], Value::Null);
        assert_eq!(
            parsed["id_public_key"],
            hex_encode(&binding.statement.id_public_key)
        );
    }

    #[tokio::test]
    async fn binding_reads_go_over_http() {
        let binding = stored();
        let (base, seen) =
            stub(encode_response(&LoginResponse::CurrentBinding(Some(binding.clone()))).unwrap());
        let read = read_binding(&args(&base, Some("alice"), None))
            .await
            .unwrap();
        assert_eq!(read, Some(binding));
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["GET /login/bindings HTTP/1.1"]
        );

        let (base, _) = stub(encode_response(&LoginResponse::CurrentBinding(None)).unwrap());
        assert_eq!(
            read_binding(&args(&base, Some("alice"), None))
                .await
                .unwrap(),
            None
        );

        // A body shaped for another route is not a read.
        let (base, _) =
            stub(encode_response(&LoginResponse::OpaqueRegistrationResponse(vec![1])).unwrap());
        assert!(
            read_binding(&args(&base, Some("alice"), None))
                .await
                .is_err()
        );
        assert!(
            read_binding(&args("http://example.com", Some("alice"), None))
                .await
                .is_err()
        );
    }

    const NOW: u64 = 1_767_225_600;

    fn login_challenge(account: &AuthAccount, audience: &str) -> Challenge {
        Challenge {
            nonce: [1; 32],
            audience: audience.to_owned(),
            account: account.clone(),
            purpose: ChallengePurpose::LoginAcceptance,
            issued_at: NOW,
            expires_at: NOW + 300,
        }
    }

    #[test]
    fn only_login_challenges_for_the_account_and_audience_are_signed() {
        let alice = AuthAccount::opaque("alice").unwrap();
        let bob = AuthAccount::opaque("bob").unwrap();
        let challenge = login_challenge(&alice, "id-login");
        let login = ChallengePurpose::LoginAcceptance;
        assert!(check_challenge(&challenge, &alice, "id-login", &login).is_ok());
        assert!(check_challenge(&challenge, &bob, "id-login", &login).is_err());
        assert!(check_challenge(&challenge, &alice, "elsewhere", &login).is_err());
        for purpose in [
            ChallengePurpose::PasswordReplacement,
            ChallengePurpose::DeviceEnrolment {
                device_key: [2; 32],
                scope: vec!["world:read".to_owned()],
            },
        ] {
            let other = Challenge {
                purpose,
                ..challenge.clone()
            };
            assert!(check_challenge(&other, &alice, "id-login", &login).is_err());
            assert!(check_challenge(&other, &alice, "id-login", &other.purpose).is_ok());
        }
    }

    #[test]
    fn verified_challenges_render_as_a_line_or_json() {
        let alice = AuthAccount::opaque("alice").unwrap();
        let verified = VerifiedChallenge {
            challenge: login_challenge(&alice, "id-login"),
            signer: [3; 32],
        };
        assert_eq!(
            render_verified(&verified, false),
            format!(
                "verified account=opaque:alice signer={} audience=id-login expires_at={}",
                "03".repeat(32),
                NOW + 300
            )
        );
        let parsed: Value = serde_json::from_str(&render_verified(&verified, true)).unwrap();
        assert_eq!(parsed["account"], "opaque:alice");
        assert_eq!(parsed["audience"], "id-login");
        assert_eq!(parsed["expires_at"], NOW + 300);
    }

    /// The routes the test server answers, as the mounted router does.
    const ROUTES: [LoginRoute; 8] = [
        LoginRoute::ReadBinding,
        LoginRoute::IssueChallenge,
        LoginRoute::VerifyChallenge,
        LoginRoute::OpaqueRegistrationStart,
        LoginRoute::OpaqueRegistrationFinish,
        LoginRoute::OpaqueLoginStart,
        LoginRoute::OpaqueLoginFinish,
        LoginRoute::EnrolWithSession,
    ];

    /// A loopback authorizer for `audience` that takes OPAQUE logins,
    /// with `alice` bound to the key from seed `[9; 32]` when `bound`.
    fn login_server(directory: &tempfile::TempDir, audience: &str, bound: bool) -> (String, Seen) {
        let database =
            std::sync::Arc::new(redb::Database::create(directory.path().join("id.redb")).unwrap());
        if bound {
            let seed = LoginBindingStore::new(std::sync::Arc::clone(&database)).unwrap();
            let alice = AuthAccount::opaque("alice").unwrap();
            let key = SigningKey::from_bytes(&[9; 32]);
            let statement = BindingStatement {
                id_public_key: key.verifying_key().to_bytes(),
                account: alice.clone(),
                custody: CustodyProfile::UserHeld,
                recovery_commitment: [4; 32],
                generation: 1,
                prev: None,
            };
            seed.enrol(
                &AuthenticatedAccount::from_verified_login(alice),
                SignedBinding::enrol(statement, &key).unwrap(),
                &NoRecoveryThreshold,
            )
            .unwrap();
        }
        let store = LoginBindingStore::new(std::sync::Arc::clone(&database)).unwrap();
        let accounts = OpaqueAccountStore::new(database).unwrap();
        let authorizer = LoginAuthorizer::new(store, audience, 300)
            .unwrap()
            .with_opaque(OpaqueServer::generate(), accounts);
        answering(move |line, body| {
            let route = ROUTES
                .into_iter()
                .find(|route| line == format!("{} {} HTTP/1.1", route.method(), route.path()));
            match route.map(|route| serve(&authorizer, route, body, NOW)) {
                Some(Ok(answer)) => (200, answer),
                Some(Err(_)) => (403, Vec::new()),
                None => (404, Vec::new()),
            }
        })
    }

    const ISSUER: &str = "https://accounts.example";
    const CLIENT: &str = "id-client";
    const REDIRECT: &str = "https://id.example/login/oidc/callback";

    /// An in-process OIDC provider: it grants a code on "consent" and
    /// signs an ES256 ID Token for it at the token endpoint. (PKCE is
    /// the authorizer's concern and is tested there.)
    struct FakeProvider {
        issuer: String,
        issued_at: u64,
        pair: ring::signature::EcdsaKeyPair,
        rng: ring::rand::SystemRandom,
        /// code → (subject, nonce)
        grants: std::sync::Mutex<std::collections::HashMap<String, (String, String)>>,
    }

    impl FakeProvider {
        fn new() -> std::sync::Arc<Self> {
            Self::at(ISSUER, NOW)
        }

        /// A provider for `issuer` whose tokens are issued at `issued_at`.
        fn at(issuer: &str, issued_at: u64) -> std::sync::Arc<Self> {
            use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};
            let rng = ring::rand::SystemRandom::new();
            let pkcs8 =
                EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
            let pair =
                EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng)
                    .unwrap();
            std::sync::Arc::new(Self {
                issuer: issuer.to_owned(),
                issued_at,
                pair,
                rng,
                grants: std::sync::Mutex::new(std::collections::HashMap::new()),
            })
        }

        /// The user consents at the authorization URL; the redirect the
        /// browser is sent to. The code holds a `/`, as Google's do, so
        /// it arrives %-escaped.
        fn consent(&self, authorization_url: &str, subject: &str) -> String {
            let (endpoint, query) = authorization_url.split_once('?').unwrap();
            assert_eq!(endpoint, format!("{}/authorize", self.issuer));
            let param = |name: &str| {
                query
                    .split('&')
                    .find_map(|pair| pair.strip_prefix(&format!("{name}=")))
                    .unwrap()
                    .to_owned()
            };
            let code = format!("4/{}", id_core::oidc_login::random_token());
            self.grants
                .lock()
                .unwrap()
                .insert(code.clone(), (subject.to_owned(), param("nonce")));
            format!(
                "{REDIRECT}?state={}&code={}&scope=openid",
                param("state"),
                code.replace('/', "%2F")
            )
        }
    }

    struct Shared(std::sync::Arc<FakeProvider>);

    impl id_store::oidc_relying_party::OidcProvider for Shared {
        fn exchange_code(&self, body: &str) -> Result<String> {
            use base64::Engine as _;
            use base64::engine::general_purpose::URL_SAFE_NO_PAD;
            let code = body
                .split('&')
                .find_map(|pair| pair.strip_prefix("code="))
                .unwrap();
            let Some((subject, nonce)) =
                self.0.grants.lock().unwrap().remove(&percent_decode(code)?)
            else {
                return Ok(json!({"error": "invalid_grant"}).to_string());
            };
            let header = json!({"alg": "ES256", "kid": "ec-1", "typ": "JWT"});
            let claims = json!({
                "iss": self.0.issuer, "aud": CLIENT, "sub": subject, "nonce": nonce,
                "iat": self.0.issued_at, "exp": self.0.issued_at + 3600,
            });
            let input = format!(
                "{}.{}",
                URL_SAFE_NO_PAD.encode(header.to_string()),
                URL_SAFE_NO_PAD.encode(claims.to_string())
            );
            let signature = self.0.pair.sign(&self.0.rng, input.as_bytes()).unwrap();
            let token = format!("{input}.{}", URL_SAFE_NO_PAD.encode(signature.as_ref()));
            Ok(
                json!({"access_token": "opaque", "token_type": "Bearer", "id_token": token})
                    .to_string(),
            )
        }

        fn jwks(&self) -> Result<String> {
            use base64::Engine as _;
            use base64::engine::general_purpose::URL_SAFE_NO_PAD;
            use ring::signature::KeyPair as _;
            let point = self.0.pair.public_key().as_ref();
            Ok(json!({"keys": [{
                "kty": "EC", "crv": "P-256", "kid": "ec-1", "use": "sig",
                "x": URL_SAFE_NO_PAD.encode(&point[1..33]),
                "y": URL_SAFE_NO_PAD.encode(&point[33..65]),
            }]})
            .to_string())
        }
    }

    /// A loopback authorizer for `audience` that takes OIDC logins
    /// through a [`FakeProvider`].
    fn oidc_server(
        directory: &tempfile::TempDir,
        audience: &str,
    ) -> (String, Seen, std::sync::Arc<FakeProvider>) {
        let database =
            std::sync::Arc::new(redb::Database::create(directory.path().join("id.redb")).unwrap());
        let store = LoginBindingStore::new(database).unwrap();
        let provider = FakeProvider::new();
        let config = id_store::oidc_relying_party::OidcConfig {
            authorization_endpoint: "https://accounts.example/authorize".to_owned(),
            redirect_uri: REDIRECT.to_owned(),
            policy: id_core::oidc_login::IdTokenPolicy {
                issuer: ISSUER.to_owned(),
                client_id: CLIENT.to_owned(),
                leeway_secs: 60,
            },
        };
        let authorizer = LoginAuthorizer::new(store, audience, 300)
            .unwrap()
            .with_oidc(config, Box::new(Shared(std::sync::Arc::clone(&provider))))
            .unwrap();
        let (base, seen) = answering(move |line, body| {
            let route = OIDC_ROUTES
                .into_iter()
                .find(|route| line == format!("{} {} HTTP/1.1", route.method(), route.path()));
            match route.map(|route| serve(&authorizer, route, body, NOW)) {
                Some(Ok(answer)) => (200, answer),
                Some(Err(_)) => (403, Vec::new()),
                None => (404, Vec::new()),
            }
        });
        (base, seen, provider)
    }

    /// The routes the OIDC test server answers.
    const OIDC_ROUTES: [LoginRoute; 4] = [
        LoginRoute::ReadBinding,
        LoginRoute::OidcLoginStart,
        LoginRoute::OidcLoginFinish,
        LoginRoute::EnrolWithSession,
    ];

    fn oidc_enrol_args(server: &str) -> LoginEnrolArgs {
        LoginEnrolArgs {
            server: server.to_owned(),
            opaque: None,
            oidc: true,
            recovery_commitment: "04".repeat(32),
            custody: LoginCustody::UserHeld,
            client: false,
        }
    }

    // Oracle: #13710 scope item 2 + acceptance "OIDC account-pointer
    // binding completes over the client-held ID key" — the account is
    // the (iss, sub) pointer the ID Token names, the binding is signed
    // by this node's key, and a second login cannot replace it
    // (#5885 invariant 2).
    #[tokio::test]
    async fn an_oidc_login_enrols_the_first_binding_once() {
        let directory = tempfile::tempdir().unwrap();
        let (base, seen, provider) = oidc_server(&directory, "id-login");
        let key = SigningKey::from_bytes(&[9; 32]);
        let consenting = std::sync::Arc::clone(&provider);
        let stored = enrol_oidc(&oidc_enrol_args(&base), key.clone(), move |url| {
            Ok(consenting.consent(url, "110169484474386276334"))
        })
        .await
        .unwrap();
        assert_eq!(
            stored.statement.account,
            AuthAccount::oidc(ISSUER, "110169484474386276334").unwrap()
        );
        assert_eq!(
            stored.statement.id_public_key,
            key.verifying_key().to_bytes()
        );
        assert_eq!(stored.statement.recovery_commitment, [4; 32]);
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                "POST /login/oidc/start HTTP/1.1",
                "POST /login/oidc/finish HTTP/1.1",
                "POST /login/session/bindings HTTP/1.1",
            ]
        );

        // The same account logging in again cannot replace the binding.
        let consenting = std::sync::Arc::clone(&provider);
        let other = SigningKey::from_bytes(&[8; 32]);
        assert!(
            enrol_oidc(&oidc_enrol_args(&base), other, move |url| {
                Ok(consenting.consent(url, "110169484474386276334"))
            })
            .await
            .is_err()
        );
    }

    // Oracle: the login's `state` binds the returned code to the login
    // this client started — a returned URL for another login is
    // refused before the code reaches the server.
    #[tokio::test]
    async fn a_returned_url_for_another_login_sends_nothing() {
        let directory = tempfile::tempdir().unwrap();
        let (base, seen, provider) = oidc_server(&directory, "id-login");
        let key = SigningKey::from_bytes(&[9; 32]);
        let err = enrol_oidc(&oidc_enrol_args(&base), key, move |url| {
            let returned = provider.consent(url, "1101");
            Ok(returned.replacen("state=", "state=x", 1))
        })
        .await
        .unwrap_err();
        assert!(err.to_string().contains("another login"), "{err}");
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["POST /login/oidc/start HTTP/1.1"]
        );
    }

    // Oracle: RFC 6749 §4.1.2 — the redirect carries `code` and
    // `state` as query parameters (or `error` on refusal).
    #[test]
    fn returned_urls_give_their_code_only_for_the_started_login() {
        assert_eq!(
            redirect_code("https://id.example/cb?state=s1&code=4%2Fab+c", "s1").unwrap(),
            "4/ab c"
        );
        assert_eq!(redirect_code("code=c&state=s1#frag", "s1").unwrap(), "c");
        assert!(redirect_code("https://id.example/cb?state=s2&code=c", "s1").is_err());
        assert!(redirect_code("https://id.example/cb?code=c", "s1").is_err());
        assert!(redirect_code("https://id.example/cb?state=s1", "s1").is_err());
        assert!(redirect_code("https://id.example/cb?state=s1&code=", "s1").is_err());
        assert!(redirect_code("https://id.example/cb?state=s1&code=%zz", "s1").is_err());
        let refused =
            redirect_code("https://id.example/cb?state=s1&error=access_denied", "s1").unwrap_err();
        assert!(refused.to_string().contains("access_denied"), "{refused}");
    }

    #[test]
    fn authorization_urls_must_be_https_or_loopback_http() {
        assert!(secure_url("https://accounts.example/authorize?x=1"));
        assert!(secure_url("http://127.0.0.1:9/authorize"));
        assert!(secure_url("http://localhost/authorize"));
        assert!(secure_url("http://[::1]:8080/authorize"));
        assert!(!secure_url("http://accounts.example/authorize"));
        assert!(!secure_url("http://127.0.0.1.evil.example/authorize"));
        assert!(!secure_url("http://user@evil.example/authorize"));
        assert!(!secure_url("javascript:alert(1)"));
    }

    fn bound_server(directory: &tempfile::TempDir, audience: &str) -> (String, Seen) {
        login_server(directory, audience, true)
    }

    fn register_args(server: &str, audience: Option<&str>) -> LoginRegisterArgs {
        LoginRegisterArgs {
            server: server.to_owned(),
            opaque: "alice".to_owned(),
            audience: audience.map(str::to_owned),
            client: false,
        }
    }

    /// Log in with OPAQUE directly and open the wrapped key the server
    /// stored: it must be the key that registered.
    fn stored_key(base: &str, password: &[u8]) -> SigningKey {
        let client = LoginHttpClient::new(base).unwrap();
        let account = AuthAccount::opaque("alice").unwrap();
        let (request, pending) = client_login_start(password).unwrap();
        let LoginResponse::OpaqueLoginStarted { handle, response } = client
            .call(&LoginRequest::OpaqueLoginStart { account, request })
            .unwrap()
        else {
            panic!("not a login start");
        };
        let (finalization, unwrapper) = pending.finish(password, &response).unwrap();
        let LoginResponse::OpaqueLoggedIn { wrapped_id_key, .. } = client
            .call(&LoginRequest::OpaqueLoginFinish {
                handle,
                finalization,
            })
            .unwrap()
        else {
            panic!("not a login finish");
        };
        unwrapper.unwrap_id_key(&wrapped_id_key).unwrap()
    }

    #[tokio::test]
    async fn registration_uploads_the_wrapped_local_key() {
        let directory = tempfile::tempdir().unwrap();
        let (base, seen) = login_server(&directory, "id-login", false);
        let key = SigningKey::from_bytes(&[9; 32]);
        let password = b"correct horse battery";
        let replaced = register(&register_args(&base, None), password, key.clone())
            .await
            .unwrap();
        assert!(!replaced);
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                "GET /login/bindings HTTP/1.1",
                "POST /login/opaque/register/start HTTP/1.1",
                "POST /login/opaque/register/finish HTTP/1.1",
            ]
        );
        let base = base.clone();
        let opened = tokio::task::spawn_blocking(move || stored_key(&base, password))
            .await
            .unwrap();
        assert_eq!(opened.to_bytes(), key.to_bytes());
    }

    #[tokio::test]
    async fn an_unbound_record_is_not_overwritten_without_a_signature() {
        let directory = tempfile::tempdir().unwrap();
        let (base, _) = login_server(&directory, "id-login", false);
        let key = SigningKey::from_bytes(&[9; 32]);
        register(&register_args(&base, None), b"first password", key.clone())
            .await
            .unwrap();
        assert!(
            register(&register_args(&base, None), b"second password", key)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn a_bound_account_changes_its_password_with_the_bound_key() {
        let directory = tempfile::tempdir().unwrap();
        let (base, seen) = bound_server(&directory, "id-login");
        let key = SigningKey::from_bytes(&[9; 32]);

        // Without an audience nothing is signed or registered.
        assert!(
            register(&register_args(&base, None), b"new password!", key.clone())
                .await
                .is_err()
        );
        // A challenge for another audience is never signed.
        assert!(
            register(
                &register_args(&base, Some("elsewhere")),
                b"new password!",
                key.clone()
            )
            .await
            .is_err()
        );
        // Another key is refused before anything is sent.
        let other = SigningKey::from_bytes(&[8; 32]);
        assert!(
            register(
                &register_args(&base, Some("id-login")),
                b"new password!",
                other
            )
            .await
            .is_err()
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                "GET /login/bindings HTTP/1.1",
                "GET /login/bindings HTTP/1.1",
                "POST /login/challenges HTTP/1.1",
                "GET /login/bindings HTTP/1.1",
            ]
        );

        let replaced = register(
            &register_args(&base, Some("id-login")),
            b"new password!",
            key.clone(),
        )
        .await
        .unwrap();
        assert!(replaced);
        let base = base.clone();
        let opened = tokio::task::spawn_blocking(move || stored_key(&base, b"new password!"))
            .await
            .unwrap();
        assert_eq!(opened.to_bytes(), key.to_bytes());
    }

    #[tokio::test]
    async fn the_bound_key_proves_itself_over_http() {
        let directory = tempfile::tempdir().unwrap();
        let (base, seen) = bound_server(&directory, "id-login");
        let alice = args(&base, Some("alice"), None);
        let key = SigningKey::from_bytes(&[9; 32]);
        let verified = prove(
            &alice,
            "id-login",
            key.clone(),
            ChallengePurpose::LoginAcceptance,
        )
        .await
        .unwrap();
        assert_eq!(verified.signer, key.verifying_key().to_bytes());
        assert_eq!(
            verified.challenge.account,
            AuthAccount::opaque("alice").unwrap()
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                "POST /login/challenges HTTP/1.1",
                "POST /login/challenges/verify HTTP/1.1"
            ]
        );

        // Another key's answer is refused by the server.
        let other = SigningKey::from_bytes(&[8; 32]);
        assert!(
            prove(&alice, "id-login", other, ChallengePurpose::LoginAcceptance)
                .await
                .is_err()
        );

        // An unbound account gets no challenge.
        let bob = args(&base, Some("bob"), None);
        assert!(
            prove(&bob, "id-login", key, ChallengePurpose::LoginAcceptance)
                .await
                .is_err()
        );
    }

    // Oracle: #13710 scope item 4 — a new-device enrolment challenge
    // names the device key and the requested scope, the bound key
    // signs it, and the server's confirmation carries both back.
    #[tokio::test]
    async fn the_bound_key_proves_a_device_enrolment_naming_its_scope() {
        let directory = tempfile::tempdir().unwrap();
        let (base, seen) = bound_server(&directory, "id-login");
        let alice = args(&base, Some("alice"), None);
        let key = SigningKey::from_bytes(&[9; 32]);
        let device = SigningKey::from_bytes(&[5; 32]).verifying_key().to_bytes();
        let scope = vec!["world:alpha:read".to_owned(), "world:alpha:post".to_owned()];
        let purpose = prove_purpose(Some(&hex_encode(&device)), &scope).unwrap();
        let verified = prove(&alice, "id-login", key.clone(), purpose.clone())
            .await
            .unwrap();
        assert_eq!(verified.signer, key.verifying_key().to_bytes());
        assert_eq!(verified.challenge.purpose, purpose);
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                "POST /login/challenges HTTP/1.1",
                "POST /login/challenges/verify HTTP/1.1"
            ]
        );
        let line = render_verified(&verified, false);
        assert!(
            line.ends_with(&format!(
                " purpose=device-enrolment device_key={} scope=world:alpha:read,world:alpha:post",
                hex_encode(&device)
            )),
            "{line}"
        );
        let parsed: Value = serde_json::from_str(&render_verified(&verified, true)).unwrap();
        assert_eq!(parsed["purpose"], "device-enrolment");
        assert_eq!(parsed["device_key"], hex_encode(&device));
        assert_eq!(parsed["scope"], json!(scope));

        // Another key cannot prove the enrolment.
        let other = SigningKey::from_bytes(&[8; 32]);
        assert!(prove(&alice, "id-login", other, purpose).await.is_err());
    }

    // Oracle: the CLI flags — a device key needs a scope and a scope
    // needs a device key; the key must be 32 bytes of hex.
    #[test]
    fn prove_purposes_come_from_the_flags() {
        let device = hex_encode(&SigningKey::from_bytes(&[5; 32]).verifying_key().to_bytes());
        let scope = vec!["world:read".to_owned()];
        assert_eq!(
            prove_purpose(None, &[]).unwrap(),
            ChallengePurpose::LoginAcceptance
        );
        assert!(matches!(
            prove_purpose(Some(&device), &scope).unwrap(),
            ChallengePurpose::DeviceEnrolment { .. }
        ));
        assert!(prove_purpose(None, &scope).is_err());
        assert!(prove_purpose(Some(&device), &[]).is_err());
        assert!(prove_purpose(Some("0505"), &scope).is_err());
        assert!(prove_purpose(Some("not hex"), &scope).is_err());
    }

    #[tokio::test]
    async fn a_challenge_for_another_audience_is_never_signed() {
        let directory = tempfile::tempdir().unwrap();
        let (base, seen) = bound_server(&directory, "elsewhere");
        let alice = args(&base, Some("alice"), None);
        let key = SigningKey::from_bytes(&[9; 32]);
        assert!(
            prove(&alice, "id-login", key, ChallengePurpose::LoginAcceptance)
                .await
                .is_err()
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["POST /login/challenges HTTP/1.1"]
        );
    }

    fn unlock_args(server: &str) -> LoginUnlockArgs {
        LoginUnlockArgs {
            server: server.to_owned(),
            opaque: "alice".to_owned(),
            client: false,
        }
    }

    #[tokio::test]
    async fn unlock_saves_the_registered_key_once_and_never_replaces_another() {
        let directory = tempfile::tempdir().unwrap();
        let (base, seen) = login_server(&directory, "id-login", false);
        let key = SigningKey::from_bytes(&[9; 32]);
        let password = b"correct horse battery";
        register(&register_args(&base, None), password, key.clone())
            .await
            .unwrap();
        seen.lock().unwrap().clear();

        let unlocked = unlock(&unlock_args(&base), password).await.unwrap();
        assert_eq!(unlocked.key.to_bytes(), key.to_bytes());
        assert!(!unlocked.bound);
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                "POST /login/opaque/login/start HTTP/1.1",
                "POST /login/opaque/login/finish HTTP/1.1",
                "GET /login/bindings HTTP/1.1",
            ]
        );

        let path = directory.path().join("key");
        let path = path.to_str().unwrap();
        assert!(save_unlocked(path, &unlocked.key).await.unwrap());
        assert_eq!(std::fs::read(path).unwrap(), key.to_bytes());
        // The same key again is left as it is.
        assert!(!save_unlocked(path, &unlocked.key).await.unwrap());

        // A different key already on disk is never replaced.
        let other = directory.path().join("other");
        let other = other.to_str().unwrap();
        std::fs::write(other, [8; 32]).unwrap();
        assert!(save_unlocked(other, &unlocked.key).await.is_err());
        assert_eq!(std::fs::read(other).unwrap(), [8; 32]);
    }

    #[tokio::test]
    async fn a_wrong_password_opens_nothing() {
        let directory = tempfile::tempdir().unwrap();
        let (base, _) = login_server(&directory, "id-login", false);
        let key = SigningKey::from_bytes(&[9; 32]);
        register(&register_args(&base, None), b"correct horse battery", key)
            .await
            .unwrap();
        assert!(
            unlock(&unlock_args(&base), b"wrong horse battery")
                .await
                .is_err()
        );
        // An account with no record logs in to nothing either.
        let mut bob = unlock_args(&base);
        bob.opaque = "bob".to_owned();
        assert!(unlock(&bob, b"correct horse battery").await.is_err());
    }

    #[tokio::test]
    async fn unlock_reports_the_bound_key() {
        let directory = tempfile::tempdir().unwrap();
        let (base, _) = bound_server(&directory, "id-login");
        let key = SigningKey::from_bytes(&[9; 32]);
        register(
            &register_args(&base, Some("id-login")),
            b"new password!",
            key.clone(),
        )
        .await
        .unwrap();
        let unlocked = unlock(&unlock_args(&base), b"new password!").await.unwrap();
        assert_eq!(unlocked.key.to_bytes(), key.to_bytes());
        assert!(unlocked.bound);
        let line = render_unlocked("alice", &unlocked, true, "/tmp/key", false);
        assert_eq!(
            line,
            format!(
                "unlocked account=opaque:alice key={} (bound) saved to /tmp/key",
                hex_encode(&key.verifying_key().to_bytes())
            )
        );
        let parsed: Value = serde_json::from_str(&render_unlocked(
            "alice", &unlocked, false, "/tmp/key", true,
        ))
        .unwrap();
        assert_eq!(parsed["bound"], true);
        assert_eq!(parsed["saved"], false);
    }

    #[test]
    fn an_opened_key_must_be_the_bound_one() {
        let bound = stored();
        assert!(check_unlocked(None, &SigningKey::from_bytes(&[8; 32])).is_ok_and(|bound| !bound));
        assert!(check_unlocked(Some(&bound), &SigningKey::from_bytes(&[9; 32])).is_ok_and(|b| b));
        assert!(check_unlocked(Some(&bound), &SigningKey::from_bytes(&[8; 32])).is_err());
    }

    #[cfg(feature = "web")]
    #[tokio::test]
    async fn a_served_authorizer_keeps_passwords_across_restarts() {
        let directory = tempfile::tempdir().unwrap();
        let dir = directory.path().join("login");
        let key = SigningKey::from_bytes(&[9; 32]);
        let password = b"correct horse battery";

        let start = |authorizer: LoginAuthorizer| async move {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let task = tokio::spawn(async move {
                axum::serve(
                    listener,
                    id_web::login_router(std::sync::Arc::new(authorizer)),
                )
                .await
                .unwrap();
            });
            (base, task)
        };

        let (base, task) = start(open_authorizer(&dir, "id-login", 300, None).await.unwrap()).await;
        register(&register_args(&base, None), password, key.clone())
            .await
            .unwrap();
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());

        let secrets = dir.join(OPAQUE_SECRETS_FILE);
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&secrets).unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0, "secrets must be owner-only");
        }
        let written = std::fs::read(&secrets).unwrap();

        // A restart reuses the same secrets, so the password still opens the key.
        // The first server's connections may still hold the database briefly.
        let mut reopened = open_authorizer(&dir, "id-login", 300, None).await;
        for _ in 0..100 {
            if reopened.is_ok() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            reopened = open_authorizer(&dir, "id-login", 300, None).await;
        }
        let (base, task) = start(reopened.unwrap()).await;
        let unlocked = unlock(&unlock_args(&base), password).await.unwrap();
        assert_eq!(unlocked.key.to_bytes(), key.to_bytes());
        assert_eq!(std::fs::read(&secrets).unwrap(), written);
        task.abort();
    }

    #[cfg(feature = "web")]
    #[tokio::test]
    async fn corrupt_server_secrets_are_refused_not_replaced() {
        let directory = tempfile::tempdir().unwrap();
        std::fs::write(directory.path().join(OPAQUE_SECRETS_FILE), b"not secrets").unwrap();
        assert!(
            open_authorizer(directory.path(), "id-login", 300, None)
                .await
                .is_err()
        );
        assert_eq!(
            std::fs::read(directory.path().join(OPAQUE_SECRETS_FILE)).unwrap(),
            b"not secrets"
        );
    }

    #[cfg(feature = "web")]
    fn serve_args(dir: &std::path::Path) -> crate::cli::login::LoginServeArgs {
        crate::cli::login::LoginServeArgs {
            bind: "127.0.0.1:0".parse().unwrap(),
            audience: "id-login".to_owned(),
            dir: dir.join("login"),
            ttl: 300,
            oidc_issuer: None,
            oidc_client_id: None,
            oidc_redirect_uri: None,
            oidc_client_secret_file: None,
            oidc_leeway: 60,
        }
    }

    // Oracle: `id login serve --oidc-issuer …` discovers a real provider
    // over HTTP and takes an OIDC login end to end: the CLI's enrol flow
    // binds the `(iss, sub)` the provider's signed ID Token names, and
    // the token request carries the client secret read from its file.
    #[cfg(feature = "web")]
    #[tokio::test]
    async fn serve_takes_oidc_logins_from_a_discovered_provider() {
        use id_store::oidc_relying_party::OidcProvider as _;

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let issuer = format!("http://{}", listener.local_addr().unwrap());
        let provider = FakeProvider::at(&issuer, now);
        let shared = std::sync::Arc::new(Shared(std::sync::Arc::clone(&provider)));
        let document = json!({
            "issuer": issuer,
            "authorization_endpoint": format!("{issuer}/authorize"),
            "token_endpoint": format!("{issuer}/token"),
            "jwks_uri": format!("{issuer}/jwks"),
        })
        .to_string();
        let authorization = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let (token, keys, heard) = (
            std::sync::Arc::clone(&shared),
            std::sync::Arc::clone(&shared),
            std::sync::Arc::clone(&authorization),
        );
        let app = axum::Router::new()
            .route(
                "/.well-known/openid-configuration",
                axum::routing::get(move || {
                    let document = document.clone();
                    async move { document }
                }),
            )
            .route(
                "/token",
                axum::routing::post(move |headers: axum::http::HeaderMap, body: String| {
                    let (token, heard) =
                        (std::sync::Arc::clone(&token), std::sync::Arc::clone(&heard));
                    async move {
                        if let Some(value) = headers.get("authorization") {
                            heard
                                .lock()
                                .unwrap()
                                .push(value.to_str().unwrap().to_owned());
                        }
                        token.exchange_code(&body).unwrap()
                    }
                }),
            )
            .route(
                "/jwks",
                axum::routing::get(move || {
                    let keys = std::sync::Arc::clone(&keys);
                    async move { keys.jwks().unwrap() }
                }),
            );
        let provider_task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let directory = tempfile::tempdir().unwrap();
        let secret = directory.path().join("oidc-secret");
        std::fs::write(&secret, "s3cret\n").unwrap();
        let mut args = serve_args(directory.path());
        args.oidc_issuer = Some(issuer.clone());
        args.oidc_client_id = Some(CLIENT.to_owned());
        args.oidc_redirect_uri = Some(REDIRECT.to_owned());
        args.oidc_client_secret_file = Some(secret);
        let settings = oidc_settings(&args).await.unwrap();
        let authorizer = open_authorizer(&args.dir, &args.audience, args.ttl, settings)
            .await
            .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move {
            axum::serve(
                listener,
                id_web::login_router(std::sync::Arc::new(authorizer)),
            )
            .await
            .unwrap();
        });

        let key = SigningKey::from_bytes(&[9; 32]);
        let consenting = std::sync::Arc::clone(&provider);
        let stored = enrol_oidc(&oidc_enrol_args(&base), key.clone(), move |url| {
            Ok(consenting.consent(url, "1101"))
        })
        .await
        .unwrap();
        assert_eq!(
            stored.statement.account,
            AuthAccount::oidc(&issuer, "1101").unwrap()
        );
        assert_eq!(
            stored.statement.id_public_key,
            key.verifying_key().to_bytes()
        );
        {
            use base64::Engine as _;
            let expected = format!(
                "Basic {}",
                base64::engine::general_purpose::STANDARD.encode(format!("{CLIENT}:s3cret"))
            );
            assert_eq!(authorization.lock().unwrap().as_slice(), [expected]);
        }
        task.abort();
        provider_task.abort();
    }

    #[cfg(feature = "web")]
    #[tokio::test]
    async fn oidc_settings_need_an_issuer_and_a_secret_file_that_holds_one() {
        let directory = tempfile::tempdir().unwrap();
        let mut args = serve_args(directory.path());
        assert!(oidc_settings(&args).await.unwrap().is_none());

        args.oidc_issuer = Some("https://accounts.example".to_owned());
        args.oidc_client_id = Some(CLIENT.to_owned());
        args.oidc_redirect_uri = Some(REDIRECT.to_owned());
        let settings = oidc_settings(&args).await.unwrap().unwrap();
        assert!(settings.client_secret.is_none());
        assert!(!format!("{settings:?}").contains("s3cret"));

        let secret = directory.path().join("oidc-secret");
        std::fs::write(&secret, "  \n").unwrap();
        args.oidc_client_secret_file = Some(secret.clone());
        assert!(oidc_settings(&args).await.is_err());
        args.oidc_client_secret_file = Some(directory.path().join("missing"));
        assert!(oidc_settings(&args).await.is_err());

        std::fs::write(&secret, "s3cret\n").unwrap();
        args.oidc_client_secret_file = Some(secret);
        let settings = oidc_settings(&args).await.unwrap().unwrap();
        assert_eq!(
            settings.client_secret.as_deref().map(String::as_str),
            Some("s3cret")
        );
        assert!(!format!("{settings:?}").contains("s3cret"));
    }

    // Oracle: an authorizer whose OIDC provider cannot be discovered does
    // not start, rather than serving logins it cannot finish.
    #[cfg(feature = "web")]
    #[tokio::test]
    async fn an_undiscoverable_oidc_provider_stops_the_start() {
        let directory = tempfile::tempdir().unwrap();
        let settings = OidcSettings {
            issuer: "http://127.0.0.1:9".to_owned(),
            client_id: CLIENT.to_owned(),
            redirect_uri: REDIRECT.to_owned(),
            client_secret: None,
            leeway_secs: 60,
        };
        let err = open_authorizer(directory.path(), "id-login", 300, Some(settings))
            .await
            .unwrap_err();
        assert!(
            format!("{err:#}").contains("could not set up OIDC logins"),
            "{err:#}"
        );
    }

    fn enrol_args(server: &str) -> LoginEnrolArgs {
        LoginEnrolArgs {
            server: server.to_owned(),
            opaque: Some("alice".to_owned()),
            oidc: false,
            recovery_commitment: "04".repeat(32),
            custody: LoginCustody::UserHeld,
            client: false,
        }
    }

    #[tokio::test]
    async fn a_password_login_enrols_the_first_binding_once() {
        let directory = tempfile::tempdir().unwrap();
        let (base, seen) = login_server(&directory, "id-login", false);
        let key = SigningKey::from_bytes(&[9; 32]);
        let password = b"correct horse battery";
        register(&register_args(&base, None), password, key.clone())
            .await
            .unwrap();
        seen.lock().unwrap().clear();

        let stored = enrol(&enrol_args(&base), password, key.clone())
            .await
            .unwrap();
        assert_eq!(
            stored.statement.id_public_key,
            key.verifying_key().to_bytes()
        );
        assert_eq!(stored.statement.generation, 1);
        assert_eq!(stored.statement.recovery_commitment, [4; 32]);
        assert_eq!(stored.statement.custody, CustodyProfile::UserHeld);
        assert!(stored.authority.is_none());
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                "POST /login/opaque/login/start HTTP/1.1",
                "POST /login/opaque/login/finish HTTP/1.1",
                "POST /login/session/bindings HTTP/1.1",
            ]
        );

        // The binding is live: the key now proves itself, and unlock sees it.
        let alice = args(&base, Some("alice"), None);
        prove(
            &alice,
            "id-login",
            key.clone(),
            ChallengePurpose::LoginAcceptance,
        )
        .await
        .unwrap();
        assert!(unlock(&unlock_args(&base), password).await.unwrap().bound);

        // A second login never replaces the binding.
        assert!(enrol(&enrol_args(&base), password, key).await.is_err());
    }

    #[tokio::test]
    async fn only_the_key_the_password_opens_is_enrolled() {
        let directory = tempfile::tempdir().unwrap();
        let (base, seen) = login_server(&directory, "id-login", false);
        let password = b"correct horse battery";
        register(
            &register_args(&base, None),
            password,
            SigningKey::from_bytes(&[9; 32]),
        )
        .await
        .unwrap();
        seen.lock().unwrap().clear();

        let other = SigningKey::from_bytes(&[8; 32]);
        assert!(enrol(&enrol_args(&base), password, other).await.is_err());
        assert!(
            !seen
                .lock()
                .unwrap()
                .iter()
                .any(|line| line.contains("/login/session/bindings"))
        );
        assert!(
            read_binding(&args(&base, Some("alice"), None))
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn a_bad_recovery_commitment_sends_nothing() {
        let (base, seen) = stub(Vec::new());
        let key = SigningKey::from_bytes(&[9; 32]);
        for commitment in ["04", "zz".repeat(32).as_str(), ""] {
            let mut bad = enrol_args(&base);
            bad.recovery_commitment = commitment.to_owned();
            assert!(enrol(&bad, b"password!", key.clone()).await.is_err());
        }
        assert!(seen.lock().unwrap().is_empty());
    }
}
