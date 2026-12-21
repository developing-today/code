import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { MissingArtifactError } from '../../lib/assertions.mjs';
import { requireWasmTarget } from '../../lib/targets.mjs';

export const suiteMeta = {
  suite: 'layout',
  name: 'Recursive Layout Meta-App, 12 Presets, Breakpoints & Session Persistence',
  tier: [1, 2],
  description:
    'Verifies pure id-layout library and real Rust id_core::layout solver (all 12 presets, deterministic tiling, 0x0 clamping, MAX_DEPTH=64, strict encode/decode codec, px/cols breakpoints, SM 5-page split), Layout meta-app Embed purity & WASM ABI, real Chrome CDP responsive overflow & session persistence, child crash isolation, 4-tier introspection degradation via real embed.mjs WasmSessionPool, and recursive nesting.',
  features: [50, 51, 54],
  edgeCases: ['#3', '#4'],
};

function requireHttpBase(ctx) {
  const url = ctx.endpoints?.coreHttp ?? ctx.endpoints?.http;
  if (!url) {
    throw new MissingArtifactError('endpoint:coreHttp', 'Configure ctx.endpoints.coreHttp or ctx.endpoints.http');
  }
  return url;
}

async function importFreshEsm(filePath) {
  return import(`${pathToFileURL(filePath).href}?v=${Date.now()}_${Math.random().toString(36).slice(2)}`);
}

async function loadEmbedModules(ctx) {
  const webDir = path.join(ctx.repoRoot, 'pkgs', 'id', 'examples', 'roc-web-wasm', 'web');
  const embedPath = path.join(webDir, 'embed.mjs');
  const runtimePath = path.join(webDir, 'runtime.mjs');
  ctx.assert.assertFileExists(embedPath, 'roc-web-wasm embed.mjs');
  ctx.assert.assertFileExists(runtimePath, 'roc-web-wasm runtime.mjs');
  const [embedMod, runtimeMod] = await Promise.all([
    importFreshEsm(embedPath),
    importFreshEsm(runtimePath),
  ]);
  return { embedMod, runtimeMod };
}

function resolveLayoutOrDemoWebWasm(ctx) {
  const mods = ctx.targets?.wasmModules ?? {};
  for (const appId of ['layout', 'core-platform-demo', 'tic-tac-toe', 'chess', 'checkers', 'space-invaders', 'demo']) {
    const candidate = mods[`${appId}:web`];
    if (candidate && fs.existsSync(candidate)) {
      return candidate;
    }
  }
  return requireWasmTarget(ctx, 'layout', 'web');
}

export function getTests() {
  return [
    // =========================================================================
    // TIER 1 (5 tests)
    // =========================================================================
    {
      id: 'layout.library.twelve_presets_and_deterministic_solver',
      tier: 1,
      suite: 'layout',
      features: [51, 54],
      edgeCases: [],
      title: 'Pure id-layout package & Rust solver support all 12 presets with deterministic tiling and exact hit_test',
      tags: ['layout-presets', 'solver', 'hit-test', 'rust-probe'],
      async run(ctx) {
        const pkgPath = path.join(ctx.repoRoot, 'pkgs', 'id', 'packages', 'id-layout', 'package.roc');
        const rocPath = path.join(ctx.repoRoot, 'pkgs', 'id', 'packages', 'id-layout', 'Layout.roc');
        ctx.assert.assertFileExists(pkgPath, 'id-layout package.roc');
        ctx.assert.assertFileExists(rocPath, 'id-layout Layout.roc');

        const rocText = fs.readFileSync(rocPath, 'utf8');
        const expectedPresets = [
          'single', 'split_v', 'split_h', 'quarters', 'thirds_v', 'thirds_h',
          '1m3', '2m3', 'side_panel', 'multi_side_panel', 'tabbed', 'id_default_home',
        ];
        for (const p of expectedPresets) {
          ctx.assert.assertIncludes(rocText, `"${p}"`, `Layout.roc must declare preset "${p}"`);
        }

        const probe = await ctx.probes.rust.runRustContractProbe({
          id: 'layout-12-presets-solver',
          repoRoot: ctx.repoRoot,
          deps: ['id-core'],
          timeoutMs: Math.min(ctx.timeoutMs, 180000),
          mainRs: `
use id_core::layout::{LayoutError, PRESET_NAMES, Rect, hit_test, preset, solve};

fn main() {
    assert_eq!(PRESET_NAMES.len(), 12);
    let expected_counts: &[(&str, usize)] = &[
        ("single", 1),
        ("split_v", 2),
        ("split_h", 2),
        ("quarters", 4),
        ("thirds_v", 3),
        ("thirds_h", 3),
        ("1m3", 4),
        ("2m3", 5),
        ("side_panel", 2),
        ("multi_side_panel", 3),
        ("tabbed", 3),
        ("id_default_home", 5),
        ("id-default-home", 5),
    ];

    assert!(matches!(preset("nonexistent_preset"), Err(LayoutError::UnknownPreset(_))));

    let vp = Rect::new(0, 0, 1440, 900);
    for &(name, count) in expected_counts {
        let node = preset(name).unwrap_or_else(|e| panic!("missing preset {name}: {e}"));
        let slots1 = solve(&node, vp);
        let slots2 = solve(&node, vp);
        assert_eq!(slots1, slots2, "solver must be deterministic for {name}");
        assert_eq!(slots1.len(), count, "unexpected slot count for {name}");
        for s in &slots1 {
            assert!(s.rect.x + s.rect.width <= vp.width, "width overflow in {name}");
            assert!(s.rect.y + s.rect.height <= vp.height, "height overflow in {name}");
            if s.active && s.rect.width > 0 && s.rect.height > 0 {
                let cx = s.rect.x + s.rect.width / 2;
                let cy = s.rect.y + s.rect.height / 2;
                let hit = hit_test(&slots1, cx, cy).expect("hit_test must find active slot center");
                assert_eq!(hit.slot_id, s.slot_id, "hit_test mismatch in {name}");
            }
        }
    }
    println!("__PROBE_RESULT__:{{\\"presets_verified\\":{}}}", PRESET_NAMES.len());
}
`,
        });
        ctx.assert.assertEqual(probe.ok, true, `Layout 12-preset Rust probe failed: ${probe.error ?? probe.stderr}`);
        ctx.assert.assertEqual(probe.result?.presets_verified, 12, 'All 12 presets must be verified');
      },
    },

    {
      id: 'layout.solver.zero_viewport_bounds_and_max_depth_guard',
      tier: 1,
      suite: 'layout',
      features: [51, 54],
      edgeCases: [],
      title: 'Layout solver safely clamps 0x0/1x1/zero-weight viewports, enforces MAX_DEPTH=64, and validates strict JSON codec',
      tags: ['solver-safety', 'zero-viewport', 'max-depth', 'codec', 'rust-probe'],
      async run(ctx) {
        const probe = await ctx.probes.rust.runRustContractProbe({
          id: 'layout-zero-vp-depth-codec',
          repoRoot: ctx.repoRoot,
          deps: ['id-core'],
          timeoutMs: Math.min(ctx.timeoutMs, 180000),
          mainRs: `
use id_core::layout::{
    LayoutError, LayoutNode, MAX_DEPTH, Rect, SplitDir,
    decode, encode, partition_span, preset, solve,
};

fn build_nested(depth: usize) -> LayoutNode {
    let mut node = LayoutNode::leaf("deep", "app", "sess-deep", "Deep");
    for _ in 0..depth {
        node = LayoutNode::Split {
            dir: SplitDir::Horizontal,
            weights: vec![1],
            children: vec![node],
        };
    }
    node
}

fn build_nested_json(depth: usize) -> String {
    let mut s = String::from(r#"{"kind":"leaf","slot_id":"deep"}"#);
    for _ in 0..depth {
        s = format!(r#"{{"kind":"split","dir":"h","weights":[1],"children":[{s}]}}"#);
    }
    s
}

fn main() {
    assert_eq!(MAX_DEPTH, 64);

    // 1. 0x0, 1x1, 0x500, 500x0 and zero-weight splits must NEVER divide-by-zero or panic
    assert_eq!(partition_span(0, &[1, 1], 2), vec![0, 0]);
    let zero_w = partition_span(100, &[0, 0, 0], 3);
    assert_eq!(zero_w.iter().sum::<u32>(), 100);

    let tiny_vps = [
        Rect::new(0, 0, 0, 0),
        Rect::new(0, 0, 1, 1),
        Rect::new(0, 0, 0, 500),
        Rect::new(0, 0, 500, 0),
    ];
    for name in ["quarters", "1m3", "id_default_home"] {
        let node = preset(name).expect("preset");
        for vp in tiny_vps {
            let slots = solve(&node, vp);
            for s in &slots {
                assert!(s.rect.x + s.rect.width <= vp.width);
                assert!(s.rect.y + s.rect.height <= vp.height);
            }
        }
    }
    let zero_weights = LayoutNode::Split {
        dir: SplitDir::Vertical,
        weights: vec![0, 0, 0],
        children: vec![
            LayoutNode::leaf("a", "a", "s1", "A"),
            LayoutNode::leaf("b", "b", "s2", "B"),
            LayoutNode::leaf("c", "c", "s3", "C"),
        ],
    };
    let zslots = solve(&zero_weights, Rect::new(0, 0, 100, 90));
    assert_eq!(zslots.len(), 3);
    assert_eq!(zslots.iter().map(|s| s.rect.height).sum::<u32>(), 90);

    // 2. MAX_DEPTH = 64 guard: depth 63 decodes & solves; depth 64 decode returns MaxDepthExceeded; solve never overflows
    let ok63 = build_nested(MAX_DEPTH - 1);
    assert_eq!(solve(&ok63, Rect::new(0, 0, 800, 600)).len(), 1);
    assert!(decode(&build_nested_json(MAX_DEPTH - 1)).is_ok());
    assert_eq!(decode(&build_nested_json(MAX_DEPTH)), Err(LayoutError::MaxDepthExceeded));
    let too_deep = build_nested(MAX_DEPTH + 1);
    assert!(solve(&too_deep, Rect::new(0, 0, 800, 600)).is_empty(), "solve must terminate safely at MAX_DEPTH");

    // 3. Checked encode/decode round-trip + strict rejection of overflow, trailing comma, lone surrogate, duplicate keys (#6520)
    let home = preset("id_default_home").expect("id_default_home");
    let encoded_home = encode(&home);
    assert_eq!(decode(&encoded_home).expect("round-trip decode"), home);

    let rocket_node = decode(r#"{"kind":"leaf","slot_id":"s","title":"Go \\uD83D\\uDE80"}"#).expect("valid surrogate pair");
    match rocket_node {
        LayoutNode::Leaf(lf) => assert!(lf.title.contains('🚀'), "surrogate pair must decode to rocket emoji"),
        _ => panic!("expected Leaf"),
    }
    assert!(decode(r#"{"kind":"split","dir":"h","weights":[65536],"children":[]}"#).is_err(), "u16 overflow must fail");
    assert!(decode(r#"{"kind":"tabs","active_idx":4294967296,"tabs":[]}"#).is_err(), "u32 overflow must fail");
    assert!(decode(r#"{"kind":"leaf","slot_id":"a",}"#).is_err(), "trailing comma must fail");
    assert!(decode(r#"{"kind":"leaf","slot_id":"a","title":"\\uD800"}"#).is_err(), "lone surrogate must fail");
    assert!(decode(r#"{"kind":"leaf","slot_id":"a","slot_id":"b"}"#).is_err(), "duplicate JSON key must fail (#6520)");
    assert!(decode(r#"{"kind":"bogus_node"}"#).is_err(), "unknown kind must fail");

    println!("__PROBE_RESULT__:{{\\"max_depth\\":{},\\"zero_vp_safe\\":true}}", MAX_DEPTH);
}
`,
        });
        ctx.assert.assertEqual(probe.ok, true, `Layout zero-viewport/depth/codec Rust probe failed: ${probe.error ?? probe.stderr}`);
        ctx.assert.assertEqual(probe.result?.max_depth, 64);
      },
    },

    {
      id: 'layout.breakpoints.px_and_cols_classification_and_sm_split',
      tier: 1,
      suite: 'layout',
      features: [51, 54],
      edgeCases: [],
      title: 'Breakpoints classify px/cols thresholds accurately and SM splits id_default_home into 5 ordered pages preserving session_ids',
      tags: ['breakpoints', 'sm-split', 'session-preservation', 'rust-probe'],
      async run(ctx) {
        const probe = await ctx.probes.rust.runRustContractProbe({
          id: 'layout-breakpoints-sm-split',
          repoRoot: ctx.repoRoot,
          deps: ['id-core'],
          timeoutMs: Math.min(ctx.timeoutMs, 180000),
          mainRs: `
use id_core::layout::{
    Breakpoint, breakpoint_cols, breakpoint_px, collect_slots, preset, split_for_breakpoint,
};

fn main() {
    assert_eq!(breakpoint_px(1280), Breakpoint::XL);
    assert_eq!(breakpoint_px(1279), Breakpoint::LG);
    assert_eq!(breakpoint_px(1024), Breakpoint::LG);
    assert_eq!(breakpoint_px(1023), Breakpoint::MD);
    assert_eq!(breakpoint_px(640), Breakpoint::MD);
    assert_eq!(breakpoint_px(639), Breakpoint::SM);
    assert_eq!(breakpoint_px(375), Breakpoint::SM);
    assert_eq!(breakpoint_px(0), Breakpoint::SM);

    assert_eq!(breakpoint_cols(120), Breakpoint::XL);
    assert_eq!(breakpoint_cols(119), Breakpoint::LG);
    assert_eq!(breakpoint_cols(90), Breakpoint::LG);
    assert_eq!(breakpoint_cols(89), Breakpoint::MD);
    assert_eq!(breakpoint_cols(60), Breakpoint::MD);
    assert_eq!(breakpoint_cols(59), Breakpoint::SM);

    let home = preset("id_default_home").expect("id_default_home");
    let orig_slots = collect_slots(&home);
    assert_eq!(orig_slots.len(), 5);

    for (bp, expected_pages) in [
        (Breakpoint::XL, 1usize),
        (Breakpoint::LG, 2usize),
        (Breakpoint::MD, 3usize),
        (Breakpoint::SM, 5usize),
    ] {
        let pages = split_for_breakpoint(&home, bp);
        assert_eq!(pages.len(), expected_pages, "unexpected page count for {bp:?}");
        let all_slots: Vec<_> = pages.iter().flat_map(|p| collect_slots(&p.root)).collect();
        assert_eq!(all_slots.len(), 5, "all 5 slots must be preserved at {bp:?}");
        for orig in &orig_slots {
            let found = all_slots.iter().find(|s| s.slot_id == orig.slot_id).expect("slot preserved");
            assert_eq!(found.session_id, orig.session_id, "session_id must be preserved verbatim at {bp:?}");
        }
    }

    let sm_pages = split_for_breakpoint(&home, Breakpoint::SM);
    let order: Vec<&str> = sm_pages.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(order, vec!["explore_graph", "stream", "discover", "apps", "qotd"]);

    println!("__PROBE_RESULT__:{{\\"sm_page_count\\":{}}}", sm_pages.len());
}
`,
        });
        ctx.assert.assertEqual(probe.ok, true, `Breakpoint Rust probe failed: ${probe.error ?? probe.stderr}`);
        ctx.assert.assertEqual(probe.result?.sm_page_count, 5);
      },
    },

    {
      id: 'layout.meta_app.pure_embed_containment_and_wasm_abi',
      tier: 1,
      suite: 'layout',
      features: [50],
      edgeCases: ['#3'],
      title: 'Layout meta-app ships import-free Web/Plaza WASM, pure app.toml, and stays strictly Pure while embedding impure children',
      tags: ['layout-meta-app', 'wasm', 'purity', 'embed', 'edge-case-3'],
      async run(ctx) {
        const appTomlPath = path.join(ctx.repoRoot, 'pkgs', 'id', 'apps', 'layout', 'app.toml');
        ctx.assert.assertFileExists(appTomlPath, 'apps/layout/app.toml');
        const parsed = ctx.probes.rust.parseAppToml(fs.readFileSync(appTomlPath, 'utf8'));
        ctx.assert.assertEqual(parsed.app?.id, 'layout');
        ctx.assert.assertEqual(parsed.app?.purity, 'pure', 'Layout meta-app must declare purity = "pure"');
        ctx.assert.assertEqual(parsed.app?.default_composition_mode, 'embed', 'Layout default mode must be embed');

        const webWasm = requireWasmTarget(ctx, 'layout', 'web');
        const plazaWasm = requireWasmTarget(ctx, 'layout', 'plaza');

        const webLife = await ctx.probes.wasm.runWebWasmLifecycle(webWasm, [{ participant: 1, input: 'preset:quarters' }], {
          prefix: 'web',
          runWasmTools: true,
          verifyRestore: true,
          verifyMalformedRestore: true,
        });
        ctx.assert.assertEqual(webLife.ok, true, `layout-web.wasm lifecycle failed: ${(webLife.errors ?? []).join('; ')}`);

        const plazaLife = await ctx.probes.wasm.runWebWasmLifecycle(plazaWasm, [{ participant: 1, input: 'preset:quarters' }], {
          prefix: 'plaza',
          runWasmTools: true,
          verifyRestore: true,
          verifyMalformedRestore: true,
        });
        ctx.assert.assertEqual(plazaLife.ok, true, `layout.wasm lifecycle failed: ${(plazaLife.errors ?? []).join('; ')}`);

        // Embed impure children into Layout workspace CapBridge -> host MUST remain strictly Pure (#3)
        const { embedMod } = await loadEmbedModules(ctx);
        const { CapBridge } = embedMod;
        const hostBridge = new CapBridge({
          sessionId: 'layout-host',
          appId: 'layout',
          mode: 'embed',
          allowedCaps: ['layout.self', 'embed.slot'],
        });
        ctx.assert.assertEqual(hostBridge.isPure(), true, 'Layout host starts Pure');

        for (const [sid, appId, caps] of [
          ['py', 'python-repl', ['exec.python', 'net.connect']],
          ['web', 'fetcher', ['http.fetch']],
        ]) {
          const childBridge = new CapBridge({ sessionId: sid, appId, mode: 'embed', allowedCaps: caps });
          ctx.assert.assertEqual(childBridge.isPure(), false, `Child ${appId} is Impure`);
          const comp = CapBridge.compose('embed', hostBridge, childBridge);
          ctx.assert.assertEqual(comp.parentEffective.isPure, true, 'Layout host MUST remain Pure while embedding impure children');
          ctx.assert.assertEqual(comp.allowDirectIpc, false, 'Embed containment forbids direct IPC');
          ctx.assert.assertEqual(comp.isolationEnforced, true);
        }
        ctx.assert.assertEqual(hostBridge.isPure(), true, 'Layout host bridge remains strictly Pure');
      },
    },

    {
      id: 'layout.dom.chrome_cdp_responsive_breakpoints_no_overflow',
      tier: 1,
      suite: 'layout',
      features: [50, 54],
      edgeCases: [],
      title: 'Real Chrome CDP verifies zero horizontal overflow and session preservation across XL, LG, MD, SM (375px), and XL-return',
      tags: ['dom', 'chrome-cdp', 'responsive', 'breakpoints'],
      async run(ctx) {
        const httpBase = requireHttpBase(ctx);
        const url = `${httpBase}/layout/responsive`;
        const browser = await ctx.probes.dom.launchBrowser({ timeoutMs: Math.min(ctx.timeoutMs, 15000) });
        try {
          const page = await browser.openPage(url, { width: 1440, height: 900 });
          const resp = await page.verifyResponsiveBreakpoints(
            [
              { name: 'XL', width: 1440, height: 900 },
              { name: 'LG', width: 1100, height: 800 },
              { name: 'MD', width: 768, height: 800 },
              { name: 'SM', width: 375, height: 667 },
              { name: 'XL-return', width: 1440, height: 900 },
            ],
            { tolerancePx: 1 },
          );
          ctx.assert.assertEqual(resp.ok, true, `Responsive breakpoint audit failed: ${JSON.stringify(resp)}`);
          ctx.assert.assertEqual(resp.pageErrors.length, 0, 'Zero page errors allowed across viewport resizes');

          // Confirm SM activates mobile nav & single-column stack without overflow
          await page.setViewport(375, 667);
          const smOverflow = await page.checkNoHorizontalOverflow(1);
          ctx.assert.assertEqual(smOverflow.ok, true, `SM 375px horizontal overflow detected: ${JSON.stringify(smOverflow)}`);
          const navInfo = await page.queryInfo('.mobile-nav');
          ctx.assert.assertEqual(navInfo.visible, true, '.mobile-nav must become visible at SM (375px)');
        } finally {
          await browser.close();
        }
      },
    },

    // =========================================================================
    // TIER 2 (5 tests)
    // =========================================================================
    {
      id: 'layout.sessions.preset_and_breakpoint_switch_preserves_background',
      tier: 2,
      suite: 'layout',
      features: [50, 54],
      edgeCases: [],
      title: 'Switching presets and breakpoints backgrounds live WasmSessionPool apps cleanly with zero restarts and preserved state',
      tags: ['session-pool', 'background-ticks', 'preset-switch', 'embed-mjs'],
      async run(ctx) {
        const { embedMod } = await loadEmbedModules(ctx);
        const { WasmSessionPool } = embedMod;
        const wasmPath = resolveLayoutOrDemoWebWasm(ctx);
        const wasmBytes = fs.readFileSync(wasmPath);

        const pool = new WasmSessionPool();
        const slotIds = ['explore_graph', 'stream', 'discover', 'apps', 'qotd'];
        const initialSnapshots = new Map();

        for (const slotId of slotIds) {
          const sid = `sess-${slotId}`;
          const mounted = await pool.mount({
            sessionId: sid,
            appId: `app-${slotId}`,
            slotId,
            pageId: 'workspace',
            bytes: wasmBytes,
            allowedCaps: ['layout.self', 'time.tick'],
          });
          ctx.assert.assertEqual(mounted.reused, false);
          ctx.assert.assertEqual(mounted.status, 'foreground');
          pool.sendInput(sid, 1, 'step');
          initialSnapshots.set(sid, pool.getSnapshot(sid));
        }
        ctx.assert.assertEqual(pool.size, 5, 'All 5 mounted sessions must be live in WasmSessionPool');

        // Switch to single preset -> background 4 secondary slots without destroying them
        for (const bgSlot of ['stream', 'discover', 'apps', 'qotd']) {
          ctx.assert.assertEqual(pool.background(`sess-${bgSlot}`), true, `Backgrounding sess-${bgSlot} must succeed`);
        }
        const bySid = new Map(pool.listSessions().map((s) => [s.sessionId, s]));
        ctx.assert.assertEqual(bySid.get('sess-stream')?.status, 'background');
        ctx.assert.assertEqual(bySid.get('sess-explore_graph')?.status, 'foreground');
        ctx.assert.assertEqual(pool.size, 5, 'Backgrounding must NEVER destroy sessions');

        // Backgrounded sessions remain tickable while backgrounded
        const tickResults = pool.tickBackground(Date.now(), { onlyBackground: true, respectInterval: false });
        const streamWants = pool.getWants('sess-stream');
        const hasTickSub = Array.isArray(streamWants?.subscribe)
          && streamWants.subscribe.some((s) => typeof s === 'string' && s.startsWith('time.tick:'));
        if (hasTickSub) {
          const ticked = tickResults.filter((r) => r.ticked === true);
          ctx.assert.assertEqual(ticked.length, 4, 'All 4 backgrounded tick-subscribed sessions must tick');
        }

        // Simulate breakpoint SM -> XL re-attachment: re-mount by sessionId MUST reuse existing live instance (reused === true)
        for (const slotId of slotIds) {
          const sid = `sess-${slotId}`;
          const reattached = await pool.mount({
            sessionId: sid,
            appId: `app-${slotId}`,
            slotId,
            pageId: 'workspace',
            bytes: wasmBytes,
          });
          ctx.assert.assertEqual(reattached.reused, true, `Slot ${slotId} must reuse live session without restart`);
          ctx.assert.assertEqual(reattached.sessionId, sid, `Slot ${slotId} sessionId must remain unchanged`);
          ctx.assert.assertEqual(reattached.status, 'foreground', `Slot ${slotId} must return to foreground`);
          ctx.assert.assertEqual(pool.has(sid), true, `Slot ${slotId} must remain registered in pool`);
          ctx.assert.assert(pool.getView(sid).length > 0, `Slot ${slotId} view must stay live after foreground`);
          if (!hasTickSub) {
            ctx.assert.assertEqual(pool.getSnapshot(sid), initialSnapshots.get(sid), `Slot ${slotId} snapshot preserved`);
          }
        }
      },
    },

    {
      id: 'layout.fault_isolation.child_crash_contained_to_slot',
      tier: 2,
      suite: 'layout',
      features: [50],
      edgeCases: ['#3'],
      title: 'Child app WASM trap / crash stays isolated to its slot in WasmSessionPool while Layout host and sibling slots keep running',
      tags: ['fault-isolation', 'wasm-trap', 'session-pool', 'edge-case-3'],
      async run(ctx) {
        const { embedMod, runtimeMod } = await loadEmbedModules(ctx);
        const { WasmSessionPool, CapBridge } = embedMod;
        const { WebWasmApp } = runtimeMod;

        const healthyWasm = resolveLayoutOrDemoWebWasm(ctx);
        const healthyBytes = fs.readFileSync(healthyWasm);
        const trapBytes = ctx.probes.wasm.buildSyntheticWasm({
          prefix: 'web',
          trapOnUpdate: true,
          trapMessage: 'roc_panic: isolated child trap',
        });

        const pool = new WasmSessionPool();
        const hostBridge = new CapBridge({
          sessionId: 'layout-host',
          appId: 'layout',
          mode: 'embed',
          allowedCaps: ['layout.self', 'embed.slot'],
        });

        await pool.mount({
          sessionId: 'slot-left',
          appId: 'healthy-app',
          slotId: 'left',
          bytes: healthyBytes,
        });
        await pool.mount({
          sessionId: 'slot-right',
          appId: 'crashing-app',
          slotId: 'right',
          bytes: trapBytes,
        });

        let caughtTrap = null;
        try {
          pool.sendInput('slot-right', 1, 'boom');
        } catch (err) {
          caughtTrap = err;
        }
        ctx.assert.assert(caughtTrap !== null, 'Crashing child WASM must throw on update inside WasmSessionPool');
        ctx.assert.assertIncludes(
          String(caughtTrap.message || ''),
          'isolated child trap',
          'Child trap error must surface guest crash diagnostic',
        );

        // Healthy sibling WASM session in the same pool continues running completely unaffected
        pool.sendInput('slot-left', 1, 'still-alive');
        const siblingView = pool.getView('slot-left');
        ctx.assert.assert(typeof siblingView === 'string' && siblingView.length > 0, 'Healthy sibling WASM view must remain operational');
        const snap = pool.getSnapshot('slot-left');
        pool.restoreSnapshot('slot-left', snap);
        ctx.assert.assertEqual(pool.getView('slot-left'), siblingView, 'Healthy sibling snapshot/restore stays intact after neighbor trap');
        ctx.assert.assertEqual(hostBridge.isPure(), true, 'Layout host remains healthy and Pure');
      },
    },

    {
      id: 'layout.introspection.embedded_app_tier_isolation_and_degradation',
      tier: 2,
      suite: 'layout',
      features: [50, 51, 54],
      edgeCases: ['#4'],
      title: 'Embedded app denied Tiers 1-3 degrades cleanly to Tier 0 in WasmSessionPool with zero sibling/page/background leakage',
      tags: ['introspection', 'layout-host', 'degradation', 'embed-mjs', 'edge-case-4'],
      async run(ctx) {
        const { embedMod } = await loadEmbedModules(ctx);
        const { WasmSessionPool, CAP_ERRORS } = embedMod;
        const wasmBytes = fs.readFileSync(resolveLayoutOrDemoWebWasm(ctx));

        const pool = new WasmSessionPool();
        await pool.mount({
          sessionId: 'slot_a1',
          appId: 'embedded-widget',
          slotId: 'slot_a1',
          pageId: 'page-a',
          allowedCaps: ['layout.self'],
          rect: { x: 0, y: 0, width: 320, height: 240 },
          focused: true,
          bytes: wasmBytes,
        });
        await pool.mount({
          sessionId: 'slot_a2',
          appId: 'private-vault',
          slotId: 'slot_a2',
          pageId: 'page-a',
          allowedCaps: ['layout.self'],
          rect: { x: 320, y: 0, width: 320, height: 240 },
          bytes: wasmBytes,
        });
        await pool.mount({
          sessionId: 'slot_b1',
          appId: 'other-page-mail',
          slotId: 'slot_b1',
          pageId: 'page-b',
          allowedCaps: ['layout.self'],
          bytes: wasmBytes,
        });
        await pool.mount({
          sessionId: 'slot_bg1',
          appId: 'bg-sync-agent',
          slotId: 'slot_bg1',
          pageId: 'page-b',
          allowedCaps: ['layout.self'],
          escalated: true,
          bytes: wasmBytes,
        });
        pool.background('slot_bg1');

        // Tiers 1, 2, 3 MUST fail closed with zero leakage; Tier 0 succeeds cleanly
        for (const tier of [1, 2, 3]) {
          const res = pool.inspect(tier, { requesterSessionId: 'slot_a1' });
          ctx.assert.assertEqual(res.ok, false, `Ungranted Tier ${tier} must fail closed`);
          ctx.assert.assertEqual(res.error, CAP_ERRORS.CAP_DENIED);
          const raw = JSON.stringify(res);
          ctx.assert.assertNotIncludes(raw, 'private-vault');
          ctx.assert.assertNotIncludes(raw, 'other-page-mail');
          ctx.assert.assertNotIncludes(raw, 'bg-sync-agent');
        }
        const degraded = pool.inspect(0, { requesterSessionId: 'slot_a1' });
        ctx.assert.assertEqual(degraded.ok, true, 'Graceful degradation to Tier 0 must return own rect');
        ctx.assert.assertDeepEqual(degraded.self.rect, { x: 0, y: 0, width: 320, height: 240 });
        ctx.assert.assertEqual(degraded.self.tickCount, undefined, 'Tier 0 must redact Tier 3 telemetry');

        // Wildcard "*" unlocks Tier 2 pages but STILL cannot unlock Tier 3 sensor telemetry
        await pool.mount({
          sessionId: 'slot_wild',
          appId: 'wildcard-app',
          slotId: 'slot_wild',
          pageId: 'page-a',
          allowedCaps: ['*'],
          bytes: wasmBytes,
        });
        const wildT2 = pool.inspect(2, { requesterSessionId: 'slot_wild' });
        ctx.assert.assertEqual(wildT2.ok, true, 'Wildcard "*" unlocks Tier 2 foreground pages');
        ctx.assert.assertNotIncludes(JSON.stringify(wildT2), 'bg-sync-agent', 'Tier 2 must not leak background sessions');
        const wildT3 = pool.inspect(3, { requesterSessionId: 'slot_wild' });
        ctx.assert.assertEqual(wildT3.ok, false, 'Tier 3 sensor telemetry must refuse wildcard *');
        ctx.assert.assertEqual(wildT3.error, CAP_ERRORS.CAP_DENIED);
        ctx.assert.assertEqual(wildT3.requiredCap, 'layout.inspect.background');

        // Explicit Tier 3 grant succeeds and reveals background + escalated telemetry
        await pool.mount({
          sessionId: 'slot_admin',
          appId: 'monitor-app',
          slotId: 'slot_admin',
          pageId: 'page-a',
          allowedCaps: ['layout.inspect.background'],
          bytes: wasmBytes,
        });
        const okT3 = pool.inspect(3, { requesterSessionId: 'slot_admin' });
        ctx.assert.assertEqual(okT3.ok, true);
        ctx.assert.assertEqual(okT3.background.length, 1);
        ctx.assert.assertEqual(okT3.background[0].appId, 'bg-sync-agent');
        ctx.assert.assertEqual(okT3.background[0].escalated, true);
      },
    },

    {
      id: 'layout.recursion.nested_layout_and_composition_tree',
      tier: 2,
      suite: 'layout',
      features: [50, 51],
      edgeCases: ['#3'],
      title: 'Recursive Layout-inside-Layout composes Split/Tabs/SidePanel/Grid with exact containment bounds and transitive Embed purity',
      tags: ['recursion', 'nested-layout', 'rust-probe', 'edge-case-3'],
      async run(ctx) {
        const probe = await ctx.probes.rust.runRustContractProbe({
          id: 'layout-recursive-composition-tree',
          repoRoot: ctx.repoRoot,
          deps: ['id-core'],
          timeoutMs: Math.min(ctx.timeoutMs, 180000),
          mainRs: `
use id_core::layout::{
    LayoutNode, Rect, SplitDir, TabBarPos, TabSpec,
    hit_test, preset, solve,
};

fn main() {
    let nested_grid = preset("quarters").expect("quarters");
    let nested_side = preset("side_panel").expect("side_panel");
    let tabs = LayoutNode::Tabs {
        bar_pos: TabBarPos::Top,
        active_idx: 0,
        tabs: vec![
            TabSpec { id: "grid_tab".into(), label: "GridTab".into(), badge: String::new(), node: nested_grid },
            TabSpec { id: "side_tab".into(), label: "SideTab".into(), badge: String::new(), node: nested_side },
        ],
    };
    let root = LayoutNode::Split {
        dir: SplitDir::Horizontal,
        weights: vec![1, 2],
        children: vec![
            LayoutNode::leaf("outer_nav", "nav", "sess-nav", "Nav"),
            tabs,
        ],
    };

    let vp = Rect::new(0, 0, 1200, 800);
    let slots = solve(&root, vp);
    assert_eq!(slots.len(), 1 + 4 + 2);

    // Active leaves: outer_nav (x in 0..400) + 4 quarters inside x in 400..1200
    let active: Vec<_> = slots.iter().filter(|s| s.active).collect();
    assert_eq!(active.len(), 5);
    assert_eq!(hit_test(&slots, 100, 400).unwrap().slot_id, "outer_nav");
    assert_eq!(hit_test(&slots, 500, 100).unwrap().slot_id, "top_left");
    assert_eq!(hit_test(&slots, 1000, 600).unwrap().slot_id, "bottom_right");

    // Non-overlapping pairwise check across all active leaves
    for i in 0..active.len() {
        for j in (i + 1)..active.len() {
            let a = active[i].rect;
            let b = active[j].rect;
            let overlap_x = a.x < b.x + b.width && b.x < a.x + a.width;
            let overlap_y = a.y < b.y + b.height && b.y < a.y + a.height;
            assert!(!(overlap_x && overlap_y), "active nested leaves must not overlap");
        }
    }
    println!("__PROBE_RESULT__:{{\\"active_leaves\\":{}}}", active.len());
}
`,
        });
        ctx.assert.assertEqual(probe.ok, true, `Recursive layout Rust probe failed: ${probe.error ?? probe.stderr}`);
        ctx.assert.assertEqual(probe.result?.active_leaves, 5);

        // Verify transitive Embed purity via real CapBridge: outer Layout -> inner Layout -> impure grandchild
        const { embedMod } = await loadEmbedModules(ctx);
        const { CapBridge } = embedMod;
        const grandchild = new CapBridge({ sessionId: 'gc', appId: 'impure-net', mode: 'embed', allowedCaps: ['http.fetch'] });
        const innerLayout = new CapBridge({ sessionId: 'inner', appId: 'layout', mode: 'embed', allowedCaps: ['layout.self', 'embed.slot'] });
        const outerLayout = new CapBridge({ sessionId: 'outer', appId: 'layout', mode: 'embed', allowedCaps: ['layout.self', 'embed.slot'] });

        const innerComp = CapBridge.compose('embed', innerLayout, grandchild);
        ctx.assert.assertEqual(innerComp.parentEffective.isPure, true, 'Inner Layout stays Pure under Embed');
        ctx.assert.assertEqual(innerComp.childEffective.isPure, false, 'Impure grandchild stays Impure');

        const outerComp = CapBridge.compose('embed', outerLayout, innerLayout);
        ctx.assert.assertEqual(outerComp.parentEffective.isPure, true, 'Outer Layout stays Pure hosting inner Layout');
      },
    },

    {
      id: 'layout.dom.chrome_cdp_session_persistence_across_preset_switch',
      tier: 2,
      suite: 'layout',
      features: [50, 54],
      edgeCases: [],
      title: 'Real Chrome CDP verifies live pane state & sessionId survive preset switch and background ticks with zero restarts',
      tags: ['dom', 'chrome-cdp', 'session-persistence'],
      async run(ctx) {
        const httpBase = requireHttpBase(ctx);
        const url = `${httpBase}/layout/workspace`;
        const browser = await ctx.probes.dom.launchBrowser({ timeoutMs: Math.min(ctx.timeoutMs, 15000) });
        try {
          const page = await browser.openPage(url, { width: 1280, height: 800 });
          await page.waitForFunction(
            'typeof window.__idWorkspace === "object" && window.__idWorkspace !== null && typeof window.__idWorkspace.whenIdle === "function"',
            { timeoutMs: 5000, label: 'layout __idWorkspace ready' },
          );
          await page.evaluate('window.__idWorkspace.ready');

          const bootInfo = await page.evaluate(`(() => {
            const el = document.getElementById('pane-a-wasm');
            const stage = el?.shadowRoot?.querySelector('.roc-stage');
            return {
              defined: Boolean(customElements.get('roc-wasm-app')),
              isRealPool: Boolean(window.__idWorkspace?.isRealSessionPool()),
              sessionState: el?.sessionState ?? null,
              stageVisible: Boolean(stage && !stage.hidden),
              stageTextLen: stage ? String(stage.textContent || '').trim().length : 0,
            };
          })()`);
          ctx.assert.assertEqual(bootInfo.defined, true, 'roc-wasm-app custom element must be registered');
          ctx.assert.assertEqual(bootInfo.isRealPool, true, 'Workspace must use real WasmSessionPool');
          ctx.assert.assertEqual(bootInfo.sessionState, 'ready', '#pane-a-wasm must reach ready state');
          ctx.assert.assertEqual(bootInfo.stageVisible, true, '#pane-a-wasm Shadow DOM .roc-stage must be visible');
          ctx.assert.assert(bootInfo.stageTextLen > 0, '#pane-a-wasm Shadow DOM view must be non-empty');

          await page.click('#pane-a-inc');
          await page.click('#pane-a-inc');

          const before = await page.evaluate('window.__idWorkspace.getPaneState("sess-pane-a-001")');
          ctx.assert.assertEqual(before.inPool, true, 'Pane A must be mounted in real WasmSessionPool');
          ctx.assert.assertEqual(before.inputCount, 2, 'Pane A must record 2 WASM inputs before preset switch');
          ctx.assert.assertEqual(before.tickCount, 0, 'Pane A tickCount must start at 0');
          ctx.assert.assertEqual(before.restartCount, 0, 'Pane A restartCount must be 0');
          ctx.assert.assertEqual(before.background, false, 'Pane A must start in foreground');
          ctx.assert.assert(before.viewLen > 0, 'Pane A must have rendered non-empty WASM view');

          // Background Pane A via preset switch and tick it while backgrounded
          await page.click('#preset-single');
          const bgState = await page.evaluate('window.__idWorkspace.getPaneState("sess-pane-a-001")');
          ctx.assert.assertEqual(bgState.background, true, 'Pane A must transition to background');
          ctx.assert.assertEqual(bgState.status, 'background', 'Pool status must be background');

          await page.click('#tick-bg');
          const tickedState = await page.evaluate('window.__idWorkspace.getPaneState("sess-pane-a-001")');
          ctx.assert.assertEqual(tickedState.tickCount, 1, 'WasmSessionPool.tickBackground must deliver real tick');

          await page.click('#preset-home');
          await page.evaluate('window.__idWorkspace.whenIdle()');

          const after = await page.evaluate('window.__idWorkspace.getPaneState("sess-pane-a-001")');
          ctx.assert.assertEqual(after.inPool, true, 'Pane A must remain mounted in pool');
          ctx.assert.assertEqual(after.sessionId, before.sessionId, 'Pane A sessionId must survive preset switch');
          ctx.assert.assertEqual(after.restartCount, 0, 'Pane A restartCount must remain 0');
          ctx.assert.assertEqual(after.inputCount, 2, 'Pane A must retain prior input count');
          ctx.assert.assertEqual(after.tickCount, 1, 'Pane A must retain background tickCount');
          ctx.assert.assertEqual(after.background, false, 'Pane A must return to foreground');
          ctx.assert.assertEqual(after.status, 'foreground', 'Pool status must return to foreground');

          const stageAfter = await page.evaluate(`(() => {
            const el = document.getElementById('pane-a-wasm');
            const stage = el?.shadowRoot?.querySelector('.roc-stage');
            return Boolean(stage && !stage.hidden);
          })()`);
          ctx.assert.assertEqual(stageAfter, true, '#pane-a-wasm Shadow DOM .roc-stage must remain visible after foreground');
          ctx.assert.assertEqual(page.getPageErrors().length, 0, 'Zero Chrome page errors');
          ctx.assert.assertEqual(page.getConsoleErrors().length, 0, 'Zero Chrome console errors');
        } finally {
          await browser.close();
        }
      },
    },
  ];
}
