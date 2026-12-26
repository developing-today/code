//! Contract tests pinning `WANTS_PROTOCOL.md` Section 5 (`Admission locks`)
//! against `id_caps::admission_lock` and `id_worlds::world` runtime behavior
//! (`Refs #21488`, `Refs #6015`, `Refs #20792`, `Refs #1068`).
//!
//! ABI scope: host-side native Rust integration test exercising `WorldHandle`
//! admission locks, account tags, and `id_caps::admission_lock::validate_lock`
//! in-process. Does not export or invoke Wasm32 guest `plaza_*`, browser Wasm32
//! `web_*`, or native `x64musl` stdio FFI symbols.

use id_caps::admission_lock::{LockError, LockExpr, LockRef, Verb, validate_lock};
use id_worlds::world::{Authority, WorldCore, WorldHandle, WorldLimits, WorldScopes};

fn run_async<F>(fut: F) -> anyhow::Result<()>
where
    F: std::future::Future<Output = anyhow::Result<()>>,
{
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    rt.block_on(fut)
}

fn spawn_world_with_alice() -> anyhow::Result<(WorldHandle, String)> {
    let mut core = WorldCore::new("wants-sec5-contract-world", WorldLimits::default())?;
    let (credential, _) = core.directory_mut().sign_up("Alice")?;
    let Some(account_id) = core.directory().account_for(&credential) else {
        anyhow::bail!("missing account id after sign_up");
    };
    Ok((WorldHandle::spawn(core), account_id))
}

#[test]
fn world_lock_rejects_all_zero_key_even_though_id_caps_accepts_it() -> anyhow::Result<()> {
    let zero_key = "0".repeat(64);
    let lock = LockExpr::Key(zero_key);

    // `id_caps::admission_lock::validate_lock` checks only 64-hex length and characters.
    anyhow::ensure!(
        validate_lock(&lock).is_ok(),
        "id_caps::admission_lock::validate_lock accepts 64-hex all-zero key"
    );

    run_async(async move {
        let (handle, _alice) = spawn_world_with_alice()?;
        let err = match handle
            .set_world_lock(Authority::Admin, Verb::Speak, lock)
            .await
        {
            Ok(v) => anyhow::bail!("expected all-zero key refusal, got version {v}"),
            Err(e) => e,
        };
        let msg = format!("{err}");
        anyhow::ensure!(
            msg.contains("all-zero key"),
            "expected all-zero key refusal message, got: {msg}"
        );
        handle.shutdown().await?;
        Ok(())
    })
}

#[test]
fn world_lock_add_tag_accepts_surrounding_whitespace_while_validate_lock_rejects_it()
-> anyhow::Result<()> {
    let padded_tag = " muted ".to_owned();
    let tag_lock = LockExpr::Tag(padded_tag.clone());

    // Section 5.1 forbids leading/trailing whitespace in new lock names (`lock.bad_name`).
    anyhow::ensure!(
        validate_lock(&tag_lock) == Err(LockError::BadName),
        "validate_lock must reject leading/trailing whitespace with LockError::BadName"
    );

    run_async(async move {
        let (handle, alice) = spawn_world_with_alice()?;

        // Drift pinned: `WorldCore::check_tag` does not reject leading/trailing whitespace,
        // so `add_tag` succeeds even though no newly authored `{ tag = " muted " }` lock can match it.
        let added = handle
            .add_tag(Authority::Admin, alice, padded_tag)
            .await?;
        anyhow::ensure!(added, "add_tag currently accepts surrounding whitespace");

        let err = match handle
            .set_world_lock(Authority::Admin, Verb::Speak, tag_lock)
            .await
        {
            Ok(v) => anyhow::bail!("expected lock.bad_name refusal, got version {v}"),
            Err(e) => e,
        };
        let msg = format!("{err}");
        anyhow::ensure!(
            msg.contains("lock.bad_name"),
            "expected lock.bad_name in set_world_lock error, got: {msg}"
        );

        handle.shutdown().await?;
        Ok(())
    })
}

#[test]
fn world_lock_indirect_non_world_domain_and_unwired_member_fail_closed() -> anyhow::Result<()> {
    run_async(async move {
        let (handle, alice) = spawn_world_with_alice()?;

        // Parcel/room domains are documented in Section 5 but gated on #6015 in `id-worlds`:
        // an indirect lock referencing `parcel:stage` is legal to save (missing target) and
        // fails closed during evaluation.
        let parcel_ref = LockExpr::Lock(LockRef {
            domain: "parcel:stage".to_owned(),
            verb: Verb::Speak,
        });
        let v_parcel = handle
            .set_world_lock(Authority::Admin, Verb::Speak, parcel_ref.clone())
            .await?;
        anyhow::ensure!(v_parcel == 1, "first speak lock version must be 1");

        let parcel_decision = handle
            .test_world_lock(
                Authority::Admin,
                Verb::Speak,
                alice.clone(),
                Some(WorldScopes::CHAT),
            )
            .await?;
        anyhow::ensure!(parcel_decision.locked, "speak lock must report locked=true");
        anyhow::ensure!(
            !parcel_decision.admitted,
            "indirect reference to non-world domain must fail closed"
        );
        anyhow::ensure!(
            parcel_decision.deciding == Some(parcel_ref),
            "deciding atom must identify the unresolved parcel lock reference"
        );

        // Writer sets are not yet world state in `WorldCore::account_facts`, so `member`
        // atoms save cleanly and fail closed.
        let writer_set_lock = LockExpr::Member("ab".repeat(32));
        let v_member = handle
            .set_world_lock(Authority::Admin, Verb::Enter, writer_set_lock.clone())
            .await?;
        anyhow::ensure!(v_member == 1, "first enter lock version must be 1");

        let member_decision = handle
            .test_world_lock(
                Authority::Admin,
                Verb::Enter,
                alice,
                Some(WorldScopes::JOIN),
            )
            .await?;
        anyhow::ensure!(member_decision.locked, "enter lock must report locked=true");
        anyhow::ensure!(
            !member_decision.admitted,
            "unwired member atom must fail closed"
        );
        anyhow::ensure!(
            member_decision.deciding == Some(writer_set_lock),
            "deciding atom must identify the failing member atom"
        );

        handle.shutdown().await?;
        Ok(())
    })
}

#[test]
fn world_lock_save_refusals_emit_section52_stable_codes_and_scope_narrowing() -> anyhow::Result<()>
{
    run_async(async move {
        let (handle, alice) = spawn_world_with_alice()?;

        let cases: [(&str, LockExpr); 4] = [
            (
                "lock.negated_presented_fact",
                LockExpr::Not(Box::new(LockExpr::Scope("chat".to_owned()))),
            ),
            ("lock.unknown_scope", LockExpr::Scope("teleport".to_owned())),
            ("lock.bad_key", LockExpr::Key("not-64-hex".to_owned())),
            (
                "lock.cycle",
                LockExpr::Lock(LockRef {
                    domain: "world".to_owned(),
                    verb: Verb::Speak,
                }),
            ),
        ];

        for (expected_code, bad_lock) in cases {
            let err = match handle
                .set_world_lock(Authority::Admin, Verb::Speak, bad_lock)
                .await
            {
                Ok(v) => anyhow::bail!("expected {expected_code}, got version {v}"),
                Err(e) => e,
            };
            let msg = format!("{err}");
            anyhow::ensure!(
                msg.contains(expected_code),
                "expected {expected_code} in refusal message, got: {msg}"
            );
        }

        // Valid `scope` lock narrows against presented `WorldScopes`.
        let scope_lock = LockExpr::Scope("chat".to_owned());
        let v1 = handle
            .set_world_lock(Authority::Admin, Verb::Speak, scope_lock)
            .await?;
        anyhow::ensure!(v1 == 1, "expected version 1 for valid scope lock");

        let no_scopes = handle
            .test_world_lock(Authority::Admin, Verb::Speak, alice.clone(), None)
            .await?;
        anyhow::ensure!(no_scopes.locked && !no_scopes.admitted);

        let join_only = handle
            .test_world_lock(
                Authority::Admin,
                Verb::Speak,
                alice.clone(),
                Some(WorldScopes::JOIN),
            )
            .await?;
        anyhow::ensure!(join_only.locked && !join_only.admitted);

        let with_chat = handle
            .test_world_lock(
                Authority::Admin,
                Verb::Speak,
                alice,
                Some(WorldScopes::CHAT),
            )
            .await?;
        anyhow::ensure!(with_chat.locked && with_chat.admitted);

        handle.shutdown().await?;
        Ok(())
    })
}
