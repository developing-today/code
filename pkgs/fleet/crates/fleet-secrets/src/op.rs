//! The 1Password (`op` CLI) leg of the secrets chain: the
//! service-account token lookup, the token-carrying command
//! runner, the read source and the dual-write store.
//!
//! Split out of `lib.rs` for the production-line guard (#1411,
//! #17593): the public surface is unchanged — `lib.rs` re-exports
//! [`OpSource`], [`OpStore`] and [`OpTokenRunner`] at the crate
//! root, where they have always lived.

use super::*;

/// The 1Password service-account token for an `op` child,
/// resolved from an env value and a home dir: the env value when
/// non-empty, else the on-disk token files (the seat's
/// `.config/op/service-account-token`, then
/// `.config/1password/service-account-token`). This is the `op`
/// analogue of the broker-mirroring [`bws_token_from`] lookup, so
/// the op leg works for non-interactive callers without a shell
/// wrapper pre-loading the variable (#14151). The token is
/// returned trimmed; empty files and an empty env value count as
/// absent. Fleet never fetches this token from a vault itself: a
/// seat that keeps it in Bitwarden loads it into one of these
/// places (env or file) once, outside this crate.
pub(crate) fn op_token_from(env_value: Option<&str>, home: &Path) -> Option<String> {
    if let Some(t) = env_value {
        if !t.trim().is_empty() {
            return Some(t.trim().to_string());
        }
    }
    for rel in [
        ".config/op/service-account-token",
        ".config/1password/service-account-token",
    ] {
        if let Ok(t) = std::fs::read_to_string(home.join(rel)) {
            if !t.trim().is_empty() {
                return Some(t.trim().to_string());
            }
        }
    }
    None
}

/// The ambient lookup: this process's env + the fleet home dir.
fn op_service_account_token() -> Option<String> {
    op_token_from(
        std::env::var("OP_SERVICE_ACCOUNT_TOKEN").ok().as_deref(),
        &fleet_config::Config::home_dir(),
    )
}

/// A [`CommandRunner`] that hands the child the resolved 1Password
/// service-account token explicitly, mirroring [`BwsTokenRunner`]
/// (including its bounded subprocess wait, #14040). Before this
/// runner existed, the op leg inherited the ambient environment
/// only, so non-interactive callers without a shell wrapper
/// pre-loading `OP_SERVICE_ACCOUNT_TOKEN` failed every op read.
/// The runner always controls the variable: set from the resolved
/// token, or removed when no token resolves.
pub struct OpTokenRunner {
    token: Option<String>,
    timeout: Duration,
}

impl OpTokenRunner {
    pub fn from_environment() -> OpTokenRunner {
        OpTokenRunner {
            token: op_service_account_token(),
            timeout: SUBPROCESS_ATTEMPT_TIMEOUT,
        }
    }

    pub fn with_token(token: Option<String>) -> OpTokenRunner {
        OpTokenRunner {
            token,
            timeout: SUBPROCESS_ATTEMPT_TIMEOUT,
        }
    }

    /// The same runner with a caller-chosen subprocess ceiling --
    /// the shape tests use to prove a never-exiting child fails
    /// within the bound without waiting out the production one.
    pub fn with_timeout(mut self, timeout: Duration) -> OpTokenRunner {
        self.timeout = timeout;
        self
    }
}

impl CommandRunner for OpTokenRunner {
    fn run(&self, program: &str, args: &[&str]) -> Result<String, String> {
        let mut cmd = Command::new(program);
        cmd.args(args);
        match &self.token {
            Some(token) => {
                cmd.env("OP_SERVICE_ACCOUNT_TOKEN", token);
            }
            None => {
                cmd.env_remove("OP_SERVICE_ACCOUNT_TOKEN");
            }
        }
        let out = run_command_bounded(&mut cmd, self.timeout)?;
        if !out.status.success() {
            return Err(format!("exit status {}", out.status));
        }
        String::from_utf8(out.stdout).map_err(|_| "output not utf8".to_string())
    }
}

/// Source 3, opt-in: the 1Password CLI. One read per name:
/// `op read --no-newline op://<vault>/<name>/<field>`, so the item
/// title in the vault is the fleet secret name. It joins the default
/// chain where a vault is named, or — on a 1Password-provisioned
/// seat with no vault named — where discovery finds exactly one
/// visible vault (#17140), so a seat without 1Password keeps the
/// historical chain exactly.
///
/// Every `op` failure is `Unavailable`, never `NotFound`: the CLI
/// exits non-zero the same way for a missing item, a locked vault
/// and a signed-out session, and this crate does not read a child's
/// stderr (it could quote vault material) — so absence cannot be
/// told apart from a broken read here.
pub struct OpSource {
    vault: String,
    field: String,
    runner: Box<dyn CommandRunner>,
}

impl OpSource {
    /// Names the vault; setting it is what turns the source on.
    pub const VAULT_ENV: &'static str = "FLEET_OP_VAULT";
    /// Names the item field that holds the value.
    pub const FIELD_ENV: &'static str = "FLEET_OP_FIELD";
    /// 1Password's own default field for an API-credential item.
    pub const DEFAULT_FIELD: &'static str = "credential";

    /// The source for a vault and an optional field, or None where
    /// no usable vault is named. A vault or field that could not be
    /// one path segment of a secret reference turns the source off
    /// rather than reading from somewhere unintended.
    pub fn from_values(
        vault: Option<&str>,
        field: Option<&str>,
        runner: Box<dyn CommandRunner>,
    ) -> Option<OpSource> {
        let vault = vault.map(str::trim).filter(|v| Self::is_segment(v))?;
        let field = match field.map(str::trim).filter(|f| !f.is_empty()) {
            Some(f) if Self::is_segment(f) => f,
            Some(_) => return None,
            None => Self::DEFAULT_FIELD,
        };
        Some(OpSource {
            vault: vault.to_string(),
            field: field.to_string(),
            runner,
        })
    }

    pub fn from_environment() -> Option<OpSource> {
        let vault = std::env::var(Self::VAULT_ENV).ok();
        let field = std::env::var(Self::FIELD_ENV).ok();
        Self::from_values(
            vault.as_deref(),
            field.as_deref(),
            Box::new(OpTokenRunner::from_environment()),
        )
    }

    /// The source for a resolved fleet config (#14151): `[secrets]
    /// op_vault` / `op_field` name the vault, with `FLEET_OP_VAULT` /
    /// `FLEET_OP_FIELD` beating the file when both are set. The
    /// credential is the same self-loaded service-account token as
    /// [`OpSource::from_environment`].
    pub fn from_config(config: &fleet_config::Config) -> Option<OpSource> {
        let (vault, field) = Self::configured_vault_field(config, None);
        Self::from_values(
            vault.as_deref(),
            field.as_deref(),
            Box::new(OpTokenRunner::from_environment()),
        )
    }

    /// Resolve the vault and field shared by the Connect and CLI
    /// sources. An explicit per-call vault wins, then the environment,
    /// then the config aliases.
    pub(crate) fn configured_vault_field(
        config: &fleet_config::Config,
        selected_vault: Option<&str>,
    ) -> (Option<String>, Option<String>) {
        let env_vault = std::env::var(Self::VAULT_ENV)
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());
        let env_field = std::env::var(Self::FIELD_ENV)
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());
        let vault = selected_vault
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string)
            .or(env_vault)
            .or_else(|| config.secrets_op_vault());
        let field = env_field.or_else(|| config.secrets_op_field());
        (vault, field)
    }

    /// The backup-path source (#17140): [`OpSource::from_config`]
    /// first — a named vault always wins and never pays for a
    /// discovery call. With no vault named, a seat that is
    /// 1Password-provisioned (a service-account token resolves
    /// locally, the same lookup [`OpTokenRunner`] performs) discovers
    /// its vault via [`OpSource::discover`]. A seat with no token
    /// keeps the historical chain exactly: no `op` subprocess is
    /// spawned on its behalf.
    pub fn from_config_or_discovery(config: &fleet_config::Config) -> Option<OpSource> {
        if let Some(op) = Self::from_config(config) {
            return Some(op);
        }
        op_service_account_token()?;
        let (_, field) = Self::configured_vault_field(config, None);
        Self::discover(
            Box::new(OpTokenRunner::from_environment()),
            field.as_deref(),
        )
    }

    /// Discover the vault for an unnamed-vault seat: one
    /// `op vault list --format json` call through `runner`. The
    /// source is built only when the token can see **exactly one**
    /// vault — zero visible vaults means 1Password is not this
    /// seat's backup, and several means the vault must be named
    /// explicitly (`FLEET_OP_VAULT` / `[secrets] op_vault`) rather
    /// than guessed. Every failure — the CLI erroring, non-JSON
    /// output, an entry with no string `name` — is a silent
    /// no-source: discovery is a chain-construction convenience, and
    /// a broken `op` must not turn every resolve on the seat into a
    /// chain error. Once built, the source's own reads stay loud
    /// (`Unavailable`, never a fabricated `NotFound`).
    pub fn discover(runner: Box<dyn CommandRunner>, field: Option<&str>) -> Option<OpSource> {
        let raw = runner
            .run("op", &["vault", "list", "--format", "json"])
            .ok()?;
        let parsed: serde_json::Value = serde_json::from_str(&raw).ok()?;
        let vaults = parsed.as_array()?;
        let mut names = Vec::with_capacity(vaults.len());
        for vault in vaults {
            names.push(vault.get("name").and_then(|n| n.as_str())?);
        }
        if names.len() != 1 {
            return None;
        }
        Self::from_values(Some(names[0]), field, runner)
    }

    pub(crate) fn is_segment(s: &str) -> bool {
        !s.is_empty()
            && !s
                .chars()
                .any(|c| c == '/' || c == '?' || c == '#' || c.is_control())
    }

    /// The secret reference `op read` is given for a name.
    pub fn reference(&self, name: &str) -> String {
        format!("op://{}/{}/{}", self.vault, name, self.field)
    }

    /// The vault this source reads from.
    pub fn vault(&self) -> &str {
        &self.vault
    }

    /// The names in the vault (#10358 D8, S3): one
    /// `op item list --vault <v> --format json` call, titles only —
    /// no item values are ever requested. A reply that is not a JSON
    /// array of objects with string `title`s is a source failure,
    /// never a confident empty listing.
    pub fn list_names(&self) -> Result<Vec<String>, SecretError> {
        let unavailable = |detail: String| SecretError::Unavailable {
            source: "op",
            name: LIST_PSEUDO_NAME.to_string(),
            detail,
        };
        let raw = self
            .runner
            .run(
                "op",
                &["item", "list", "--vault", &self.vault, "--format", "json"],
            )
            .map_err(|d| unavailable(format!("op item list: {d}")))?;
        let parsed: serde_json::Value = serde_json::from_str(&raw)
            .map_err(|_| unavailable("op item list: output is not JSON".to_string()))?;
        let items = parsed
            .as_array()
            .ok_or_else(|| unavailable("op item list: output is not a JSON array".to_string()))?;
        let mut names = Vec::with_capacity(items.len());
        for item in items {
            let title = item.get("title").and_then(|t| t.as_str()).ok_or_else(|| {
                unavailable("op item list: an item has no string \"title\"".to_string())
            })?;
            names.push(title.to_string());
        }
        Ok(names)
    }
}

impl SecretSource for OpSource {
    fn source_name(&self) -> &'static str {
        "op"
    }

    fn resolve(&self, name: &str) -> Result<SecretValue, SecretError> {
        validate_name(name)?;
        let unavailable = |detail: String| SecretError::Unavailable {
            source: "op",
            name: name.to_string(),
            detail,
        };
        let reference = self.reference(name);
        let value = self
            .runner
            .run("op", &["read", "--no-newline", &reference])
            .map_err(|d| unavailable(format!("op read: {d}")))?;
        if value.is_empty() {
            return Err(unavailable("op read: empty value".to_string()));
        }
        Ok(SecretValue(value))
    }
}

/// The write counterpart of [`OpSource`] (#17143): stores a value
/// under a name in one 1Password vault, through the same `op` CLI
/// and runner. This is the mirror write path the dual-write `put`
/// uses; before it existed, `fleet secrets set --store 1password`
/// was refused outright for lack of an `op` write path (#15433).
///
/// The item shape mirrors what [`OpSource`] reads: an item titled
/// `name` whose `field` (default `credential`, the API Credential
/// category's own field) holds the value, so a store is immediately
/// resolvable through the ordinary read chain. Storing over an
/// existing title edits that item in place. Like [`BwsStore`], the
/// value passes through the `op` child's argv (op has no stdin
/// value input) and nowhere else — never in this process's argv, a
/// file, output or an error — and the store verifies its work by
/// reading the name back through `op read` and comparing in memory.
pub struct OpStore {
    vault: String,
    field: String,
    runner: Box<dyn CommandRunner>,
}

impl OpStore {
    /// The store for a vault and an optional field, under exactly
    /// [`OpSource::from_values`]'s rules (a named vault that could
    /// not be one segment of a secret reference turns the store
    /// off rather than writing somewhere unintended).
    pub fn from_values(
        vault: Option<&str>,
        field: Option<&str>,
        runner: Box<dyn CommandRunner>,
    ) -> Option<OpStore> {
        let source = OpSource::from_values(vault, field, runner)?;
        Some(OpStore {
            vault: source.vault,
            field: source.field,
            runner: source.runner,
        })
    }

    /// The store for a resolved fleet config, under
    /// [`OpSource::from_config`]'s rules.
    pub fn from_config(config: &fleet_config::Config) -> Option<OpStore> {
        let source = OpSource::from_config(config)?;
        Some(OpStore {
            vault: source.vault,
            field: source.field,
            runner: source.runner,
        })
    }

    /// The store for a config under [`OpSource::from_config_or_discovery`]'s
    /// rules: a named vault wins; otherwise a 1Password-provisioned
    /// seat discovers its single visible vault. A seat with no
    /// service-account token gets no store — dual-write is
    /// impossible there and `put` must say so, never write one side
    /// silently.
    pub fn from_config_or_discovery(config: &fleet_config::Config) -> Option<OpStore> {
        let source = OpSource::from_config_or_discovery(config)?;
        Some(OpStore {
            vault: source.vault,
            field: source.field,
            runner: source.runner,
        })
    }

    /// The vault this store writes to.
    pub fn vault(&self) -> &str {
        &self.vault
    }

    /// The `op://` reference a store under `name` is read back by.
    fn reference(&self, name: &str) -> String {
        format!("op://{}/{}/{}", self.vault, name, self.field)
    }

    /// Store `value` under `name`, replacing any existing item of
    /// that title in the vault. Errors are value-free.
    pub fn store(&self, name: &str, value: &str) -> Result<(), SecretError> {
        self.store_inner(name, value, None)
    }

    /// Store with a sync stamp (#17143) carried in the item's notes
    /// at write time — the 1Password counterpart of
    /// [`BwsStore::store_with_note`]. The stamp is verified on the
    /// read-back exactly like the value.
    pub fn store_with_note(&self, name: &str, value: &str, note: &str) -> Result<(), SecretError> {
        self.store_inner(name, value, Some(note))
    }

    fn store_inner(&self, name: &str, value: &str, note: Option<&str>) -> Result<(), SecretError> {
        validate_name(name)?;
        let unavailable = |detail: String| SecretError::Unavailable {
            source: "op",
            name: name.to_string(),
            detail,
        };
        if value.is_empty() {
            return Err(unavailable("refusing to store an empty value".to_string()));
        }
        // Find the existing item of this title, if any: one
        // metadata-only list call, the same shape OpSource::list_names
        // parses. A reply that is not that shape is a source
        // failure, never a confident "absent" that would create a
        // duplicate title.
        let list_raw = self
            .runner
            .run(
                "op",
                &["item", "list", "--vault", &self.vault, "--format", "json"],
            )
            .map_err(|d| unavailable(format!("op item list: {d}")))?;
        let existing_id =
            op_listed_id(&list_raw, name).map_err(|d| unavailable(format!("op item list: {d}")))?;
        let assignment = format!("{}={}", self.field, value);
        let note_assignment = note.map(|n| format!("notesPlain={n}"));
        match existing_id {
            Some(id) => {
                let mut args: Vec<&str> = vec!["item", "edit", &id, "--vault", &self.vault];
                args.push(&assignment);
                if let Some(note_assignment) = &note_assignment {
                    args.push(note_assignment);
                }
                self.runner
                    .run("op", &args)
                    .map_err(|d| unavailable(format!("op item edit: {d}")))?;
            }
            None => {
                let mut args: Vec<&str> = vec![
                    "item",
                    "create",
                    "--category",
                    "API Credential",
                    "--title",
                    name,
                    "--vault",
                    &self.vault,
                ];
                args.push(&assignment);
                if let Some(note_assignment) = &note_assignment {
                    args.push(note_assignment);
                }
                self.runner
                    .run("op", &args)
                    .map_err(|d| unavailable(format!("op item create: {d}")))?;
            }
        }
        // Verify by reading the name back; the comparison happens in
        // memory and the value is never printed either way.
        let reference = self.reference(name);
        let stored = self
            .runner
            .run("op", &["read", "--no-newline", &reference])
            .map_err(|d| unavailable(format!("op read: {d}")))?;
        if stored != value {
            return Err(unavailable(
                "op store: the value read back does not match what was stored".to_string(),
            ));
        }
        Ok(())
    }
}

/// The id of the `op item list` entry titled `name`, or None when no
/// entry carries that title. The list reply is metadata-only; an
/// entry with no string `title` is a shape failure (Err), matching
/// [`OpSource::list_names`]'s refusal to guess.
fn op_listed_id(list_raw: &str, name: &str) -> Result<Option<String>, String> {
    let parsed: serde_json::Value =
        serde_json::from_str(list_raw).map_err(|_| "output is not JSON".to_string())?;
    let items = parsed
        .as_array()
        .ok_or_else(|| "output is not a JSON array".to_string())?;
    let mut found = None;
    for item in items {
        let title = item
            .get("title")
            .and_then(|t| t.as_str())
            .ok_or_else(|| "an item has no string \"title\"".to_string())?;
        if title == name {
            let id = item
                .get("id")
                .and_then(|i| i.as_str())
                .ok_or_else(|| "the matching item has no string \"id\"".to_string())?;
            found = Some(id.to_string());
        }
    }
    Ok(found)
}
