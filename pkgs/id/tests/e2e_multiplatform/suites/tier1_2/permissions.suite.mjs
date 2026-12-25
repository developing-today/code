import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { MissingArtifactError } from '../../lib/assertions.mjs';

export const suiteMeta = {
  suite: 'permissions',
  name: 'Purity Classification, Containment, Introspection & Two-Key Permission Gates',
  tier: [1, 2],
  description:
    'Verifies purity classification (#66), Embed vs Integrate propagation (#67/#3), 4-tier layout introspection ladder & sensor gate (#68/#4), provider registry exit proof (#10), transitive capability gate & runtime feature-object attachment (#69), Play Store permission UX, and two-key client gates (#70/#16) against real id-caps, id-core, and embed.mjs APIs.',
  features: [66, 67, 68, 69, 70],
  edgeCases: ['#3', '#4', '#10', '#16'],
};

async function importFreshEsm(filePath) {
  const url = `${pathToFileURL(filePath).href}?v=${Date.now()}_${Math.random().toString(36).slice(2)}`;
  return import(url);
}

async function loadEmbedModule(ctx) {
  const embedPath = path.join(ctx.repoRoot, 'pkgs', 'id', 'examples', 'roc-web-wasm', 'web', 'embed.mjs');
  ctx.assert.assertFileExists(embedPath, 'roc-web-wasm embed.mjs');
  return importFreshEsm(embedPath);
}

function resolveAnyWebWasm(ctx) {
  const mods = ctx.targets?.wasmModules ?? {};
  for (const appId of ['core-platform-demo', 'layout', 'tic-tac-toe', 'chess', 'checkers', 'space-invaders', 'demo']) {
    const candidate = mods[`${appId}:web`];
    if (candidate && fs.existsSync(candidate)) return candidate;
  }
  throw new MissingArtifactError('WASM module (*:web)', path.join(ctx.repoRoot, 'pkgs', 'id', 'apps'));
}

export function getTests() {
  return [
    // =========================================================================
    // TIER 1 (5 tests)
    // =========================================================================
    {
      id: 'permissions.purity.classification_and_unknown_fail_closed',
      tier: 1,
      suite: 'permissions',
      features: [66],
      edgeCases: ['#16'],
      title: 'Purity classification separates Pure vs 5 ImpurityKinds and fails closed on unregistered/*/<unknown> caps',
      tags: ['purity', 'id-caps', 'rust-probe', 'fail-closed', 'edge-case-16'],
      async run(ctx) {
        // 1. Offline Rust contract probe against real pkgs/id/crates/id-caps APIs
        const rustProbe = await ctx.probes.rust.runRustContractProbe({
          id: 'permissions-id-caps-purity-classification',
          repoRoot: ctx.repoRoot,
          deps: ['id-caps'],
          features: { 'id-caps': ['test-provider'] },
          timeoutMs: Math.min(ctx.timeoutMs, 180000),
          mainRs: `
use std::collections::BTreeSet;
use id_caps::cap_class::CAP_CLASS_TABLE_VERSION;
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::{
    CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_NAME, ImpurityKind, PROVIDER_REGISTRY, PurityClass,
    TEST_PROVIDER_NAME, UNKNOWN_CAP_USAGE_KEY,
};

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn main() {
    assert_eq!(CAP_CLASS_TABLE_VERSION, 3);

    // All 14 Pure platform modules and structural layout capabilities
    for pure_cap in [
        "Key", "Screen", "RocJson", "RocGrid", "RocCap", "RocText", "Term",
        "Ui", "Line", "LayoutPure", "Qr", "Pdf", "layout.self", "embed.slot",
    ] {
        assert_eq!(
            PROVIDER_REGISTRY.purity_for_name(pure_cap),
            PurityClass::Pure,
            "{pure_cap} must classify as Pure"
        );
    }

    // All 5 ImpurityKinds
    assert_eq!(PROVIDER_REGISTRY.purity_for_name("time.now"), PurityClass::Impure(ImpurityKind::Nondeterministic));
    assert_eq!(PROVIDER_REGISTRY.purity_for_name("time.tick"), PurityClass::Impure(ImpurityKind::Nondeterministic));
    assert_eq!(PROVIDER_REGISTRY.purity_for_name("kv.get"), PurityClass::Impure(ImpurityKind::AmbientRead));
    assert_eq!(PROVIDER_REGISTRY.purity_for_name("layout.inspect.page"), PurityClass::Impure(ImpurityKind::AmbientRead));
    assert_eq!(PROVIDER_REGISTRY.purity_for_name("layout.inspect.pages"), PurityClass::Impure(ImpurityKind::AmbientRead));
    assert_eq!(PROVIDER_REGISTRY.purity_for_name("layout.inspect.background"), PurityClass::Impure(ImpurityKind::AmbientRead));
    assert_eq!(PROVIDER_REGISTRY.purity_for_name(CLIENT_FILE_READ_NAME), PurityClass::Impure(ImpurityKind::AmbientRead));
    assert_eq!(PROVIDER_REGISTRY.purity_for_name("kv.set"), PurityClass::Impure(ImpurityKind::StateWrite));
    assert_eq!(PROVIDER_REGISTRY.purity_for_name("stream.post"), PurityClass::Impure(ImpurityKind::StateWrite));
    assert_eq!(PROVIDER_REGISTRY.purity_for_name("http.fetch"), PurityClass::Impure(ImpurityKind::ExternalIo));
    assert_eq!(PROVIDER_REGISTRY.purity_for_name("exec.python"), PurityClass::Impure(ImpurityKind::ExternalIo));
    assert_eq!(PROVIDER_REGISTRY.purity_for_name(CLIENT_NOTIFY_NAME), PurityClass::Impure(ImpurityKind::ExternalIo));
    assert_eq!(PROVIDER_REGISTRY.purity_for_name("ipc.call"), PurityClass::Impure(ImpurityKind::CrossAppBridge));
    assert_eq!(PROVIDER_REGISTRY.purity_for_name("layout.integrate"), PurityClass::Impure(ImpurityKind::CrossAppBridge));
    assert_eq!(PROVIDER_REGISTRY.purity_for_name("portal.send"), PurityClass::Impure(ImpurityKind::CrossAppBridge));

    // Fail-closed unknown classification (#16)
    for unk in ["rogue.unregistered", "*", UNKNOWN_CAP_USAGE_KEY, TEST_PROVIDER_NAME] {
        assert_eq!(
            PROVIDER_REGISTRY.purity_for_name(unk),
            PurityClass::Impure(ImpurityKind::Unknown),
            "{unk} must fail closed as Impure(Unknown)"
        );
    }

    // UsedCaps purity partitioning requires BOTH certified == true AND empty used_impure
    let eps = set(&["Main.view"]);
    let pure_cert = UsedCaps::new(set(&["Screen", "layout.self"]), true, eps.clone(), false, set(&[]))
        .expect("valid pure certified UsedCaps");
    let p_part = pure_cert.partition_by_purity();
    assert!(p_part.certified_pure, "pure certified set must be certified_pure");
    assert!(p_part.used_impure.is_empty());

    let uncert = UsedCaps::new(set(&["Screen"]), false, eps.clone(), true, set(&[]))
        .expect("valid partial uncertified UsedCaps");
    assert!(!uncert.partition_by_purity().certified_pure, "uncertified set must NOT be certified_pure");

    let mixed = UsedCaps::new(set(&["Screen", "http.fetch"]), true, eps, false, set(&[]))
        .expect("valid mixed UsedCaps");
    let m_part = mixed.partition_by_purity();
    assert!(!m_part.certified_pure, "mixed pure+impure set must NOT be certified_pure");
    assert_eq!(m_part.impurities.get("http.fetch"), Some(&ImpurityKind::ExternalIo));

    println!("__PROBE_RESULT__:{{\\"table_version\\":{},\\"unknown_closed\\":true}}", CAP_CLASS_TABLE_VERSION);
}
`,
        });
        ctx.assert.assertEqual(rustProbe.ok, true, `id-caps purity Rust probe failed: ${rustProbe.error ?? rustProbe.stderr}`);
        ctx.assert.assertEqual(rustProbe.result?.table_version, 3, 'CAP_CLASS_TABLE_VERSION must be 3');

        // 2. Browser CapBridge fail-closed parity in roc-web-wasm/web/embed.mjs
        const embedMod = await loadEmbedModule(ctx);
        const { CapBridge } = embedMod;
        ctx.assert.assertEqual(CapBridge.classifyCap('layout.self').purity, 'pure');
        ctx.assert.assertEqual(CapBridge.classifyCap('embed.slot').purity, 'pure');
        ctx.assert.assertEqual(CapBridge.classifyCap('http.fetch').impurityKind, 'external_io');
        ctx.assert.assertEqual(CapBridge.classifyCap('ipc.call').crossBoundary, true);
        for (const unk of ['unregistered.cap', '*', '<unknown>']) {
          const info = CapBridge.classifyCap(unk);
          ctx.assert.assertEqual(info.known, false, `${unk} must be unknown in CapBridge`);
          ctx.assert.assertEqual(info.purity, 'impure', `${unk} must fail closed impure in CapBridge`);
          ctx.assert.assertEqual(info.sensor, true, `${unk} must be excluded from wildcard "*"`);
        }
      },
    },

    {
      id: 'permissions.composition.embed_isolation_preserves_parent_purity',
      tier: 1,
      suite: 'permissions',
      features: [67],
      edgeCases: ['#3'],
      title: 'Containment (Embed) preserves pure parent purity, isolates ledgers, and rejects direct cross-boundary IPC',
      tags: ['composition', 'embed', 'isolation', 'rust-probe', 'edge-case-3'],
      async run(ctx) {
        // 1. Rust contract probe on real id_caps::composition_purity(CompositionMode::Embed)
        const rustProbe = await ctx.probes.rust.runRustContractProbe({
          id: 'permissions-id-caps-embed-isolation',
          repoRoot: ctx.repoRoot,
          deps: ['id-caps'],
          timeoutMs: Math.min(ctx.timeoutMs, 180000),
          mainRs: `
use std::collections::BTreeSet;
use id_caps::cap_class::{CLASS_EXEC_PYTHON, CLASS_LAYOUT_BACKGROUND, CLASS_NET_OUT};
use id_caps::composition_purity::{
    CapabilityProfile, CompositionLedgers, CompositionMode, ISOLATION_BOUNDARY_VIOLATION,
    build_ledgers, check_cross_boundary_call, evaluate,
};
use id_caps::world_caps::{CapError, Decision, PROVIDER_REGISTRY, catalog_names};

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn main() {
    let parent = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &set(&["LayoutPure", "Ui", "layout.self", "embed.slot"]));
    let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &set(&["exec.python", "net.connect", "layout.inspect.background"]));
    assert!(parent.is_pure(), "parent must start Pure");
    assert!(!child.is_pure(), "child must be Impure");

    let outcome = evaluate(CompositionMode::Embed, &parent, &child, &PROVIDER_REGISTRY);
    assert!(outcome.parent_effective.is_pure(), "Embed must NEVER taint a pure parent with an impure child");
    assert_eq!(outcome.parent_effective, parent);
    assert!(!outcome.child_effective.is_pure());
    assert!(outcome.unified.is_none(), "Embed must not synthesize a unified profile");
    assert!(!outcome.allow_direct_ipc, "Embed must forbid direct cross-boundary IPC");
    assert!(outcome.parent_disclosure.is_empty());
    assert!(outcome.unified_disclosure.is_none());
    assert!(outcome.child_disclosure.contains(CLASS_EXEC_PYTHON));
    assert!(outcome.child_disclosure.contains(CLASS_NET_OUT));
    assert!(outcome.child_disclosure.contains(CLASS_LAYOUT_BACKGROUND));

    for cap in ["ipc.call", "ipc.subscribe", "layout.integrate", "portal.send"] {
        let refusal = check_cross_boundary_call(CompositionMode::Embed, "layout", "child-app", cap)
            .expect_err("Embed must refuse direct cross-boundary call");
        assert_eq!(refusal.code, ISOLATION_BOUNDARY_VIOLATION);
        let wire = refusal.to_cap_error();
        assert_eq!(wire, CapError::isolation_boundary_violation());
        assert_eq!(wire.code(), "cap_denied");
        assert_eq!(wire.reason().map(String::as_str), Some("isolation_boundary_violation"));
    }

    let ceiling = catalog_names();
    let ledgers = build_ledgers(
        CompositionMode::Embed,
        &set(&["layout.self", "embed.slot"]),
        &set(&["exec.python"]),
        &ceiling,
    );
    match ledgers {
        CompositionLedgers::Isolated { parent: mut p, child: mut c } => {
            assert!(!p.grant_on_use());
            assert!(!c.grant_on_use());
            assert_eq!(p.decide("layout.self"), Decision::Allow);
            assert_eq!(p.decide("exec.python"), Decision::Deny(CapError::denied()));
            assert_eq!(c.decide("exec.python"), Decision::Allow);
            assert_eq!(c.decide("layout.self"), Decision::Deny(CapError::denied()));
        }
        CompositionLedgers::Unified(_) => panic!("Embed must build isolated CapLedgers"),
    }

    println!(
        "__PROBE_RESULT__:{{\\"parent_pure\\":{},\\"allow_direct_ipc\\":{}}}",
        outcome.parent_effective.is_pure(),
        outcome.allow_direct_ipc
    );
}
`,
        });
        ctx.assert.assertEqual(rustProbe.ok, true, `id-caps Embed Rust probe failed: ${rustProbe.error ?? rustProbe.stderr}`);
        ctx.assert.assertEqual(rustProbe.result?.parent_pure, true, 'Embed must preserve parent_pure == true');
        ctx.assert.assertEqual(rustProbe.result?.allow_direct_ipc, false, 'Embed must keep allow_direct_ipc == false');

        // 2. Real JS CapBridge Embed isolation & cross-boundary refusal in embed.mjs
        const { CapBridge, CAP_ERRORS } = await loadEmbedModule(ctx);
        const parentBridge = new CapBridge({
          sessionId: 'layout-host',
          appId: 'layout',
          mode: 'embed',
          allowedCaps: ['layout.self', 'embed.slot'],
        });
        const childBridge = new CapBridge({
          sessionId: 'child-1',
          appId: 'python-repl',
          mode: 'embed',
          allowedCaps: ['http.fetch', 'exec.python'],
        });
        ctx.assert.assertEqual(parentBridge.isPure(), true, 'Parent CapBridge starts Pure');
        ctx.assert.assertEqual(childBridge.isPure(), false, 'Child CapBridge is Impure');

        const comp = CapBridge.compose('embed', parentBridge, childBridge);
        ctx.assert.assertEqual(comp.parentEffective.isPure, true, 'JS Embed must preserve parent effective purity');
        ctx.assert.assertEqual(comp.childEffective.isPure, false, 'JS Embed keeps child impure');
        ctx.assert.assertEqual(comp.allowDirectIpc, false, 'JS Embed must disallow direct IPC');
        ctx.assert.assertEqual(comp.isolationEnforced, true, 'JS Embed must enforce isolation');

        for (const cap of ['ipc.call', 'ipc.subscribe', 'layout.integrate', 'portal.send']) {
          const callRes = parentBridge.invokeCrossBoundary({
            fromSessionId: 'layout-host',
            toSessionId: 'child-1',
            cap,
            payload: { ping: 1 },
          });
          ctx.assert.assertEqual(callRes.ok, false, `Embed CapBridge must refuse cross-boundary ${cap}`);
          ctx.assert.assertEqual(callRes.error, CAP_ERRORS.ISOLATION_BOUNDARY_VIOLATION);
        }
      },
    },

    {
      id: 'permissions.composition.integrate_taints_parent_and_triggers_diff',
      tier: 1,
      suite: 'permissions',
      features: [67],
      edgeCases: ['#3'],
      title: 'Integrated (Integrate) upserts pure/impure profiles, taints parent Impure, enables IPC, and triggers CapDiff',
      tags: ['composition', 'integrate', 'taint', 'rust-probe', 'edge-case-3'],
      async run(ctx) {
        // 1. Rust contract probe on real id_caps::composition_purity(CompositionMode::Integrate)
        const rustProbe = await ctx.probes.rust.runRustContractProbe({
          id: 'permissions-id-caps-integrate-taint',
          repoRoot: ctx.repoRoot,
          deps: ['id-caps'],
          timeoutMs: Math.min(ctx.timeoutMs, 180000),
          mainRs: `
use std::collections::BTreeSet;
use id_caps::cap_class::{CLASS_APP_IPC, CLASS_DEVICE_SCREEN, CLASS_NET_OUT};
use id_caps::cap_diff::compare;
use id_caps::composition_purity::{
    CapabilityProfile, CompositionLedgers, CompositionMode, build_ledgers,
    check_cross_boundary_call, evaluate,
};
use id_caps::world_caps::{Decision, PROVIDER_REGISTRY, catalog_names};

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn main() {
    let parent = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &set(&["Screen", "LayoutPure", "layout.self"]));
    let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &set(&["Qr", "http.fetch", "ipc.call"]));
    assert!(parent.is_pure());
    assert!(!child.is_pure());

    let outcome = evaluate(CompositionMode::Integrate, &parent, &child, &PROVIDER_REGISTRY);
    assert!(!outcome.parent_effective.is_pure(), "Integrate with impure child MUST taint parent Impure");
    assert!(!outcome.child_effective.is_pure());
    assert_eq!(outcome.unified.as_ref(), Some(&outcome.parent_effective));
    assert!(outcome.allow_direct_ipc, "Integrate must enable direct IPC");

    let unified_disc = outcome.unified_disclosure.as_ref().expect("Integrate emits unified_disclosure");
    assert!(unified_disc.contains(CLASS_DEVICE_SCREEN));
    assert!(unified_disc.contains(CLASS_NET_OUT));
    assert!(unified_disc.contains(CLASS_APP_IPC));

    let parent_before = parent.message_set(&PROVIDER_REGISTRY, &BTreeSet::new());
    let diff = compare(&parent_before, unified_disc);
    assert!(diff.triggers(), "New impure classes must trigger CapDiff");
    assert!(diff.new_classes.contains(&CLASS_NET_OUT.to_owned()));
    assert!(diff.new_classes.contains(&CLASS_APP_IPC.to_owned()));

    // Pure + Pure Integrate remains Pure
    let pure_child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &set(&["Qr", "Pdf"]));
    let still_pure = evaluate(CompositionMode::Integrate, &parent, &pure_child, &PROVIDER_REGISTRY);
    assert!(still_pure.parent_effective.is_pure(), "Integrate of two pure profiles remains Pure");

    // Cross-boundary IPC allowed under Integrate
    assert!(check_cross_boundary_call(CompositionMode::Integrate, "parent-app", "child-app", "ipc.call").is_ok());

    // Unified CapLedger merges grants with grant_on_use = false
    let ceiling = catalog_names();
    let ledgers = build_ledgers(
        CompositionMode::Integrate,
        &set(&["layout.self"]),
        &set(&["http.fetch", "ipc.call"]),
        &ceiling,
    );
    match ledgers {
        CompositionLedgers::Unified(mut ledger) => {
            assert!(!ledger.grant_on_use());
            assert_eq!(ledger.decide("layout.self"), Decision::Allow);
            assert_eq!(ledger.decide("http.fetch"), Decision::Allow);
            assert_eq!(ledger.decide("ipc.call"), Decision::Allow);
        }
        CompositionLedgers::Isolated { .. } => panic!("Integrate must build unified CapLedger"),
    }

    println!(
        "__PROBE_RESULT__:{{\\"tainted_parent_pure\\":{},\\"allow_direct_ipc\\":{}}}",
        outcome.parent_effective.is_pure(),
        outcome.allow_direct_ipc
    );
}
`,
        });
        ctx.assert.assertEqual(rustProbe.ok, true, `id-caps Integrate Rust probe failed: ${rustProbe.error ?? rustProbe.stderr}`);
        ctx.assert.assertEqual(rustProbe.result?.tainted_parent_pure, false, 'Integrate with impure child must taint parent');
        ctx.assert.assertEqual(rustProbe.result?.allow_direct_ipc, true, 'Integrate must enable direct IPC');

        // 2. Real JS CapBridge Integrate composition & cross-boundary IPC in embed.mjs
        const { CapBridge } = await loadEmbedModule(ctx);
        const parentBridge = new CapBridge({
          sessionId: 'parent-1',
          appId: 'parent-app',
          mode: 'embed',
          allowedCaps: ['layout.self'],
        });
        const childBridge = new CapBridge({
          sessionId: 'child-1',
          appId: 'child-app',
          mode: 'embed',
          allowedCaps: ['http.fetch', 'ipc.call'],
        });
        const comp = CapBridge.compose('integrate', parentBridge, childBridge);
        ctx.assert.assertEqual(comp.parentEffective.isPure, false, 'JS Integrate must taint parent Impure');
        ctx.assert.assertEqual(comp.allowDirectIpc, true, 'JS Integrate must allow direct IPC');
        ctx.assert.assertIncludes(comp.unified.impure, 'http.fetch');
        ctx.assert.assertIncludes(comp.unified.impure, 'ipc.call');

        const integrated = CapBridge.integrate(parentBridge, childBridge);
        ctx.assert.assertEqual(integrated.isPure(), false);
        let received = null;
        integrated.onMessage('child-1', (msg) => {
          received = msg.payload;
          return { ack: true };
        });
        const ipcRes = integrated.invokeCrossBoundary({
          fromSessionId: 'parent-1',
          toSessionId: 'child-1',
          cap: 'ipc.call',
          payload: { cmd: 'sync' },
        });
        ctx.assert.assertEqual(ipcRes.ok, true, 'Integrated CapBridge must allow cross-boundary ipc.call');
        ctx.assert.assertEqual(ipcRes.delivered, 1);
        ctx.assert.assertDeepEqual(received, { cmd: 'sync' });
      },
    },

    {
      id: 'permissions.introspection.four_tier_ladder_and_sensor_gate',
      tier: 1,
      suite: 'permissions',
      features: [68],
      edgeCases: ['#4'],
      title: '4-tier layout introspection enforces Tier 0 default, zero leakage on denied Tiers 1-3, Tier 3 sensor gate, and subsumption lattice',
      tags: ['introspection', 'sensor-cap', 'subsumption', 'rust-probe', 'edge-case-4'],
      async run(ctx) {
        // 1. Real Rust contract probe on id-caps (subsumes + CapLedger sensor gate) & id-core::layout (inspect_sessions)
        const rustProbe = await ctx.probes.rust.runRustContractProbe({
          id: 'permissions-four-tier-ladder-sensor-gate',
          repoRoot: ctx.repoRoot,
          deps: ['id-caps', 'id-core'],
          timeoutMs: Math.min(ctx.timeoutMs, 180000),
          mainRs: `
use std::collections::BTreeSet;
use id_caps::cap_class::{
    CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_INTEGRATE, CLASS_LAYOUT_PAGE, CLASS_LAYOUT_PAGES,
    CLASS_NONE,
};
use id_caps::cap_diff::subsumes;
use id_caps::world_caps::{CapError, CapLedger, Decision, catalog_names, is_sensor_cap};
use id_core::layout::{
    CAP_LAYOUT_INSPECT_BACKGROUND, CAP_LAYOUT_INSPECT_PAGE, CAP_LAYOUT_INSPECT_PAGES,
    CAP_LAYOUT_SELF, EmbedMode, IntrospectionTier, LayoutError, Rect, SessionDescriptor,
    SessionStatus, inspect_sessions, tier_allowed,
};

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn main() {
    // 1. Subsumption lattice: cap.none <= layout.page <= layout.pages <= layout.background
    assert!(subsumes(CLASS_LAYOUT_PAGE, CLASS_NONE));
    assert!(subsumes(CLASS_LAYOUT_PAGES, CLASS_LAYOUT_PAGE));
    assert!(subsumes(CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGES));
    assert!(subsumes(CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE), "transitive subsumption");
    assert!(!subsumes(CLASS_LAYOUT_PAGE, CLASS_LAYOUT_PAGES), "reverse subsumption forbidden");
    assert!(!subsumes(CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_INTEGRATE), "layout.integrate incomparable");
    assert!(!subsumes(CLASS_LAYOUT_INTEGRATE, CLASS_LAYOUT_PAGE), "layout.integrate incomparable");

    // 2. Sensor cap gate on id_caps::world_caps::CapLedger
    assert!(is_sensor_cap(CAP_LAYOUT_INSPECT_BACKGROUND), "Tier 3 must be a sensor cap");
    assert!(!is_sensor_cap(CAP_LAYOUT_INSPECT_PAGE), "Tier 1 is not a sensor cap");
    assert!(!is_sensor_cap(CAP_LAYOUT_INSPECT_PAGES), "Tier 2 is not a sensor cap");

    let mut wild_ledger = CapLedger::new(set(&["*"]), true);
    wild_ledger.set_allowed(catalog_names());
    assert!(!wild_ledger.is_granted(CAP_LAYOUT_INSPECT_BACKGROUND), "wildcard must never grant Tier 3");
    assert_eq!(
        wild_ledger.decide(CAP_LAYOUT_INSPECT_BACKGROUND),
        Decision::Deny(CapError::consent_required()),
        "Tier 3 under wildcard + grant_on_use must refuse with consent_required"
    );
    assert_eq!(wild_ledger.decide(CAP_LAYOUT_INSPECT_PAGE), Decision::Allow);

    let mut explicit_ledger = CapLedger::new(set(&[CAP_LAYOUT_INSPECT_BACKGROUND]), false);
    explicit_ledger.set_allowed(catalog_names());
    assert_eq!(explicit_ledger.decide(CAP_LAYOUT_INSPECT_BACKGROUND), Decision::Allow);

    // 3. id_core::layout 4-tier redaction filter & fail-closed gate
    let sessions = vec![
        SessionDescriptor {
            session_id: "sess-self".into(), app_id: "chess".into(), slot_id: Some("slot-self".into()),
            page_id: "page-a".into(), status: SessionStatus::Foreground, mode: EmbedMode::Embed,
            rect: Rect::new(0, 0, 400, 300), focused: true, is_pure: true,
            tick_count: 10, last_active_at: 1000, escalated: false,
        },
        SessionDescriptor {
            session_id: "sess-sibling".into(), app_id: "secret-notes".into(), slot_id: Some("slot-sibling".into()),
            page_id: "page-a".into(), status: SessionStatus::Foreground, mode: EmbedMode::Embed,
            rect: Rect::new(400, 0, 400, 300), focused: false, is_pure: true,
            tick_count: 20, last_active_at: 1001, escalated: false,
        },
        SessionDescriptor {
            session_id: "sess-other".into(), app_id: "mail".into(), slot_id: Some("slot-other-page".into()),
            page_id: "page-b".into(), status: SessionStatus::Foreground, mode: EmbedMode::Embed,
            rect: Rect::new(0, 0, 800, 600), focused: false, is_pure: false,
            tick_count: 30, last_active_at: 1002, escalated: false,
        },
        SessionDescriptor {
            session_id: "sess-bg".into(), app_id: "daemon-worker".into(), slot_id: Some("slot-bg".into()),
            page_id: "page-b".into(), status: SessionStatus::Background, mode: EmbedMode::Embed,
            rect: Rect::new(0, 0, 100, 100), focused: false, is_pure: false,
            tick_count: 42, last_active_at: 1003, escalated: true,
        },
    ];

    // Default Tier 0 only: Tier 0 ok (no telemetry), Tiers 1-3 denied fail-closed
    let t0 = inspect_sessions(IntrospectionTier::SelfOnly, [CAP_LAYOUT_SELF], "sess-self", &sessions)
        .expect("Tier 0 must succeed");
    assert_eq!(t0.self_session.as_ref().unwrap().app_id, "chess");
    assert!(t0.self_session.as_ref().unwrap().tick_count.is_none(), "Tier 0 must redact telemetry");
    assert!(t0.slots.is_none() && t0.pages.is_none() && t0.background.is_none());

    for (tier, req_cap) in [
        (IntrospectionTier::Page, CAP_LAYOUT_INSPECT_PAGE),
        (IntrospectionTier::Pages, CAP_LAYOUT_INSPECT_PAGES),
        (IntrospectionTier::Background, CAP_LAYOUT_INSPECT_BACKGROUND),
    ] {
        let err = inspect_sessions(tier, [CAP_LAYOUT_SELF], "sess-self", &sessions)
            .expect_err("ungranted tier must fail closed");
        assert_eq!(err, LayoutError::IntrospectionDenied { tier, required_cap: req_cap });
    }

    // Wildcard "*" reaches Tier 2 Pages but NEVER Tier 3 Background
    assert!(tier_allowed(IntrospectionTier::Pages, ["*"]));
    assert!(!tier_allowed(IntrospectionTier::Background, ["*"]));
    assert_eq!(
        inspect_sessions(IntrospectionTier::Background, ["*"], "sess-self", &sessions),
        Err(LayoutError::IntrospectionDenied {
            tier: IntrospectionTier::Background,
            required_cap: CAP_LAYOUT_INSPECT_BACKGROUND,
        })
    );

    // Explicit grants reveal exact scoped views
    let t1 = inspect_sessions(IntrospectionTier::Page, [CAP_LAYOUT_INSPECT_PAGE], "sess-self", &sessions).unwrap();
    let t1_slots = t1.slots.unwrap();
    assert_eq!(t1_slots.len(), 2, "Tier 1 returns only foreground slots on page-a");
    assert!(t1_slots.iter().all(|s| s.page_id == "page-a" && s.tick_count.is_none()));
    assert!(t1.background.is_none());

    let t2 = inspect_sessions(IntrospectionTier::Pages, [CAP_LAYOUT_INSPECT_PAGES], "sess-self", &sessions).unwrap();
    let t2_pages = t2.pages.unwrap();
    assert_eq!(t2_pages.len(), 2, "Tier 2 returns foreground slots across both pages");
    assert!(t2.background.is_none());

    let t3 = inspect_sessions(IntrospectionTier::Background, [CAP_LAYOUT_INSPECT_BACKGROUND], "sess-self", &sessions).unwrap();
    let t3_bg = t3.background.unwrap();
    assert_eq!(t3_bg.len(), 1);
    assert_eq!(t3_bg[0].app_id, "daemon-worker");
    assert_eq!(t3_bg[0].tick_count, Some(42));
    assert_eq!(t3_bg[0].escalated, Some(true));

    println!("__PROBE_RESULT__:{{\\"sensor_excluded\\":true,\\"t3_bg_count\\":{}}}", t3_bg.len());
}
`,
        });
        ctx.assert.assertEqual(rustProbe.ok, true, `4-tier introspection Rust probe failed: ${rustProbe.error ?? rustProbe.stderr}`);
        ctx.assert.assertEqual(rustProbe.result?.sensor_excluded, true);
        ctx.assert.assertEqual(rustProbe.result?.t3_bg_count, 1);

        // 2. Real JS CapBridge introspection ladder parity in embed.mjs
        const { CapBridge, CAP_ERRORS } = await loadEmbedModule(ctx);
        const wildBridge = new CapBridge({ sessionId: 'w', appId: 'wild', allowedCaps: ['*'] });
        ctx.assert.assertEqual(wildBridge.inspectTierAllowed(0).ok, true);
        ctx.assert.assertEqual(wildBridge.inspectTierAllowed(1).ok, true);
        ctx.assert.assertEqual(wildBridge.inspectTierAllowed(2).ok, true);
        const wildT3 = wildBridge.inspectTierAllowed(3);
        ctx.assert.assertEqual(wildT3.ok, false, 'JS CapBridge wildcard "*" must deny Tier 3 sensor introspection');
        ctx.assert.assertEqual(wildT3.error, CAP_ERRORS.CAP_DENIED);
        ctx.assert.assertEqual(wildT3.requiredCap, 'layout.inspect.background');
      },
    },

    {
      id: 'permissions.registry.provider_exit_proof_and_client_segment',
      tier: 1,
      suite: 'permissions',
      features: [66, 70],
      edgeCases: ['#10'],
      title: 'Provider registry exit proof verifies 56 host + exact 2 client providers + 1 extra with zero duplicates and excluded client ceiling',
      tags: ['provider-registry', 'exit-proof', 'client-providers', 'rust-probe', 'edge-case-10'],
      async run(ctx) {
        const rustProbe = await ctx.probes.rust.runRustContractProbe({
          id: 'permissions-provider-registry-exit-proof',
          repoRoot: ctx.repoRoot,
          deps: ['id-caps'],
          features: { 'id-caps': ['test-provider'] },
          timeoutMs: Math.min(ctx.timeoutMs, 180000),
          mainRs: `
use std::collections::BTreeSet;
use id_caps::cap_class::cap_class;
use id_caps::world_caps::{
    ArgumentSchema, CATALOG, CATALOG_ENTRIES, CLIENT_CATALOG_ENTRIES, CLIENT_FILE_READ_NAME,
    CLIENT_NOTIFY_NAME, CapError, CapLedger, Decision, DefaultCeiling, PRODUCTION_CATALOG_ENTRIES,
    PROVIDER_REGISTRY, ProviderKind, ProviderManifest, ProviderSide, RequiredScope,
    TEST_PROVIDER_NAME, catalog_names, default_ceiling_names,
};

fn main() {
    assert_eq!(CATALOG.len(), 56, "Production host CATALOG must contain exactly 56 providers");
    assert_eq!(PRODUCTION_CATALOG_ENTRIES.len(), CATALOG.len());
    assert_eq!(CLIENT_CATALOG_ENTRIES.len(), 2, "CLIENT_CATALOG_ENTRIES must have exact length 2");
    assert_eq!(
        CLIENT_CATALOG_ENTRIES.iter().map(|e| e.name).collect::<Vec<_>>(),
        vec![CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_NAME],
        "Client segment must be exact ordered [client.file.read, client.notify]"
    );

    // Exact decomposition: host + client + test-provider
    assert_eq!(
        CATALOG_ENTRIES.len(),
        CATALOG.len() + CLIENT_CATALOG_ENTRIES.len() + 1,
        "CATALOG_ENTRIES length must equal host + client + test-provider"
    );
    for (entry, host_name) in CATALOG_ENTRIES.iter().zip(CATALOG.iter()) {
        assert_eq!(entry.name, *host_name);
    }
    let client_slice = &CATALOG_ENTRIES[CATALOG.len()..CATALOG.len() + CLIENT_CATALOG_ENTRIES.len()];
    assert_eq!(client_slice.len(), 2);
    assert_eq!(client_slice[0].name, CLIENT_FILE_READ_NAME);
    assert_eq!(client_slice[1].name, CLIENT_NOTIFY_NAME);
    assert_eq!(CATALOG_ENTRIES.last().unwrap().name, TEST_PROVIDER_NAME);

    // Global uniqueness & valid capability class for every entry
    let mut seen = BTreeSet::new();
    for entry in CATALOG_ENTRIES {
        assert!(seen.insert(entry.name), "duplicate provider name: {}", entry.name);
        assert!(cap_class(entry.class).is_some(), "unknown class {} on {}", entry.class, entry.name);
        assert_eq!(entry.side_contract_violation(), None, "valid catalog entry broke side contract: {}", entry.name);
    }

    // Client providers absent from host CATALOG and default_ceiling_names()
    let defaults = default_ceiling_names();
    for client_entry in CLIENT_CATALOG_ENTRIES {
        assert_eq!(client_entry.side, ProviderSide::Client);
        assert_eq!(client_entry.default_ceiling, DefaultCeiling::Excluded);
        assert!(!CATALOG.contains(&client_entry.name));
        assert!(!defaults.contains(client_entry.name));
        assert!(catalog_names().contains(client_entry.name));
        assert_eq!(client_entry.side_contract_violation(), None);
    }

    // TEST_PROVIDER_NAME excluded from default ceiling until explicit ceiling admits it
    assert!(!defaults.contains(TEST_PROVIDER_NAME));
    let mut ledger = CapLedger::new(BTreeSet::from([TEST_PROVIDER_NAME.to_owned()]), false);
    assert_eq!(ledger.decide(TEST_PROVIDER_NAME), Decision::Deny(CapError::outside_ceiling()));
    ledger.set_allowed(BTreeSet::from([TEST_PROVIDER_NAME.to_owned()]));
    assert_eq!(ledger.decide(TEST_PROVIDER_NAME), Decision::Allow);
    assert!(PROVIDER_REGISTRY.get(TEST_PROVIDER_NAME).is_some());

    // Negative side-contract verification
    let bad_ns = ProviderManifest {
        name: "bad.name",
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::NotApplicable,
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        side: ProviderSide::Client,
        class: "device.notify",
    };
    assert!(bad_ns.side_contract_violation().is_some(), "client outside client. namespace must fail");

    let bad_ceiling = ProviderManifest {
        name: "client.bad",
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::NotApplicable,
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        side: ProviderSide::Client,
        class: "device.notify",
    };
    assert!(bad_ceiling.side_contract_violation().is_some(), "client with DefaultCeiling::Included must fail");

    let host_squat = ProviderManifest {
        name: "client.squatter",
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::NotApplicable,
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        side: ProviderSide::Host,
        class: "device.notify",
    };
    assert!(host_squat.side_contract_violation().is_some(), "host squatting client. namespace must fail");

    println!(
        "__PROBE_RESULT__:{{\\"host_count\\":{},\\"client_count\\":{},\\"total_entries\\":{}}}",
        CATALOG.len(),
        CLIENT_CATALOG_ENTRIES.len(),
        CATALOG_ENTRIES.len()
    );
}
`,
        });
        ctx.assert.assertEqual(rustProbe.ok, true, `Provider registry exit proof Rust probe failed: ${rustProbe.error ?? rustProbe.stderr}`);
        ctx.assert.assertEqual(rustProbe.result?.host_count, 56);
        ctx.assert.assertEqual(rustProbe.result?.client_count, 2);
        ctx.assert.assertEqual(rustProbe.result?.total_entries, 59);
      },
    },

    // =========================================================================
    // TIER 2 (5 tests)
    // =========================================================================
    {
      id: 'permissions.gate.transitive_import_exhaustive_refusal',
      tier: 2,
      suite: 'permissions',
      features: [69],
      edgeCases: ['#3'],
      title: 'Compile-time transitive capability gate refuses unmet requirements exhaustively sorted and blocks impure integrated imports into pure parents',
      tags: ['library-gate', 'transitive', 'exhaustive-refusal', 'rust-probe'],
      async run(ctx) {
        const rustProbe = await ctx.probes.rust.runRustContractProbe({
          id: 'permissions-library-gate-exhaustive',
          repoRoot: ctx.repoRoot,
          deps: ['id-caps'],
          timeoutMs: Math.min(ctx.timeoutMs, 180000),
          mainRs: `
use std::collections::BTreeSet;
use id_caps::cap_class::{CLASS_DEVICE_SCREEN, CLASS_EXEC_PYTHON};
use id_caps::composition_purity::{
    CapabilityProfile, IntegratedImportRefusal, check_integrated_import,
};
use id_caps::library_gate::{
    GateFailure, GateInputs, GateOutcome, GateSubreason, IMPORT_REQUIREMENT_UNMET, check_import,
};
use id_caps::library_manifest::PlatformRequirement;
use id_caps::library_resolution::{
    CheckedSurface, ClosureEntry, ImportSource, ResolutionOutcome, ResolutionRecord,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn make_record(reqs: &[(&str, Option<u32>)], declared_only: bool) -> ResolutionRecord {
    ResolutionRecord {
        importing_world: "world-a".into(),
        library_name: "lib-demo".into(),
        library_version: "1.0.0".into(),
        manifest_hash: "blake3:demo".into(),
        source: if declared_only {
            ImportSource::Url { url: "https://example.invalid/lib.roc".into() }
        } else {
            ImportSource::Registry
        },
        declared_only,
        closure: vec![ClosureEntry { name: "lib-demo".into(), hash: "blake3:demo".into() }],
        transitive_requirements: reqs
            .iter()
            .map(|(n, pin)| PlatformRequirement { name: (*n).to_owned(), version_pin: *pin })
            .collect(),
        checked_surface: Some(CheckedSurface {
            platform: "roc-world".into(),
            catalog_version: "1".into(),
        }),
        outcome: ResolutionOutcome::Resolved,
    }
}

fn main() {
    // 1. 3 simultaneous failures must ALL be reported sorted alphabetically (exhaustive!)
    let rec = make_record(&[("net.connect", None), ("http.fetch", None), ("kv.set", None)], false);
    let surface = set(&["layout.self", "kv.get"]);
    let requested = set(&["layout.self"]);
    let verdict = check_import(&rec, &PROVIDER_REGISTRY, &GateInputs {
        platform_surface: surface.clone(),
        world_requested: requested.clone(),
        discovered_used: BTreeSet::new(),
        discovered_used_certified: true,
        require_checked: true,
    });
    assert_ne!(verdict.outcome, GateOutcome::Accepted);
    assert_eq!(verdict.diagnostic.as_ref().unwrap().code, IMPORT_REQUIREMENT_UNMET);
    let GateOutcome::Refused(ref failures) = verdict.outcome else {
        panic!("expected GateOutcome::Refused");
    };
    let not_on_plat = failures.iter().find_map(|f| {
        (f.subreason == GateSubreason::NotOnPlatform).then_some(&f.excess)
    }).expect("expected NotOnPlatform failure");
    let not_req = failures.iter().find_map(|f| {
        (f.subreason == GateSubreason::NotRequested).then_some(&f.excess)
    }).expect("expected NotRequested failure");
    let plat_names: Vec<&str> = not_on_plat.iter().map(|e| e.name.as_str()).collect();
    let req_names: Vec<&str> = not_req.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(plat_names, vec!["http.fetch", "kv.set", "net.connect"]);
    assert_eq!(req_names, vec!["http.fetch", "kv.set", "net.connect"]);
    let diag = verdict.diagnostic.as_ref().unwrap();
    assert!(diag.failures.iter().any(|f| f.subreason == GateSubreason::NotOnPlatform));
    assert!(diag.failures.iter().any(|f| f.subreason == GateSubreason::NotRequested));

    // 2. Declaration mismatch & unverified provenance checks
    let rec2 = make_record(&[("layout.self", None)], true);
    let discovered = set(&["kv.get"]);
    let surface2 = set(&["layout.self", "kv.get"]);
    let requested2 = set(&["layout.self", "kv.get"]);
    let mismatch = check_import(&rec2, &PROVIDER_REGISTRY, &GateInputs {
        platform_surface: surface2,
        world_requested: requested2,
        discovered_used: discovered,
        discovered_used_certified: true,
        require_checked: true,
    });
    assert_ne!(mismatch.outcome, GateOutcome::Accepted);
    let diag2 = mismatch.diagnostic.as_ref().unwrap();
    assert!(diag2.failures.iter().any(|f| f.subreason == GateSubreason::DeclarationMismatch));
    assert!(diag2.failures.iter().any(|f| f.subreason == GateSubreason::UnverifiedProvenance));

    // 3. Integrated import into a pure-required parent refuses PurityViolation
    let pure_parent = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &set(&["Screen", "layout.self"]));
    let impure_rec = make_record(&[("exec.python", None)], false);
    let surface3 = set(&["Screen", "layout.self", "exec.python"]);
    let requested3 = set(&["Screen", "layout.self", "exec.python"]);
    let baseline = BTreeSet::from([CLASS_DEVICE_SCREEN]);
    let blocked = check_integrated_import(
        &impure_rec,
        &PROVIDER_REGISTRY,
        &GateInputs {
            platform_surface: surface3.clone(),
            world_requested: requested3.clone(),
            discovered_used: BTreeSet::new(),
            discovered_used_certified: true,
            require_checked: true,
        },
        &pure_parent,
        Some(&baseline),
        true,
    );
    assert!(!blocked.accepted, "impure integrated import into pure parent must fail");
    assert!(matches!(blocked.refusal, Some(IntegratedImportRefusal::PurityViolation { .. })));

    // 4. Non-pure-required parent accepts and surfaces unified CapDiff
    let allowed = check_integrated_import(
        &impure_rec,
        &PROVIDER_REGISTRY,
        &GateInputs {
            platform_surface: surface3,
            world_requested: requested3,
            discovered_used: BTreeSet::new(),
            discovered_used_certified: true,
            require_checked: true,
        },
        &pure_parent,
        Some(&baseline),
        false,
    );
    assert!(allowed.accepted);
    let diff = allowed.diff.expect("unified CapDiff");
    assert!(diff.triggers());
    assert!(diff.new_classes.contains(&CLASS_EXEC_PYTHON.to_owned()));

    // 5. Pure library into pure-required parent succeeds
    let pure_rec = make_record(&[("Qr", None), ("Pdf", None)], false);
    let pure_surface = set(&["Screen", "layout.self", "Qr", "Pdf"]);
    let pure_ok = check_integrated_import(
        &pure_rec,
        &PROVIDER_REGISTRY,
        &GateInputs {
            platform_surface: pure_surface.clone(),
            world_requested: pure_surface,
            discovered_used: BTreeSet::new(),
            discovered_used_certified: true,
            require_checked: true,
        },
        &pure_parent,
        Some(&baseline),
        true,
    );
    assert!(pure_ok.accepted);
    assert!(pure_ok.outcome.unwrap().parent_effective.is_pure());

    println!("__PROBE_RESULT__:{{\\"exhaustive_count\\":{},\\"purity_blocked\\":true}}", plat_names.len());
}
`,
        });
        ctx.assert.assertEqual(rustProbe.ok, true, `Transitive library gate Rust probe failed: ${rustProbe.error ?? rustProbe.stderr}`);
        ctx.assert.assertEqual(rustProbe.result?.exhaustive_count, 3);
        ctx.assert.assertEqual(rustProbe.result?.purity_blocked, true);
      },
    },

    {
      id: 'permissions.attach.runtime_feature_object_intersection_and_ticks',
      tier: 2,
      suite: 'permissions',
      features: [69],
      edgeCases: ['#3'],
      title: 'Runtime feature-object attachment enforces tick-boundary staging, intersection-only caps, authorization, and versioned state',
      tags: ['library-attach', 'tick-staging', 'intersection-only', 'rust-probe'],
      async run(ctx) {
        const rustProbe = await ctx.probes.rust.runRustContractProbe({
          id: 'permissions-library-attach-runtime',
          repoRoot: ctx.repoRoot,
          deps: ['id-caps'],
          timeoutMs: Math.min(ctx.timeoutMs, 180000),
          mainRs: `
use std::collections::{BTreeMap, BTreeSet};
use id_caps::library_attach::{
    AttachRefusal, AttachmentRegistry, EntityRecord, InertReason, LibraryOffer, LibraryVersion,
};

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn offer(lib: &str, ver: &str, reqs: &[&str], declares_migration: bool) -> LibraryOffer {
    LibraryOffer {
        library_id: lib.into(),
        version: LibraryVersion::parse(ver).expect("semver"),
        requirements: set(reqs),
        declares_migration,
    }
}

fn main() {
    let mut reg = AttachmentRegistry::new(set(&["kv.get", "kv.set", "layout.self"]), BTreeMap::new());
    reg.register_entity(EntityRecord {
        entity_id: "entity-1".into(),
        class: "board".into(),
        owner: "alice".into(),
        held_caps: set(&["kv.get", "http.fetch"]),
    });

    // 1. Unauthorized actor refused
    let unauth = reg.attach("mallory", "entity-1", offer("lib.notes", "1.0.0", &["kv.get"], false));
    assert_eq!(unauth, Err(AttachRefusal::NotAuthorized { actor: "mallory".into() }));

    // 2. Intersection-only: held_caps ∩ ceiling = {kv.get}; http.fetch & kv.set widen and fail atomically
    let widen = reg.attach("alice", "entity-1", offer("lib.notes", "1.0.0", &["kv.get", "http.fetch", "kv.set"], false));
    assert_eq!(
        widen,
        Err(AttachRefusal::CapabilityWidening { widening: set(&["http.fetch", "kv.set"]) }),
        "all widening capabilities must be reported exhaustively"
    );

    // 3. Tick-boundary staging: not active until begin_tick()
    reg.attach("alice", "entity-1", offer("lib.notes", "1.0.0", &["kv.get"], false)).expect("stage v1.0.0");
    assert!(reg.attachment("entity-1", "lib.notes").is_none(), "staged attach must NOT be active before begin_tick");
    let snap1 = reg.begin_tick();
    assert!(snap1.is_attached("entity-1", "lib.notes"));
    assert!(reg.attachment("entity-1", "lib.notes").is_some());
    reg.put_state("entity-1", "lib.notes", b"noteCount=3".to_vec()).expect("put_state");
    assert_eq!(reg.get_state("entity-1", "lib.notes"), Some(b"noteCount=3".as_slice()));

    // 4. Detach mid-tick leaves snap1 untouched and preserves state inertly (never silently deletes)
    reg.detach("alice", "entity-1", "lib.notes").expect("stage detach");
    assert!(snap1.is_attached("entity-1", "lib.notes"), "earlier tick snapshot stays intact");
    let snap2 = reg.begin_tick();
    assert!(!snap2.is_attached("entity-1", "lib.notes"));
    let detached_inert = reg.inert_entries("entity-1", "lib.notes", 1);
    assert_eq!(detached_inert.len(), 1);
    assert_eq!(detached_inert[0].reason, InertReason::Detached);
    assert_eq!(detached_inert[0].bytes, b"noteCount=3");

    // Re-attach v1.0.0 revives detached state
    reg.attach("alice", "entity-1", offer("lib.notes", "1.0.0", &["kv.get"], false)).expect("re-attach");
    reg.begin_tick();
    assert_eq!(reg.get_state("entity-1", "lib.notes"), Some(b"noteCount=3".as_slice()));

    // Minor upgrade WITH declared migration carries state live
    reg.attach("alice", "entity-1", offer("lib.notes", "1.1.0", &["kv.get"], true)).expect("minor migrate");
    reg.begin_tick();
    assert_eq!(reg.get_state("entity-1", "lib.notes"), Some(b"noteCount=3".as_slice()));

    // Minor upgrade WITHOUT declared migration keeps state inert & flagged
    reg.attach("alice", "entity-1", offer("lib.notes", "1.2.0", &["kv.get"], false)).expect("minor no-mig");
    reg.begin_tick();
    assert!(reg.get_state("entity-1", "lib.notes").is_none());
    let flagged = reg.inert_entries("entity-1", "lib.notes", 1);
    assert!(flagged.iter().any(|e| e.reason == InertReason::MinorUpgradeNoMigration && e.flagged()));

    // Write fresh v1.2 state, then major upgrade to v2.0.0 parks v1 state
    reg.put_state("entity-1", "lib.notes", b"v1.2-live".to_vec()).expect("put v1.2");
    reg.attach("alice", "entity-1", offer("lib.notes", "2.0.0", &["kv.get"], false)).expect("major upgrade");
    reg.begin_tick();
    assert!(reg.get_state("entity-1", "lib.notes").is_none(), "v2 starts with fresh namespace");
    let parked = reg.inert_entries("entity-1", "lib.notes", 1);
    assert!(parked.iter().any(|e| e.reason == InertReason::MajorParked && e.bytes == b"v1.2-live"));

    println!("__PROBE_RESULT__:{{\\"tick_staged\\":true,\\"major_parked\\":true}}");
}
`,
        });
        ctx.assert.assertEqual(rustProbe.ok, true, `Runtime attachment Rust probe failed: ${rustProbe.error ?? rustProbe.stderr}`);
        ctx.assert.assertEqual(rustProbe.result?.tick_staged, true);
        ctx.assert.assertEqual(rustProbe.result?.major_parked, true);
      },
    },

    {
      id: 'permissions.ux.play_store_baseline_narrowing_and_notices',
      tier: 2,
      suite: 'permissions',
      features: [70],
      edgeCases: ['#16'],
      title: 'Play Store permission UX enforces client-side copy, baseline auto-narrowing, explicit NoticeChoice, and load-bearing refusal',
      tags: ['permission-ux', 'baseline', 'notice', 'narrowing', 'rust-probe'],
      async run(ctx) {
        const rustProbe = await ctx.probes.rust.runRustContractProbe({
          id: 'permissions-play-store-ux-baseline-notice',
          repoRoot: ctx.repoRoot,
          deps: ['id-caps'],
          timeoutMs: Math.min(ctx.timeoutMs, 180000),
          mainRs: `
use std::collections::BTreeSet;
use id_caps::cap_baseline::{BaselineHistoryKind, CapBaseline, ConnectVerdict, evaluate_connect};
use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CLASS_DEVICE_NOTIFY, CLASS_FS_READ_SELECTED, CLASS_LAYOUT_PAGE,
    CLASS_NET_OUT,
};
use id_caps::cap_diff::{compare, message_set};
use id_caps::cap_notice::{
    GRANT_ON_USE_HONESTY_LINE, NoticeChoice, apply_choice, honesty_line_for_policy, notice_for_diff,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

fn sset(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn rset<'a>(items: &[&'a str]) -> BTreeSet<&'a str> {
    items.iter().copied().collect()
}

fn main() {
    // 1. First connect establishes baseline with SHA-256 baseline_key
    let initial_classes = rset(&[CLASS_LAYOUT_PAGE, CLASS_NET_OUT]);
    let first = evaluate_connect(None, "rel-1", Some(&initial_classes));
    assert!(matches!(first, ConnectVerdict::FirstConnect { .. }));

    let mut baseline = CapBaseline::establish(
        "world-chess",
        "rel-1",
        sset(&[CLASS_LAYOUT_PAGE, CLASS_NET_OUT]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Accept,
        "2026-11-30T00:00:00Z",
    );
    assert!(baseline.key_is_current());
    assert_eq!(baseline.baseline_key.len(), 64);
    assert!(baseline.baseline_key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

    // 2. Smaller release auto-narrows cleanly; re-adding dropped class MUST trigger Hold(CapDiff)!
    let smaller = rset(&[CLASS_LAYOUT_PAGE]);
    let narrowed_verdict = evaluate_connect(Some(&baseline), "rel-2", Some(&smaller));
    assert!(matches!(narrowed_verdict, ConnectVerdict::Proceed { narrowed: true, .. }));
    assert!(baseline.narrow("rel-2", sset(&[CLASS_LAYOUT_PAGE]), CAP_CLASS_TABLE_VERSION, "2026-11-30T00:01:00Z"));
    assert_eq!(baseline.history.last().unwrap().kind, BaselineHistoryKind::Narrow);

    let re_expanded = evaluate_connect(Some(&baseline), "rel-3", Some(&initial_classes));
    match re_expanded {
        ConnectVerdict::Hold(diff) => {
            assert_eq!(diff.new_classes, vec![CLASS_NET_OUT.to_owned()]);
        }
        other => panic!("re-adding dropped class must Hold, got {other:?}"),
    }

    // 3. Notice separates client_side (deniable) vs server_side (disclosure only) and enforces honesty line
    let declared = sset(&["client.file.read", "client.notify", "http.fetch"]);
    let optional = sset(&[]);
    let computed = message_set(&PROVIDER_REGISTRY, &declared, &optional);
    let diff = compare(&BTreeSet::new(), &computed);
    let load_bearing = rset(&[CLASS_FS_READ_SELECTED]);
    let notice = notice_for_diff(
        "world-chess",
        &PROVIDER_REGISTRY,
        &declared,
        &optional,
        &load_bearing,
        &diff,
        &[],
        "grant-on-use",
    );
    assert!(notice.should_prompt());
    assert_eq!(notice.client_side.len(), 2);
    assert_eq!(notice.server_side.len(), 1);
    assert!(notice.client_side.iter().all(|c| c.deniable));
    assert!(notice.server_side.iter().all(|c| !c.deniable));
    assert!(notice.grant_on_use);
    assert_eq!(honesty_line_for_policy("grant-on-use"), Some(GRANT_ON_USE_HONESTY_LINE));
    assert_eq!(honesty_line_for_policy("deny"), None);

    let new_owned: BTreeSet<String> = computed.iter().map(|s| (*s).to_owned()).collect();

    // Denying load-bearing client class refuses connection
    let lb_refusal = apply_choice(
        NoticeChoice::ConnectAndRemember,
        &notice,
        &new_owned,
        &rset(&[CLASS_FS_READ_SELECTED]),
    );
    assert!(!lb_refusal.connects);
    assert!(lb_refusal.load_bearing_refusal);
    assert!(lb_refusal.remembered.is_none());

    // Denying optional client class succeeds & remembers N \\ denied; server-side denial is ignored
    let opt_deny = apply_choice(
        NoticeChoice::ConnectAndRemember,
        &notice,
        &new_owned,
        &rset(&[CLASS_DEVICE_NOTIFY, CLASS_NET_OUT]),
    );
    assert!(opt_deny.connects);
    assert!(!opt_deny.load_bearing_refusal);
    assert_eq!(opt_deny.remembered, Some(sset(&[CLASS_FS_READ_SELECTED, CLASS_NET_OUT])));

    // ConnectOnce and DontConnect never re-baseline
    let once = apply_choice(NoticeChoice::ConnectOnce, &notice, &new_owned, &BTreeSet::new());
    assert!(once.connects && once.remembered.is_none());
    let decl = apply_choice(NoticeChoice::DontConnect, &notice, &new_owned, &BTreeSet::new());
    assert!(!decl.connects && decl.remembered.is_none());

    println!("__PROBE_RESULT__:{{\\"client_lines\\":{},\\"server_lines\\":{}}}", notice.client_side.len(), notice.server_side.len());
}
`,
        });
        ctx.assert.assertEqual(rustProbe.ok, true, `Play Store permission UX Rust probe failed: ${rustProbe.error ?? rustProbe.stderr}`);
        ctx.assert.assertEqual(rustProbe.result?.client_lines, 2);
        ctx.assert.assertEqual(rustProbe.result?.server_lines, 1);
      },
    },

    {
      id: 'permissions.client.two_key_gate_and_instance_dormancy',
      tier: 2,
      suite: 'permissions',
      features: [70],
      edgeCases: ['#16'],
      title: 'Client providers enforce two-key gate (world ceiling/grant ∩ local user opt-in), forbid default/grant-on-use widening, and isolate session instances',
      tags: ['two-key-gate', 'client-providers', 'dormancy', 'rust-probe', 'edge-case-16'],
      async run(ctx) {
        // 1. Rust contract probe verifying host-side & manifest two-key gates in real id-caps
        const rustProbe = await ctx.probes.rust.runRustContractProbe({
          id: 'permissions-client-two-key-gate',
          repoRoot: ctx.repoRoot,
          deps: ['id-caps'],
          timeoutMs: Math.min(ctx.timeoutMs, 180000),
          mainRs: `
use std::collections::BTreeSet;
use id_caps::cap_diff::{compare, message_set};
use id_caps::cap_notice::{NoticeChoice, apply_choice, notice_for_diff};
use id_caps::world_caps::{
    CATALOG, CLIENT_CATALOG_ENTRIES, CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_NAME,
    CLIENT_PROVIDER_NAMESPACE, CapError, CapLedger, Decision, DefaultCeiling, PROVIDER_REGISTRY,
    ProviderSide, default_ceiling_names,
};

fn sset(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn main() {
    let defaults = default_ceiling_names();
    assert_eq!(CLIENT_CATALOG_ENTRIES.len(), 2);

    for cap in [CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_NAME] {
        assert!(cap.starts_with(CLIENT_PROVIDER_NAMESPACE));
        let manifest = PROVIDER_REGISTRY.get(cap).expect("client provider manifest");
        assert_eq!(manifest.side, ProviderSide::Client);
        assert_eq!(manifest.default_ceiling, DefaultCeiling::Excluded);
        assert_eq!(manifest.side_contract_violation(), None);
        assert!(!CATALOG.contains(&cap), "client provider must not sit in host CATALOG");
        assert!(!defaults.contains(cap), "client provider must be excluded from default ceiling");

        // Key 1 (host side): even with wildcard "*" + grant_on_use=true, default ceiling refuses outside_ceiling!
        let mut default_ledger = CapLedger::new(sset(&["*"]), true);
        assert_eq!(
            default_ledger.decide(cap),
            Decision::Deny(CapError::outside_ceiling()),
            "{cap} must refuse outside_ceiling by default even with * and grant_on_use"
        );

        // Even after explicit world ceiling names it, without world_grant (deny policy) it refuses cap_denied
        let mut ungranted = CapLedger::new(BTreeSet::new(), false);
        ungranted.set_allowed(sset(&[cap]));
        assert_eq!(ungranted.decide(cap), Decision::Deny(CapError::denied()));

        // Key 2 (local user side): client providers surface in client_side notice group with deniable == true,
        // so denying local opt-in excludes the class from remembered grants independently of server policy!
        let declared = sset(&[cap]);
        let optional = BTreeSet::new();
        let computed = message_set(&PROVIDER_REGISTRY, &declared, &optional);
        let diff = compare(&BTreeSet::new(), &computed);
        let notice = notice_for_diff(
            "world-local",
            &PROVIDER_REGISTRY,
            &declared,
            &optional,
            &BTreeSet::new(),
            &diff,
            &[],
            "deny",
        );
        assert_eq!(notice.client_side.len(), 1, "{cap} must appear as a client_side local decision control");
        assert!(notice.client_side[0].deniable, "{cap} must be locally deniable");
        assert!(notice.server_side.is_empty(), "{cap} must not be treated as server-only disclosure");

        let cls = notice.client_side[0].class.clone();
        let new_owned = sset(&[cls.as_str()]);
        let denied_local = apply_choice(
            NoticeChoice::ConnectAndRemember,
            &notice,
            &new_owned,
            &BTreeSet::from([cls.as_str()]),
        );
        assert_eq!(denied_local.remembered, Some(BTreeSet::new()), "local user denial must keep class ungranted");
    }

    println!("__PROBE_RESULT__:{{\\"client_providers_verified\\":2}}");
}
`,
        });
        ctx.assert.assertEqual(rustProbe.ok, true, `Client two-key gate Rust probe failed: ${rustProbe.error ?? rustProbe.stderr}`);
        ctx.assert.assertEqual(rustProbe.result?.client_providers_verified, 2);

        // 2. Verify session instance isolation & dormancy (destroyed session does not persist grants across recreate)
        const { WasmSessionPool, CapBridge } = await loadEmbedModule(ctx);
        const wasmPath = resolveAnyWebWasm(ctx);
        const wasmBytes = fs.readFileSync(wasmPath);
        const pool = new WasmSessionPool();

        const elevatedBridge = new CapBridge({
          sessionId: 'tab-1',
          appId: 'demo',
          mode: 'embed',
          allowedCaps: ['layout.self', 'time.now', 'layout.inspect.page'],
        });
        await pool.mount({ sessionId: 'tab-1', appId: 'demo', bytes: wasmBytes, capBridge: elevatedBridge });
        ctx.assert.assertEqual(pool.getCapBridge('tab-1').isAllowed('time.now'), true);

        // Destroy instance -> fresh session starts minimal (fail-closed, no silent renewal)
        ctx.assert.assertEqual(pool.destroy('tab-1'), true);
        await pool.mount({ sessionId: 'tab-1', appId: 'demo', bytes: wasmBytes });
        ctx.assert.assertEqual(
          pool.getCapBridge('tab-1').isAllowed('time.now'),
          false,
          'Fresh session after destroy must not inherit prior instance grants (dormancy / no silent renewal)',
        );
        ctx.assert.assertEqual(pool.getCapBridge('tab-1').isPure(), true);
      },
    },

    {
      id: 'permissions.fail_closed.unknown_class_and_uncomputable_diff',
      tier: 2,
      suite: 'permissions',
      features: [66, 70],
      edgeCases: ['#16'],
      title: 'CLASS_UNKNOWN is always disclosing, subsumed by nothing but itself, and uncomputable diffs always Hold',
      tags: ['fail-closed', 'class-unknown', 'rust-probe', 'edge-case-16'],
      async run(ctx) {
        const rustProbe = await ctx.probes.rust.runRustContractProbe({
          id: 'permissions-fail-closed-unknown-class',
          repoRoot: ctx.repoRoot,
          deps: ['id-caps'],
          timeoutMs: Math.min(ctx.timeoutMs, 180000),
          mainRs: `
use std::collections::BTreeSet;
use id_caps::cap_baseline::{BaselineHistoryKind, CapBaseline, ConnectVerdict, evaluate_connect};
use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE, CLASS_NET_OUT, CLASS_NONE,
    CLASS_UNKNOWN, UNKNOWN_CAP_CLASS, resolve_cap_class,
};
use id_caps::cap_diff::{subsumes, uncomputable_diff};
use id_caps::cap_notice::uncomputable_notice;
use id_caps::world_caps::PROVIDER_REGISTRY;

fn main() {
    let unk = PROVIDER_REGISTRY.class_for_name("future.unregistered.capability");
    assert_eq!(unk.id, CLASS_UNKNOWN);
    assert_eq!(unk.message, Some("Do something this version of the app cannot describe."));
    assert!(unk.disclosing());
    assert_eq!(*resolve_cap_class("future.unknown.class"), UNKNOWN_CAP_CLASS);

    // Subsumption isolation for CLASS_UNKNOWN (cap.none is lattice bottom; nothing else covers or is covered by unknown)
    assert!(subsumes(CLASS_UNKNOWN, CLASS_UNKNOWN));
    assert!(subsumes(CLASS_UNKNOWN, CLASS_NONE), "cap.none is bottom of the subsumption order");
    assert!(!subsumes(CLASS_LAYOUT_BACKGROUND, CLASS_UNKNOWN), "nothing may subsume unknown");
    assert!(!subsumes(CLASS_NET_OUT, CLASS_UNKNOWN), "nothing may subsume unknown");
    assert!(!subsumes(CLASS_UNKNOWN, CLASS_LAYOUT_PAGE), "unknown may subsume no disclosing class");

    // Uncomputable comparison fails closed with Hold(["unknown"])
    let udiff = uncomputable_diff();
    assert!(udiff.triggers());
    assert_eq!(udiff.new_classes, vec![CLASS_UNKNOWN.to_owned()]);

    let baseline = CapBaseline::establish(
        "world-x",
        "rel-8",
        BTreeSet::from([CLASS_LAYOUT_BACKGROUND.to_owned()]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Accept,
        "2026-11-30T00:00:00Z",
    );
    let hold = evaluate_connect(Some(&baseline), "rel-9", None);
    assert_eq!(hold, ConnectVerdict::Hold(udiff.clone()));

    // Stale table version cannot short-circuit on same release_identity when comparison is uncomputable
    let stale_baseline = CapBaseline::establish(
        "world-x",
        "rel-8",
        BTreeSet::from([CLASS_LAYOUT_BACKGROUND.to_owned()]),
        CAP_CLASS_TABLE_VERSION - 1,
        BaselineHistoryKind::Accept,
        "2026-11-30T00:00:00Z",
    );
    assert_eq!(evaluate_connect(Some(&stale_baseline), "rel-8", None), ConnectVerdict::Hold(udiff));

    let notice = uncomputable_notice("world-x", "deny");
    assert!(notice.should_prompt());
    assert!(notice.uncomputable);
    assert_eq!(notice.client_side.len(), 1);
    assert_eq!(notice.client_side[0].class, CLASS_UNKNOWN);
    assert!(notice.client_side[0].load_bearing);

    println!("__PROBE_RESULT__:{{\\"unknown_fail_closed\\":true}}");
}
`,
        });
        ctx.assert.assertEqual(rustProbe.ok, true, `Fail-closed CLASS_UNKNOWN Rust probe failed: ${rustProbe.error ?? rustProbe.stderr}`);
        ctx.assert.assertEqual(rustProbe.result?.unknown_fail_closed, true);
      },
    },
  ];
}
