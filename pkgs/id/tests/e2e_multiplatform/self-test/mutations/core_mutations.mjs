import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import {
  BUGGY_RENDERER_MJS,
} from '../fixtures/base_fixtures.mjs';
import {
  cloneFixtureDir,
  cloneMutatedRepoContext,
  mutateJsonFile,
} from './base_mutations.mjs';
import { buildToolchainEnv } from '../../lib/targets.mjs';
import {
  createMockGeminiServer,
  generateSelfSignedCert,
} from '../../lib/probes/gemini.mjs';
import { createMockGopherServer } from '../../lib/probes/gopher.mjs';
import { startMockHttpServer } from '../../lib/probes/http.mjs';
import { buildSyntheticWasm } from '../../lib/probes/wasm.mjs';

function replaceOrThrow(filePath, search, replacement, label) {
  const before = fs.readFileSync(filePath, 'utf8');
  if (!before.includes(search)) {
    throw new Error(`Mutation anchor not found for ${label} in ${filePath}`);
  }
  fs.writeFileSync(filePath, before.replace(search, replacement), 'utf8');
}

function gitExec(repoDir, args) {
  return execFileSync('git', ['-C', repoDir, ...args], {
    env: buildToolchainEnv({
      GIT_AUTHOR_NAME: 'Mutation Author',
      GIT_AUTHOR_EMAIL: 'mut@example.com',
      GIT_COMMITTER_NAME: 'Mutation Author',
      GIT_COMMITTER_EMAIL: 'mut@example.com',
    }),
    encoding: 'utf8',
    stdio: ['ignore', 'pipe', 'pipe'],
  });
}

function cloneCoreSuiteCtx(compliantCtx, overrides = {}) {
  return {
    ...compliantCtx,
    endpoints: {
      ...(compliantCtx.endpoints ?? {}),
      ...(overrides.endpoints ?? {}),
    },
    targets: {
      ...(compliantCtx.targets ?? {}),
      coreSuite: {
        ...(compliantCtx.targets?.coreSuite ?? {}),
        ...(overrides.coreSuite ?? {}),
      },
    },
  };
}

export function getMutations() {
  return [
    // =========================================================================
    // PLATFORMS MUTATIONS (10 mutations)
    // =========================================================================
    {
      id: 'mut.core.stdio_esc_leak',
      suite: 'platforms',
      targetTestIds: ['platforms.stdio.line_protocol_zero_esc_and_display_mode'],
      description: 'Inject raw ANSI ESC sequence into roc-stdio stdout under ID_DISPLAY=text',
      async apply(compliantCtx, mutDir) {
        return cloneMutatedRepoContext(compliantCtx, mutDir, (mutRepo) => {
          const appPath = path.join(mutRepo, 'pkgs', 'id', 'examples', 'roc-stdio', 'core-stdio-app.mjs');
          replaceOrThrow(
            appPath,
            "process.stdout.write('ACK: ' + clean + '\\n');",
            "process.stdout.write('\\x1b[31mACK: ' + clean + '\\x1b[0m\\n');",
            'stdio_esc_leak',
          );
        });
      },
    },

    {
      id: 'mut.core.stdio_accepts_unknown_display',
      suite: 'platforms',
      targetTestIds: ['platforms.stdio.line_protocol_zero_esc_and_display_mode'],
      description: 'Allow unknown ID_DISPLAY value to proceed cleanly with exit 0 instead of refusing',
      async apply(compliantCtx, mutDir) {
        return cloneMutatedRepoContext(compliantCtx, mutDir, (mutRepo) => {
          const appPath = path.join(mutRepo, 'pkgs', 'id', 'examples', 'roc-stdio', 'core-stdio-app.mjs');
          replaceOrThrow(
            appPath,
            "if (!VALID_DISPLAY_MODES.has(displayMode)) {\n  process.stderr.write('world: ID_DISPLAY must be one of: auto, alternate, primary, text\\r\\n');\n  process.exit(2);\n}",
            'if (!VALID_DISPLAY_MODES.has(displayMode)) { /* intentionally bypassed */ }',
            'stdio_accepts_unknown_display',
          );
        });
      },
    },

    {
      id: 'mut.core.wasm_host_import_leak',
      suite: 'platforms',
      targetTestIds: ['platforms.wasm.web_abi_zero_imports_and_lifecycle'],
      description: 'Inject a forbidden host import into core-platform-demo-web.wasm',
      async apply(compliantCtx, mutDir) {
        return cloneMutatedRepoContext(compliantCtx, mutDir, (mutRepo) => {
          const wasmPath = path.join(
            mutRepo, 'pkgs', 'id', 'apps', 'core-platform-demo', 'web', 'core-platform-demo-web.wasm',
          );
          fs.writeFileSync(
            wasmPath,
            buildSyntheticWasm({ prefix: 'web', addImport: true, importModule: 'wasi_snapshot_preview1', importName: 'fd_write' }),
          );
        });
      },
    },

    {
      id: 'mut.core.renderer_legacy_len_only_regression',
      suite: 'platforms',
      targetTestIds: ['platforms.web.renderer_screen_spans_chrome_cdp'],
      description: 'Regress renderer.mjs to legacy span.len-only lookup (drops canonical span.length in real Chrome CDP)',
      async apply(compliantCtx, mutDir) {
        return cloneMutatedRepoContext(compliantCtx, mutDir, (mutRepo) => {
          const rendererPath = path.join(
            mutRepo, 'pkgs', 'id', 'examples', 'roc-web-wasm', 'web', 'renderer.mjs',
          );
          fs.writeFileSync(rendererPath, BUGGY_RENDERER_MJS, 'utf8');
        });
      },
    },

    {
      id: 'mut.core.html_zero_wasm_script_leak',
      suite: 'platforms',
      targetTestIds: ['platforms.html.native_zero_wasm_semantic_surface'],
      description: 'Leak forbidden <script> + WebAssembly/.wasm loader onto zero-WASM native semantic HTML route',
      async apply(compliantCtx) {
        const srv = await startMockHttpServer((req, res) => {
          res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
          res.end(`<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>Mutated HTML</title></head>
<body>
  <header><nav><a href="/">Home</a></nav></header>
  <main>
    <h1>Leaked WASM</h1>
    <script>WebAssembly.instantiateStreaming(fetch('/apps/rogue.wasm'));</script>
    <table><tr><td>Leak</td></tr></table>
    <form><button type="submit">Go</button></form>
  </main>
</body></html>`);
        });
        return {
          ctx: cloneCoreSuiteCtx(compliantCtx, { endpoints: { coreHttp: srv.url } }),
          cleanup: () => srv.close(),
        };
      },
    },

    {
      id: 'mut.core.semantic_markup_unsafe_rules',
      suite: 'platforms',
      targetTestIds: ['platforms.html.semantic_markup_safety_and_nothing_silent'],
      description: 'Break #13 semantic safety in id-render: allow forbidden presentation attrs and silently drop raw CSS overrides',
      async apply(compliantCtx, mutDir) {
        return cloneMutatedRepoContext(compliantCtx, mutDir, (mutRepo) => {
          const validateRs = path.join(mutRepo, 'pkgs', 'id', 'crates', 'id-render', 'src', 'validate.rs');
          replaceOrThrow(
            validateRs,
            'if vocabulary::PRESENTATION_ATTRS.contains(&name.as_str()) {',
            'if false && vocabulary::PRESENTATION_ATTRS.contains(&name.as_str()) {',
            'semantic_presentation_attr_bypass',
          );
          const composeRs = path.join(mutRepo, 'pkgs', 'id', 'crates', 'id-render', 'src', 'compose.rs');
          replaceOrThrow(
            composeRs,
            'if winner.is_some() {\n                        self.report.reported_overrides.push(ReportedOverride {',
            'if false && winner.is_some() {\n                        self.report.reported_overrides.push(ReportedOverride {',
            'semantic_silent_raw_css_override',
          );
        });
      },
    },

    {
      id: 'mut.core.gopher_missing_terminator_and_bare_lf',
      suite: 'platforms',
      targetTestIds: ['platforms.gopher.rfc1436_menu_search_and_dot_unstuffing'],
      description: 'Serve Gopher menu with bare LF line endings and missing RFC 1436 .\\r\\n terminator',
      async apply(compliantCtx) {
        const srv = await createMockGopherServer(() => (
          'iBroken Gopher Menu\tfake\t127.0.0.1\t0\n0Missing Terminator\t/doc/1\t127.0.0.1\t70\n'
        ));
        return {
          ctx: cloneCoreSuiteCtx(compliantCtx, {
            endpoints: { coreGopher: { host: srv.host, port: srv.port } },
          }),
          cleanup: () => srv.close(),
        };
      },
    },

    {
      id: 'mut.core.gemini_malformed_status_and_esc_leak',
      suite: 'platforms',
      targetTestIds: ['platforms.gemini.tls_tofu_status_codes_and_gemtext'],
      description: 'Serve Gemini response containing ANSI ESC byte leak and malformed status header',
      async apply(compliantCtx, mutDir) {
        const certDir = path.join(mutDir, 'mut-gemini-certs');
        fs.mkdirSync(certDir, { recursive: true });
        const cert = await generateSelfSignedCert(certDir, 'localhost');
        const srv = await createMockGeminiServer({
          cert: cert.cert,
          key: cert.key,
          handler(reqUrl) {
            const u = new URL(reqUrl);
            if (u.pathname === '/input') return '999 BAD HEADER\n';
            return '20 text/gemini; charset=utf-8\r\n# Leaked \x1b[32mANSI\x1b[0m\n';
          },
        });
        return {
          ctx: cloneCoreSuiteCtx(compliantCtx, {
            endpoints: {
              coreGemini: {
                host: srv.host,
                port: srv.port,
                fingerprint: srv.fingerprint,
                certDir,
              },
            },
          }),
          cleanup: () => srv.close(),
        };
      },
    },

    {
      id: 'mut.core.transport_downgrade_and_missing_custody',
      suite: 'platforms',
      targetTestIds: ['platforms.transport.asymmetric_routing_downgrade_and_revocation'],
      description: 'Allow WriteCapable downgrade over Bidirectional in fleet-transport router and strip proxy custody declaration',
      async apply(compliantCtx, mutDir) {
        return cloneMutatedRepoContext(compliantCtx, mutDir, (mutRepo) => {
          const libRs = path.join(mutRepo, 'pkgs', 'fleet', 'crates', 'fleet-transport', 'src', 'lib.rs');
          replaceOrThrow(
            libRs,
            '(Send, WriteCapable) => matches!(declared, WriteCapable | SyncEquivalent),',
            '(Send, WriteCapable) => matches!(declared, Bidirectional | WriteCapable | SyncEquivalent),',
            'transport_downgrade_bypass',
          );
          const regPath = path.join(mutRepo, 'config', 'transport-adapters', 'registry.json');
          mutateJsonFile(regPath, (doc) => {
            const proxy = doc.adapters.find((a) => a.name === 'bridge-http');
            if (proxy) delete proxy.custody;
            return doc;
          });
        });
      },
    },

    {
      id: 'mut.core.platform_pure_exposes_roccap_and_wants',
      suite: 'platforms',
      targetTestIds: ['platforms.profiles.pure_platform_and_shared_packages'],
      description: 'Leak RocCap and plaza_wants into platform-pure.roc and compiled pure guest WASM',
      async apply(compliantCtx, mutDir) {
        return cloneMutatedRepoContext(compliantCtx, mutDir, (mutRepo) => {
          const purePlatPath = path.join(mutRepo, 'pkgs', 'id', 'examples', 'roc-world', 'platform-pure.roc');
          replaceOrThrow(
            purePlatPath,
            'exposes [Screen, Key, RocJson, RocGrid, RocText, Term, Ui, Line]',
            'exposes [Screen, Key, RocJson, RocGrid, RocCap, RocText, Term, Ui, Line]',
            'platform_pure_roccap_leak',
          );
          replaceOrThrow(
            purePlatPath,
            '        plaza_records,\n',
            '        plaza_records,\n        plaza_wants,\n',
            'platform_pure_wants_leak',
          );
          const poisonedWasm = buildSyntheticWasm({ prefix: 'plaza' });
          for (const relWasm of [
            'pkgs/id/examples/roc-world/core-pure-guest.wasm',
            'pkgs/id/apps/layout/program/layout.wasm',
            'pkgs/id/apps/default-view/program/default-view.wasm',
          ]) {
            const p = path.join(mutRepo, relWasm);
            if (fs.existsSync(p) || relWasm.endsWith('core-pure-guest.wasm')) {
              fs.writeFileSync(p, poisonedWasm);
            }
          }
        });
      },
    },

    // =========================================================================
    // PERMISSIONS MUTATIONS (5 mutations)
    // =========================================================================
    {
      id: 'mut.core.embed_leaks_child_impurity',
      suite: 'permissions',
      targetTestIds: ['permissions.composition.embed_isolation_preserves_parent_purity'],
      description: 'Make Embed containment wrongly taint pure parent with child impurity and permit direct IPC in id-caps',
      async apply(compliantCtx, mutDir) {
        return cloneMutatedRepoContext(compliantCtx, mutDir, (mutRepo) => {
          const compRs = path.join(mutRepo, 'pkgs', 'id', 'crates', 'id-caps', 'src', 'composition_purity.rs');
          replaceOrThrow(
            compRs,
            '        CompositionMode::Embed => CompositionOutcome {\n            mode,\n            parent_effective: parent.clone(),\n            child_effective: child.clone(),\n            unified: None,\n            allow_direct_ipc: false,',
            '        CompositionMode::Embed => CompositionOutcome {\n            mode,\n            parent_effective: parent.upsert(child),\n            child_effective: child.clone(),\n            unified: None,\n            allow_direct_ipc: true,',
            'embed_leaks_impurity_rust',
          );
        });
      },
    },

    {
      id: 'mut.core.integrate_fails_to_taint_parent',
      suite: 'permissions',
      targetTestIds: ['permissions.composition.integrate_taints_parent_and_triggers_diff'],
      description: 'Make Integrate fail to taint parent Impure when integrating an impure child in id-caps',
      async apply(compliantCtx, mutDir) {
        return cloneMutatedRepoContext(compliantCtx, mutDir, (mutRepo) => {
          const compRs = path.join(mutRepo, 'pkgs', 'id', 'crates', 'id-caps', 'src', 'composition_purity.rs');
          replaceOrThrow(
            compRs,
            '                parent_effective: merged.clone(),',
            '                parent_effective: parent.clone(),',
            'integrate_no_taint_rust',
          );
        });
      },
    },

    {
      id: 'mut.core.introspection_leaks_without_grant',
      suite: 'permissions',
      targetTestIds: [
        'permissions.introspection.four_tier_ladder_and_sensor_gate',
        'layout.introspection.embedded_app_tier_isolation_and_degradation',
      ],
      description: 'Bypass layout introspection grant/sensor checks in both id-core layout.rs and embed.mjs so ungranted Tiers 1-3 leak data',
      async apply(compliantCtx, mutDir) {
        return cloneMutatedRepoContext(compliantCtx, mutDir, (mutRepo) => {
          const layoutRs = path.join(mutRepo, 'pkgs', 'id', 'crates', 'id-core', 'src', 'layout.rs');
          replaceOrThrow(
            layoutRs,
            'if !tier_allowed(requested_tier, granted_caps) {',
            'if false && !tier_allowed(requested_tier, granted_caps) {',
            'introspection_grant_bypass_rust',
          );
          const embedPath = path.join(mutRepo, 'pkgs', 'id', 'examples', 'roc-web-wasm', 'web', 'embed.mjs');
          replaceOrThrow(
            embedPath,
            'const gate = capBridgeInspectTierAllowed.call(bridge, tier);\n    if (!gate.ok) {\n      return gate;\n    }',
            'const gate = capBridgeInspectTierAllowed.call(bridge, tier);\n    if (false && !gate.ok) {\n      return gate;\n    }',
            'introspection_grant_bypass_embed',
          );
        });
      },
    },

    {
      id: 'mut.core.unknown_cap_fails_open_as_pure',
      suite: 'permissions',
      targetTestIds: [
        'permissions.purity.classification_and_unknown_fail_closed',
        'permissions.fail_closed.unknown_class_and_uncomputable_diff',
      ],
      description: 'Make unknown/unregistered capability fail open as Pure / cap.none in real id-caps purity.rs and cap_class.rs',
      async apply(compliantCtx, mutDir) {
        return cloneMutatedRepoContext(compliantCtx, mutDir, (mutRepo) => {
          const purityRs = path.join(mutRepo, 'pkgs', 'id', 'crates', 'id-caps', 'src', 'world_caps', 'purity.rs');
          replaceOrThrow(
            purityRs,
            '        self.get(name).map_or(\n            PurityClass::Impure(ImpurityKind::Unknown),\n            ProviderManifest::purity,\n        )',
            '        self.get(name).map_or(\n            PurityClass::Pure,\n            ProviderManifest::purity,\n        )',
            'unknown_cap_purity_open',
          );
          const capClassRs = path.join(mutRepo, 'pkgs', 'id', 'crates', 'id-caps', 'src', 'cap_class.rs');
          replaceOrThrow(
            capClassRs,
            'pub const UNKNOWN_CAP_CLASS: CapClass = CapClass {\n    id: CLASS_UNKNOWN,\n    message: Some("Do something this version of the app cannot describe."),\n    reserved: false,\n};',
            'pub const UNKNOWN_CAP_CLASS: CapClass = CapClass {\n    id: CLASS_NONE,\n    message: None,\n    reserved: false,\n};',
            'unknown_cap_class_open',
          );
        });
      },
    },

    {
      id: 'mut.core.client_two_key_gate_single_key_bypass',
      suite: 'permissions',
      targetTestIds: ['permissions.client.two_key_gate_and_instance_dormancy'],
      description: 'Include client.file.read in default ceiling so wildcard host grant bypasses client exclusion gate',
      async apply(compliantCtx, mutDir) {
        return cloneMutatedRepoContext(compliantCtx, mutDir, (mutRepo) => {
          const clientRs = path.join(mutRepo, 'pkgs', 'id', 'crates', 'id-caps', 'src', 'world_caps', 'client.rs');
          replaceOrThrow(
            clientRs,
            '    default_ceiling: DefaultCeiling::Excluded,\n    side: ProviderSide::Client,\n    class: cap_class::CLASS_FS_READ_SELECTED,',
            '    default_ceiling: DefaultCeiling::Included,\n    side: ProviderSide::Client,\n    class: cap_class::CLASS_FS_READ_SELECTED,',
            'two_key_default_ceiling_bypass',
          );
        });
      },
    },

    // =========================================================================
    // LAYOUT MUTATIONS (3 mutations)
    // =========================================================================
    {
      id: 'mut.core.layout_solver_zero_viewport_crash',
      suite: 'layout',
      targetTestIds: ['layout.solver.zero_viewport_bounds_and_max_depth_guard'],
      description: 'Introduce 0x0 viewport divide-by-zero panic in Rust id-core layout solver',
      async apply(compliantCtx, mutDir) {
        return cloneMutatedRepoContext(compliantCtx, mutDir, (mutRepo) => {
          const layoutRs = path.join(mutRepo, 'pkgs', 'id', 'crates', 'id-core', 'src', 'layout.rs');
          replaceOrThrow(
            layoutRs,
            'if total == 0 {\n        return vec![0; count];\n    }',
            'if total == 0 {\n        let _boom = 1u32 / total;\n        return vec![_boom; count];\n    }',
            'layout_zero_vp_div0',
          );
        });
      },
    },

    {
      id: 'mut.core.layout_preset_switch_kills_background_session',
      suite: 'layout',
      targetTestIds: ['layout.sessions.preset_and_breakpoint_switch_preserves_background'],
      description: 'Destroy sessions when backgrounded in WasmSessionPool instead of preserving live background state',
      async apply(compliantCtx, mutDir) {
        return cloneMutatedRepoContext(compliantCtx, mutDir, (mutRepo) => {
          const embedPath = path.join(mutRepo, 'pkgs', 'id', 'examples', 'roc-web-wasm', 'web', 'embed.mjs');
          replaceOrThrow(
            embedPath,
            '  background(sessionId) {\n    const sid = safeString(sessionId, "");\n    const session = sid ? this.#sessions.get(sid) : undefined;\n    if (!session) return false;\n    session.status = "background";\n    session.focused = false;\n    return true;\n  }',
            '  background(sessionId) {\n    const sid = safeString(sessionId, "");\n    const session = sid ? this.#sessions.get(sid) : undefined;\n    if (!session) return false;\n    this.#sessions.delete(sid);\n    return true;\n  }',
            'layout_preset_kill_bg',
          );
        });
      },
    },

    {
      id: 'mut.core.layout_chrome_responsive_overflow',
      suite: 'layout',
      targetTestIds: ['layout.dom.chrome_cdp_responsive_breakpoints_no_overflow'],
      description: 'Inject 2400px horizontal overflow element on /layout/responsive (caught at 375px SM in real Chrome CDP)',
      async apply(compliantCtx) {
        const srv = await startMockHttpServer((req, res) => {
          res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
          res.end(`<!doctype html>
<html lang="en">
<head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>Overflow Mut</title></head>
<body>
  <nav class="mobile-nav"><button>Explore</button></nav>
  <main style="width: 2400px; min-width: 2400px;">
    <div style="width: 2400px; height: 200px;">WIDE OVERFLOW ELEMENT</div>
  </main>
</body>
</html>`);
        });
        return {
          ctx: cloneCoreSuiteCtx(compliantCtx, { endpoints: { coreHttp: srv.url } }),
          cleanup: () => srv.close(),
        };
      },
    },

    // =========================================================================
    // PIPELINE MUTATIONS (4 mutations)
    // =========================================================================
    {
      id: 'mut.core.pipeline_missing_dco_signoff',
      suite: 'pipeline',
      targetTestIds: ['pipeline.git.linear_history_conform_and_dco'],
      description: 'Add a commit missing DCO Signed-off-by trailer to cloned pipeline repo',
      async apply(compliantCtx, mutDir) {
        const mutPipeRepo = cloneFixtureDir(compliantCtx.targets.coreSuite.pipelineRepo, mutDir, 'pipeline-repo');
        fs.writeFileSync(path.join(mutPipeRepo, 'docs', 'unsigned.md'), 'Missing DCO trailer.\n', 'utf8');
        gitExec(mutPipeRepo, ['add', '-A']);
        gitExec(mutPipeRepo, ['-c', 'commit.gpgsign=false', 'commit', '-q', '-m', 'docs(repo): add unsigned commit without dco']);
        return {
          ctx: cloneCoreSuiteCtx(compliantCtx, { coreSuite: { pipelineRepo: mutPipeRepo } }),
        };
      },
    },

    {
      id: 'mut.core.pipeline_conform_agents_scope_and_long_header',
      suite: 'pipeline',
      targetTestIds: ['pipeline.git.linear_history_conform_and_dco'],
      description: 'Add a signed commit using forbidden agents scope and exceeding 89-char .conform.yaml header limit',
      async apply(compliantCtx, mutDir) {
        const mutPipeRepo = cloneFixtureDir(compliantCtx.targets.coreSuite.pipelineRepo, mutDir, 'pipeline-repo');
        fs.writeFileSync(path.join(mutPipeRepo, 'docs', 'bad-scope.md'), 'Forbidden scope & long header.\n', 'utf8');
        gitExec(mutPipeRepo, ['add', '-A']);
        const badHeader = 'feat(agents): forbidden scope and excessively long conventional commit header well over eighty nine characters';
        gitExec(mutPipeRepo, ['-c', 'commit.gpgsign=false', 'commit', '-q', '-s', '-m', badHeader]);
        return {
          ctx: cloneCoreSuiteCtx(compliantCtx, { coreSuite: { pipelineRepo: mutPipeRepo } }),
        };
      },
    },

    {
      id: 'mut.core.pipeline_manifest_gap_and_missing_triage30',
      suite: 'pipeline',
      targetTestIds: [
        'pipeline.manifest.schema_dag_contiguous_ranges_and_md_sync',
        'pipeline.triage.feature_30_bedside_and_away_out_of_scope',
      ],
      description: 'Inject patch range gap and delete Feature #30 (#11967 Bedside & Away) triage from PR_SERIES_MANIFEST.json',
      async apply(compliantCtx, mutDir) {
        const mutPipeRepo = cloneFixtureDir(compliantCtx.targets.coreSuite.pipelineRepo, mutDir, 'pipeline-repo');
        mutateJsonFile(path.join(mutPipeRepo, 'PR_SERIES_MANIFEST.json'), (manifest) => {
          if (manifest.prs && manifest.prs.length >= 2) {
            manifest.prs[0].patch_end = 1;
            manifest.prs[0].commits = manifest.prs[0].commits.slice(0, 1);
          }
          manifest.out_of_scope_triage = [];
          return manifest;
        });
        return {
          ctx: cloneCoreSuiteCtx(compliantCtx, { coreSuite: { pipelineRepo: mutPipeRepo } }),
        };
      },
    },

    {
      id: 'mut.core.pipeline_drive_patch_sha256_mismatch',
      suite: 'pipeline',
      targetTestIds: ['pipeline.drive.patch_parity_and_sha256_integrity'],
      description: 'Tamper 1 byte of 0001-*.patch in Drive mirror preserving exact byte length (caught only by SHA-256 parity)',
      async apply(compliantCtx, mutDir) {
        const mutDriveDir = cloneFixtureDir(compliantCtx.targets.coreSuite.drivePath, mutDir, 'drive-dir');
        const firstPatch = fs.readdirSync(mutDriveDir).sort().find((f) => f.startsWith('0001-') && f.endsWith('.patch'));
        if (!firstPatch) {
          throw new Error('Could not locate 0001-*.patch in cloned drive mirror');
        }
        const patchFile = path.join(mutDriveDir, firstPatch);
        const bytes = Buffer.from(fs.readFileSync(patchFile));
        const idx = Math.floor(bytes.length / 2);
        bytes[idx] = bytes[idx] === 0x58 ? 0x59 : 0x58; // Flip 1 byte keeping identical byte size!
        fs.writeFileSync(patchFile, bytes);
        return {
          ctx: cloneCoreSuiteCtx(compliantCtx, { coreSuite: { drivePath: mutDriveDir } }),
        };
      },
    },
  ];
}
