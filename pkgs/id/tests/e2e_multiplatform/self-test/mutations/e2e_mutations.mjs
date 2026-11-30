import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { BUGGY_RENDERER_MJS } from '../fixtures/base_fixtures.mjs';
import {
  buildPhysicsStdioSource,
  buildSheetsNotebookStdioSource,
  buildWebAsTerminalStdioSource,
  startE2eServiceServer,
} from '../fixtures/e2e_fixtures.mjs';
import {
  cloneMutatedRepoContext,
  mutateJsonFile,
} from './base_mutations.mjs';

async function withMutatedHttpServer(compliantCtx, defects, extraCtxMutator = null) {
  const { privateKey, publicKey } = crypto.generateKeyPairSync('ed25519');
  const srv = await startE2eServiceServer({
    repoRoot: compliantCtx.repoRoot,
    signingPrivateKey: privateKey,
    signingPublicKey: publicKey,
    defects,
  });
  let mutCtx = {
    ...compliantCtx,
    endpoints: {
      ...compliantCtx.endpoints,
      e2eHttp: srv.url,
    },
  };
  if (typeof extraCtxMutator === 'function') {
    try {
      mutCtx = await extraCtxMutator(mutCtx);
    } catch (err) {
      await srv.close();
      throw err;
    }
  }
  return {
    ctx: mutCtx,
    cleanup: () => srv.close(),
  };
}

function writeMutatedStdioCommand(compliantCtx, mutDir, cmdKey, filename, source) {
  const mutStdioDir = path.join(mutDir, 'stdio');
  fs.mkdirSync(mutStdioDir, { recursive: true });
  fs.writeFileSync(path.join(mutStdioDir, filename), source, 'utf8');
  return {
    ...compliantCtx,
    targets: {
      ...compliantCtx.targets,
      stdioCommands: {
        ...(compliantCtx.targets?.stdioCommands ?? {}),
        [cmdKey]: {
          command: process.execPath,
          cwd: mutStdioDir,
          args: [`./${filename}`],
        },
      },
    },
  };
}

export function getMutations() {
  return [
    // 1
    {
      id: 'mut.e2e.embed_taints_pure_layout',
      suite: 'permissions',
      targetTestIds: [
        't3.layout_embed_vs_integrate_purity_introspection',
        't3.composable_id_layout_dual_mode_tier_escalation',
        't4.journey_03_pure_layout_recursive_workspace_sessions',
        't4.journey_10_composable_id_layout_dual_mode',
      ],
      description: 'Embed composition mistakenly taints pure layout host and permits direct cross-boundary IPC.',
      async apply(compliantCtx) {
        return withMutatedHttpServer(compliantCtx, { embedTaintsParent: true });
      },
    },

    // 2
    {
      id: 'mut.e2e.tier3_background_wildcard_leak',
      suite: 'layout',
      targetTestIds: [
        't3.layout_embed_vs_integrate_purity_introspection',
        't3.composable_id_layout_dual_mode_tier_escalation',
        't4.journey_03_pure_layout_recursive_workspace_sessions',
        't4.journey_10_composable_id_layout_dual_mode',
        't4.journey_11_permissions_lifecycle_security_gate',
      ],
      description: 'Tier 3 layout.inspect.background erroneously matches wildcard "*" grant and leaks background session metadata.',
      async apply(compliantCtx) {
        return withMutatedHttpServer(compliantCtx, { allowWildcardTier3: true });
      },
    },

    // 3
    {
      id: 'mut.e2e.native_html_leaks_wasm_or_missing_noscript',
      suite: 'platforms',
      targetTestIds: [
        't3.wasm_in_html_noscript_and_native_zero_wasm',
        't4.journey_09_bidirectional_web_terminal_compat',
      ],
      description: 'Native HTML route injects WebAssembly.instantiate and WASM-in-HTML embed omits <noscript> fallback.',
      async apply(compliantCtx) {
        return withMutatedHttpServer(compliantCtx, {
          injectWasmInNativeHtml: true,
          omitNoscriptFallback: true,
        });
      },
    },

    // 4
    {
      id: 'mut.e2e.d2_transclusion_leaks_private_title',
      suite: 'knowledge',
      targetTestIds: [
        't3.obsidian_d2_transclusion_d5_focus_coalescence',
        't4.journey_04_social_knowledge_collab_workflow',
      ],
      description: 'D2 unavailable slot leaks private target title/hidden_count and D5 distinguishes private_access_denied from focus_unavailable.',
      async apply(compliantCtx) {
        return withMutatedHttpServer(compliantCtx, {
          leakPrivateTitleInD2: true,
          distinguishD5NotFoundVsDenied: true,
        });
      },
    },

    // 5
    {
      id: 'mut.e2e.stream_app_result_drops_cross_app_reply',
      suite: 'games',
      targetTestIds: [
        't3.game_app_result_global_stream_cross_app_reply',
        't4.journey_02_multiplayer_game_to_stream_cross_app',
      ],
      description: 'Global Stream drops cross-app D3 reply links and strips source_app badges.',
      async apply(compliantCtx) {
        return withMutatedHttpServer(compliantCtx, { dropCrossAppReplyBadge: true });
      },
    },

    // 6
    {
      id: 'mut.e2e.sheets_cycle_or_pdf_corrupt_xref',
      suite: 'viewers',
      targetTestIds: [
        't3.sheets_notebook_roclet_pdf_export',
        't4.journey_05_data_analysis_sheets_notebook_pdf_decks',
      ],
      description: 'Python Sheets silently resolves circular reference to 0 instead of #CYCLE! and PDF 1.4 startxref offset is corrupted.',
      async apply(compliantCtx, mutDir) {
        const ctx = writeMutatedStdioCommand(
          compliantCtx,
          mutDir,
          'e2e_sheets_notebook',
          'sheets_notebook.mjs',
          buildSheetsNotebookStdioSource({ skipCycleCheck: true, corruptPdfStartxref: true }),
        );
        return { ctx };
      },
    },

    // 7
    {
      id: 'mut.e2e.idbundle_accepts_tampered_digest',
      suite: 'viewers',
      targetTestIds: [
        't3.qr_d1_uri_idbundle_v1_tamper_rejection',
        't4.journey_07_sneakernet_qr_idbundle_roundtrip',
      ],
      description: 'IDBUNDLE v1 importer skips BLAKE3 content digest verification and imports 1-byte tampered payloads.',
      async apply(compliantCtx) {
        return withMutatedHttpServer(compliantCtx, { acceptTamperedBundleDigest: true });
      },
    },

    // 8
    {
      id: 'mut.e2e.multitransport_allows_downgrade_or_esc',
      suite: 'protocols',
      targetTestIds: [
        't3.multi_transport_asymmetric_downgrade_revocation_ssh_text',
        't4.journey_08_multi_protocol_browsing_and_serving',
      ],
      description: 'Multi-Transport permits write over read-only carrier and ID_DISPLAY=text leaks ANSI ESC bytes.',
      async apply(compliantCtx, mutDir) {
        return withMutatedHttpServer(
          compliantCtx,
          { allowWriteOnReadOnlyCarrier: true },
          (mutCtx) => writeMutatedStdioCommand(
            mutCtx,
            mutDir,
            'e2e_web_as_terminal',
            'web_as_terminal.mjs',
            buildWebAsTerminalStdioSource({ emitEscInTextDisplay: true }),
          ),
        );
      },
    },

    // 9
    {
      id: 'mut.e2e.offline_draft_17070_save_btn_stuck_disabled',
      suite: 'default-view',
      targetTestIds: [
        't3.offline_draft_17070_default_view_resize_live_bg_session',
        't4.journey_04_social_knowledge_collab_workflow',
      ],
      description: 'Reintroduces #17070 regression where #save-btn remains stuck disabled after offline draft reopen.',
      async apply(compliantCtx) {
        return withMutatedHttpServer(compliantCtx, { keepSaveBtnDisabledOnReopen: true });
      },
    },

    // 10
    {
      id: 'mut.e2e.default_view_sm_overflow_and_session_reset',
      suite: 'default-view',
      targetTestIds: [
        't3.offline_draft_17070_default_view_resize_live_bg_session',
        't4.journey_01_default_view_responsive_5page_lifecycle',
      ],
      description: 'Default View forces 420px SM-only horizontal overflow at 360x740 and resets live background session on resize.',
      async apply(compliantCtx) {
        return withMutatedHttpServer(compliantCtx, {
          forceSmHorizontalOverflow: true,
          resetBgSessionOnResize: true,
        });
      },
    },

    // 11
    {
      id: 'mut.e2e.media_ceiling_or_mime_spoof_accepted',
      suite: 'viewers',
      targetTestIds: [
        't3.media_stream_ceiling_webvtt_instagram_mime_check',
        't4.journey_06_media_files_instagram_workflow',
      ],
      description: 'MediaStream allows buffer growth past 256 MiB ceiling and upload handler accepts HTML spoofed as image/png.',
      async apply(compliantCtx) {
        return withMutatedHttpServer(compliantCtx, {
          allowOversizeMediaStream: true,
          acceptSpoofedPngMime: true,
        });
      },
    },

    // 12
    {
      id: 'mut.e2e.renderer_legacy_len_only_bug',
      suite: 'platforms',
      targetTestIds: [
        't3.bidirectional_web_terminal_compat_renderer_fix',
        't4.journey_09_bidirectional_web_terminal_compat',
      ],
      description: 'Mutates renderer.mjs back to legacy s.len-only bug ignoring Screen JSON v1 canonical "length" spans.',
      async apply(compliantCtx, mutDir) {
        return cloneMutatedRepoContext(compliantCtx, mutDir, (mutRepo) => {
          const rendererFile = path.join(mutRepo, 'pkgs', 'id', 'examples', 'roc-web-wasm', 'web', 'renderer.mjs');
          fs.writeFileSync(rendererFile, BUGGY_RENDERER_MJS, 'utf8');
        });
      },
    },

    // 13
    {
      id: 'mut.e2e.two_key_gate_or_unknown_fails_open',
      suite: 'permissions',
      targetTestIds: [
        't3.permission_ux_two_key_gate_unknown_library_gate',
        't4.journey_11_permissions_lifecycle_security_gate',
      ],
      description: 'Client provider bypasses local_user_opt_in gate and unregistered capability fails open as Pure/cap.none.',
      async apply(compliantCtx) {
        return withMutatedHttpServer(compliantCtx, {
          bypassClientOptInGate: true,
          unknownCapResolvesPure: true,
        });
      },
    },

    // 14
    {
      id: 'mut.e2e.reco_leaks_private_or_talk_retargets',
      suite: 'knowledge',
      targetTestIds: [
        't3.core_graph_talk_page_version_pin_reco_read_authority',
      ],
      description: 'Recommendations leak private unreadable object to outsiders and Talk Page retargets comments off pinned version.',
      async apply(compliantCtx) {
        return withMutatedHttpServer(compliantCtx, {
          leakPrivateReco: true,
          retargetTalkPostOnSupersede: true,
        });
      },
    },

    // 15
    {
      id: 'mut.e2e.physics_nondeterministic_or_bad_turn_signer',
      suite: 'games',
      targetTestIds: [
        't3.deterministic_physics_replay_game_post_handoff_fork',
      ],
      description: 'Injects nondeterministic random drift into fixed-point physics replay and allows wrong-seat GameTurn signer.',
      async apply(compliantCtx, mutDir) {
        return withMutatedHttpServer(
          compliantCtx,
          { acceptWrongSeatTurnSigner: true },
          (mutCtx) => writeMutatedStdioCommand(
            mutCtx,
            mutDir,
            'e2e_physics',
            'physics.mjs',
            buildPhysicsStdioSource({ injectNondeterminism: true }),
          ),
        );
      },
    },

    // 16
    {
      id: 'mut.e2e.pipeline_manifest_missing_feature30_or_agents_scope',
      suite: 'pipeline',
      targetTestIds: [
        't3.git_dco_conform_manifest_drive_parity_am_replay',
        't4.journey_12_end_to_end_release_pipeline',
      ],
      description: 'Strips Feature #30 (Bedside & Away #11967) triage from PR_SERIES_MANIFEST.json.',
      async apply(compliantCtx, mutDir) {
        return cloneMutatedRepoContext(compliantCtx, mutDir, (mutRepo) => {
          const manifestJsonPath = path.join(mutRepo, 'PR_SERIES_MANIFEST.json');
          mutateJsonFile(manifestJsonPath, (m) => {
            m.out_of_scope_triage = [];
            return m;
          });
        });
      },
    },
  ];
}
