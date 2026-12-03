//! `id login`: talk to an authorizer's login routes over HTTP (#13710).
//!
//! The command builds a [`LoginRequest`], sends it with
//! [`LoginHttpClient`] (the canonical CBOR wire the server decodes) and
//! prints the answer. The client blocks, so it runs off the async
//! runtime's workers.

use anyhow::{Context as _, Result, anyhow, bail};
use id_core::hex::hex_encode;
use id_core::login_binding::{AuthAccount, BindingAuthority, StoredBinding};
use id_store::LoginHttpClient;
use id_store::login_authorizer::{LoginRequest, LoginResponse};
use serde_json::{Value, json};

use crate::cli::login::{LoginBindingArgs, LoginCommand};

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
    }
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

    use ed25519_dalek::SigningKey;
    use id_core::login_binding::{BindingStatement, CustodyProfile, SignedBinding};
    use id_store::login_wire::{CONTENT_TYPE, encode_response};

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
    fn stub(body: Vec<u8>) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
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
                thread_seen.lock().unwrap().push(line.trim_end().to_owned());
                let mut reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {CONTENT_TYPE}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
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
}
