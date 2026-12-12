//! `id setup`: create a native ID through the setup ceremony (#5884 §7,
//! #20411).
//!
//! The ceremony generates the key into its key file, records the chosen
//! custody variant, shows the ten recovery codes once under the #5888
//! §7.1 disclosure, asks for one of them back, then signs and publishes
//! the genesis record. Nothing presents the ID as created until the
//! record is published. A key file with no published record is an
//! incomplete setup: `--resume` finishes it with the same key and
//! `--abort` deletes it; setup never generates over it.

use std::io::{BufRead, Write};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, Result, anyhow, bail};
use id_core::hex::hex_encode;
use id_core::recovery_codes::RecoverySlot;
use id_core::setup_ceremony::{
    Begin, CeremonyEntropy, CeremonyError, GenesisPublisher, KeyCustody, OsEntropy, SetupCeremony,
};
use id_core::setup_statement::{AdvisoryDay, CustodyVariant};
use id_store::setup_custody::FileKeyCustody;
use id_store::setup_journal::DirGenesisPublisher;

use crate::cli::SetupArgs;

/// How many times a wrong typed-back code may be retried before setup
/// stops, leaving the ceremony incomplete for `--resume` or `--abort`.
pub const TRANSCRIPTION_ATTEMPTS: usize = 3;

/// The #5888 §7.1 disclosure, shown before the codes are handed over.
pub const SETUP_DISCLOSURE: &str = "\
Keep these ten codes: they can get you back in if you lose access to your current key.
If you still have your current key, you can keep using this ID and authorize a new code \
set. If you no longer have access to that key, one unused code from the most recently \
generated set can start recovery on a new device; recovery needs an online, anchored \
claim and a 72-hour wait. If you have no access to the current key, no unused code from \
the current set, and no other recovery path, nobody can unlock this ID. Not us, not \
support, not the developers. There is no reset and no back door. Your ID is \
unrecoverable.

If a service holds your current key, it can keep acting as you and can cancel a code \
recovery before it settles. These codes do not force that service to let you leave. \
Read the service-held-key warning before choosing that custody option.";

/// The #5888 §3.4 storage guidance, printed with the codes.
pub const STORAGE_GUIDANCE: &str = "\
Print or write these down. Keep two copies in two different places — somewhere you \
would keep a passport or a spare house key. Don't keep them only on the device that \
holds your ID, and don't keep all ten in one digital note or photo: that is one place. \
A password manager is fine as one of the two copies, not as the only one.";

/// What `id setup` ended with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetupOutcome {
    /// The genesis record was published: the ID now exists.
    Created([u8; 32]),
    /// The held key's ID was already published; nothing changed.
    AlreadyCreated([u8; 32]),
    /// An incomplete setup was abandoned and its key file deleted.
    Aborted([u8; 32]),
}

/// Run `id setup` against the terminal and the OS random source.
pub async fn cmd_setup(args: SetupArgs) -> Result<()> {
    let custody = FileKeyCustody::new(&args.key_file);
    let publisher = DirGenesisPublisher::new(&args.journal);
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    let mut output = std::io::stdout().lock();
    run_setup(
        &SetupRequest {
            variant: args.variant,
            resume: args.resume,
            abort: args.abort,
            now_unix_seconds: now_unix_seconds()?,
        },
        custody,
        publisher,
        &mut OsEntropy,
        &mut input,
        &mut output,
    )?;
    Ok(())
}

fn now_unix_seconds() -> Result<u64> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .context("system clock is before 1970")?
        .as_secs())
}

/// The choices one `id setup` run was given.
#[derive(Debug, Clone, Copy)]
pub struct SetupRequest {
    /// The custody variant to attest; needed unless aborting.
    pub variant: Option<CustodyVariant>,
    /// Finish an incomplete setup with its existing key.
    pub resume: bool,
    /// Abandon an incomplete setup.
    pub abort: bool,
    /// Now, for the genesis record's day-granular `created_at`.
    pub now_unix_seconds: u64,
}

/// The ceremony itself, over any custody, publisher, entropy and
/// terminal. Codes go to `output` once and are never written elsewhere.
pub fn run_setup<C, P>(
    request: &SetupRequest,
    custody: C,
    publisher: P,
    entropy: &mut impl CeremonyEntropy,
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> Result<SetupOutcome>
where
    C: KeyCustody,
    P: GenesisPublisher,
{
    if !request.abort && request.variant.is_none() {
        bail!("choose a custody variant with --variant b, c or d-ready");
    }
    if (request.resume || request.abort) && custody.load()?.is_none() {
        bail!(
            "there is no incomplete setup to {}: no native ID key file exists",
            if request.abort { "abort" } else { "resume" }
        );
    }
    let mut ceremony = match SetupCeremony::begin(custody, publisher, entropy)? {
        Begin::AlreadyCreated { identity } => {
            if request.abort {
                bail!(
                    "ID {} is already published and is never rolled back; there is nothing to abort",
                    hex_encode(&identity)
                );
            }
            writeln!(
                output,
                "This ID already exists: {}. Nothing was changed.",
                hex_encode(&identity)
            )?;
            return Ok(SetupOutcome::AlreadyCreated(identity));
        }
        Begin::Incomplete(incomplete) => {
            let identity = incomplete.identity();
            if request.abort {
                incomplete.abort()?;
                writeln!(
                    output,
                    "Abandoned the incomplete setup for {}: its key file was deleted and nothing was published.",
                    hex_encode(&identity)
                )?;
                return Ok(SetupOutcome::Aborted(identity));
            }
            if !request.resume {
                bail!(
                    "an incomplete setup holds key {} with no published genesis; run `id setup --resume` to finish it with the same key, or `id setup --abort` to delete it",
                    hex_encode(&identity)
                );
            }
            incomplete.resume()
        }
        Begin::Fresh(ceremony) => *ceremony,
    };

    let variant = request
        .variant
        .ok_or_else(|| anyhow!("choose a custody variant with --variant b, c or d-ready"))?;
    ceremony.attest_variant(variant)?;

    writeln!(output, "{SETUP_DISCLOSURE}")?;
    writeln!(output)?;
    let challenge = {
        let shown = ceremony.show_codes(entropy)?;
        for slot in RecoverySlot::all() {
            let printed = shown.codes.code(slot).printed();
            writeln!(output, "  {:<13}  {}", slot.label(), printed.as_str())?;
        }
        shown.challenge
    };
    writeln!(output)?;
    writeln!(output, "{STORAGE_GUIDANCE}")?;
    writeln!(output)?;
    output.flush()?;

    prove_transcription(&mut ceremony, challenge, input, output)?;

    let created_at = AdvisoryDay::containing(request.now_unix_seconds);
    let identity = ceremony.publish(created_at).map_err(|err| {
        anyhow!(
            "{err}; nothing was presented as created. Run `id setup --resume` to try again (new codes will be shown) or `id setup --abort`"
        )
    })?;
    writeln!(output, "Your ID is created: {}", hex_encode(&identity))?;
    Ok(SetupOutcome::Created(identity))
}

fn prove_transcription<C, P>(
    ceremony: &mut SetupCeremony<C, P>,
    challenge: RecoverySlot,
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> Result<()>
where
    C: KeyCustody,
    P: GenesisPublisher,
{
    for attempt in 1..=TRANSCRIPTION_ATTEMPTS {
        write!(
            output,
            "To check you can read them back, type {}: ",
            challenge.label()
        )?;
        output.flush()?;
        let mut line = zeroize::Zeroizing::new(String::new());
        if input.read_line(&mut line)? == 0 {
            bail!(
                "setup stopped before the code was typed back; nothing was published. Run `id setup --resume` (new codes will be shown) or `id setup --abort`"
            );
        }
        match ceremony.prove_transcription(line.trim()) {
            Ok(()) => return Ok(()),
            Err(err @ (CeremonyError::WrongCode(_) | CeremonyError::NotACode(_))) => {
                writeln!(output, "{err}.")?;
                if attempt == TRANSCRIPTION_ATTEMPTS {
                    bail!(
                        "the code was not typed back after {TRANSCRIPTION_ATTEMPTS} tries; nothing was published. Run `id setup --resume` (new codes will be shown) or `id setup --abort`"
                    );
                }
            }
            Err(err) => return Err(err.into()),
        }
    }
    Ok(())
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;
    use id_core::recovery_codes::{GeneratedRecoveryCodes, RECOVERY_SEED_LEN};
    use std::path::Path;

    const KEY_SEED: [u8; 32] = [42; 32];
    const CHALLENGE: usize = 7;
    const NOW: u64 = 1_796_601_600 + 3_600;

    /// Deterministic entropy, so the test knows the codes in advance.
    struct Fixed;

    impl CeremonyEntropy for Fixed {
        fn key_seed(&mut self) -> [u8; 32] {
            KEY_SEED
        }
        fn code_seed(&mut self, slot: RecoverySlot) -> [u8; RECOVERY_SEED_LEN] {
            [slot.index() + 1; RECOVERY_SEED_LEN]
        }
        fn challenge_index(&mut self) -> usize {
            CHALLENGE
        }
    }

    fn identity() -> [u8; 32] {
        SigningKey::from_bytes(&KEY_SEED).verifying_key().to_bytes()
    }

    fn codes() -> GeneratedRecoveryCodes {
        GeneratedRecoveryCodes::from_entropy(&identity(), |slot| {
            [slot.index() + 1; RECOVERY_SEED_LEN]
        })
    }

    fn challenge_code() -> String {
        let slot = RecoverySlot::all().nth(CHALLENGE).unwrap();
        codes().code(slot).printed().as_str().to_owned()
    }

    fn request(variant: Option<CustodyVariant>, resume: bool, abort: bool) -> SetupRequest {
        SetupRequest {
            variant,
            resume,
            abort,
            now_unix_seconds: NOW,
        }
    }

    fn run(dir: &Path, request: &SetupRequest, typed: &str) -> (Result<SetupOutcome>, String) {
        let mut input = typed.as_bytes();
        let mut output = Vec::new();
        let result = run_setup(
            request,
            FileKeyCustody::new(dir.join("native.key")),
            DirGenesisPublisher::new(dir.join("journal")),
            &mut Fixed,
            &mut input,
            &mut output,
        );
        (result, String::from_utf8(output).unwrap())
    }

    fn record(dir: &Path) -> std::path::PathBuf {
        DirGenesisPublisher::new(dir.join("journal")).record_path(&identity())
    }

    #[test]
    fn setup_shows_codes_once_and_publishes_the_genesis() {
        let dir = tempfile::tempdir().unwrap();
        let typed = format!("{}\n", challenge_code().to_lowercase());
        let (result, output) = run(
            dir.path(),
            &request(Some(CustodyVariant::C), false, false),
            &typed,
        );
        assert_eq!(result.unwrap(), SetupOutcome::Created(identity()));
        // Oracle: the #5888 §7.1 copy, then every generated code.
        let disclosure_at = output.find(SETUP_DISCLOSURE).unwrap();
        let codes = codes();
        for slot in RecoverySlot::all() {
            let printed = codes.code(slot).printed();
            let at = output.find(printed.as_str()).unwrap();
            assert!(at > disclosure_at, "codes follow the disclosure");
            assert_eq!(output.matches(printed.as_str()).count(), 1);
        }
        assert!(output.contains(STORAGE_GUIDANCE));
        assert!(output.contains("type Code 8 of 10"));
        assert!(output.ends_with(&format!(
            "Your ID is created: {}\n",
            hex_encode(&identity())
        )));
        // The public record is written; the codes are not.
        let bytes = std::fs::read(record(dir.path())).unwrap();
        let canonical = codes
            .code(RecoverySlot::all().next().unwrap())
            .canonical()
            .to_owned();
        assert!(
            !bytes
                .windows(canonical.len())
                .any(|w| w == canonical.as_bytes())
        );
        assert!(dir.path().join("native.key").exists());

        let (again, output) = run(
            dir.path(),
            &request(Some(CustodyVariant::C), false, false),
            "",
        );
        assert_eq!(again.unwrap(), SetupOutcome::AlreadyCreated(identity()));
        assert!(output.contains("already exists"));
        let (abort, _) = run(dir.path(), &request(None, false, true), "");
        assert!(abort.unwrap_err().to_string().contains("never rolled back"));
    }

    #[test]
    fn wrong_codes_leave_an_incomplete_setup_that_resumes_with_the_same_key() {
        let dir = tempfile::tempdir().unwrap();
        let wrong = "0000-0000-0000-0000-0000\n".repeat(TRANSCRIPTION_ATTEMPTS);
        let (result, output) = run(
            dir.path(),
            &request(Some(CustodyVariant::B), false, false),
            &wrong,
        );
        assert!(result.unwrap_err().to_string().contains("--resume"));
        assert_eq!(
            output
                .matches("that is not the code for Code 8 of 10")
                .count(),
            TRANSCRIPTION_ATTEMPTS
        );
        assert!(!record(dir.path()).exists(), "nothing is published");
        assert!(dir.path().join("native.key").exists());

        let (plain, _) = run(
            dir.path(),
            &request(Some(CustodyVariant::B), false, false),
            "",
        );
        let refused = plain.unwrap_err().to_string();
        assert!(refused.contains("incomplete setup") && refused.contains(&hex_encode(&identity())));

        let typed = format!("{}\n", challenge_code());
        let (resumed, _) = run(
            dir.path(),
            &request(Some(CustodyVariant::B), true, false),
            &typed,
        );
        assert_eq!(resumed.unwrap(), SetupOutcome::Created(identity()));
        assert!(record(dir.path()).exists());
    }

    #[test]
    fn abort_deletes_only_an_unpublished_key() {
        let dir = tempfile::tempdir().unwrap();
        let (stopped, _) = run(
            dir.path(),
            &request(Some(CustodyVariant::DReady), false, false),
            "",
        );
        assert!(
            stopped
                .unwrap_err()
                .to_string()
                .contains("before the code was typed back")
        );
        let (aborted, output) = run(dir.path(), &request(None, false, true), "");
        assert_eq!(aborted.unwrap(), SetupOutcome::Aborted(identity()));
        assert!(output.contains("nothing was published"));
        assert!(!dir.path().join("native.key").exists());
        assert!(!record(dir.path()).exists());
        let (again, _) = run(dir.path(), &request(None, false, true), "");
        assert!(
            again
                .unwrap_err()
                .to_string()
                .contains("no incomplete setup to abort")
        );
        let (resume, _) = run(
            dir.path(),
            &request(Some(CustodyVariant::B), true, false),
            "",
        );
        assert!(
            resume
                .unwrap_err()
                .to_string()
                .contains("no incomplete setup to resume")
        );
    }

    #[test]
    fn a_variant_is_required_before_any_key_is_made() {
        let dir = tempfile::tempdir().unwrap();
        let (result, _) = run(dir.path(), &request(None, false, false), "");
        assert!(result.unwrap_err().to_string().contains("--variant"));
        assert!(!dir.path().join("native.key").exists());
    }
}
