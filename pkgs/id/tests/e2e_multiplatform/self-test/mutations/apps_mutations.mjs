import fs from 'node:fs';
import path from 'node:path';
import { cloneMutatedRepoContext } from './base_mutations.mjs';
import {
  buildAsteroidsWasm,
  buildBurrowWasm,
  buildChessWasm,
  buildChip8Wasm,
  buildJiraWasm,
  buildMindMapWasm,
  buildOrbitWasm,
  buildPacifismWasm,
  buildSketchWasm,
  startAppsHttpServer,
  writeAppsStdioScripts,
} from '../fixtures/apps_fixtures.mjs';

function makeWasmMutation({ id, suite, targetTestIds, description, appId, buildMutatedBytes }) {
  return {
    id,
    suite,
    targetTestIds,
    description,
    async apply(compliantCtx, mutDir) {
      const res = await cloneMutatedRepoContext(compliantCtx, mutDir, async (mutRepo, mutCtx) => {
        const wasmPath = path.join(mutRepo, 'pkgs/id/apps', appId, 'web', `${appId}-web.wasm`);
        fs.writeFileSync(wasmPath, buildMutatedBytes());
        return { ctx: mutCtx };
      });
      return { ctx: res.ctx };
    },
  };
}

function makeHttpMutation({ id, suite, targetTestIds, description, faults, mutateStdio = null }) {
  return {
    id,
    suite,
    targetTestIds,
    description,
    async apply(compliantCtx, mutDir) {
      const res = await cloneMutatedRepoContext(compliantCtx, mutDir, async (_mutRepo, mutCtx) => {
        if (mutateStdio) {
          const mutStdioDir = path.join(mutDir, 'stdio');
          const mutatedCmds = writeAppsStdioScripts(mutStdioDir, mutateStdio);
          mutCtx.targets = {
            ...(mutCtx.targets ?? {}),
            stdioCommands: {
              ...(mutCtx.targets?.stdioCommands ?? {}),
              ...mutatedCmds,
            },
          };
        }
        const srv = await startAppsHttpServer(faults);
        mutCtx.endpoints = {
          ...(mutCtx.endpoints ?? {}),
          appsHttp: srv.url,
        };
        return {
          ctx: mutCtx,
          cleanup: async () => {
            await srv.close();
          },
        };
      });
      return {
        ctx: res.ctx,
        ...(res.cleanup ? { cleanup: res.cleanup } : {}),
      };
    },
  };
}

export function getMutations() {
  return [
    // 1. Chess illegal move accepted
    makeWasmMutation({
      id: 'mut.apps.chess_illegal_move_accepted',
      suite: 'games',
      targetTestIds: ['games.t2.chess_checkers_ttt_illegal_moves_and_turn_refusal'],
      description: 'Chess WASM accepts illegal pawn jump e2e5 instead of refusing without mutating board/turn',
      appId: 'chess',
      buildMutatedBytes: () => buildChessWasm({ allowIllegalMoves: true }),
    }),

    // 2. Asteroids float / restore nondeterminism
    makeWasmMutation({
      id: 'mut.apps.asteroids_float_nondeterminism',
      suite: 'games',
      targetTestIds: ['games.t2.asteroids_pacifism_deterministic_fixed_point_replay'],
      description: 'Asteroids WASM introduces fractional float drift & drops velocity on restore, breaking EC #15 determinism',
      appId: 'asteroids',
      buildMutatedBytes: () => buildAsteroidsWasm({ nonDeterministicRestore: true }),
    }),

    // 3. Pacifism gate post collision ignored
    makeWasmMutation({
      id: 'mut.apps.pacifism_gate_post_no_death',
      suite: 'games',
      targetTestIds: ['games.t2.asteroids_pacifism_deterministic_fixed_point_replay'],
      description: 'Pacifism WASM ignores gate post collision so player fails to die on post impact',
      appId: 'pacifism',
      buildMutatedBytes: () => buildPacifismWasm({ ignoreGatePostCollision: true }),
    }),

    // 4. Burrow rock block bypassed
    makeWasmMutation({
      id: 'mut.apps.burrow_rock_bypassed',
      suite: 'games',
      targetTestIds: ['games.t2.burrow_blocked_rock_and_colony_pack_full'],
      description: 'Burrow WASM allows digging directly through rock [3,1] instead of returning blocked-rock',
      appId: 'burrow',
      buildMutatedBytes: () => buildBurrowWasm({ bypassRockBlock: true }),
    }),

    // 5. Orbit duplicate tick accepted
    makeWasmMutation({
      id: 'mut.apps.orbit_duplicate_tick_accepted',
      suite: 'games',
      targetTestIds: ['games.t2.orbit_idempotent_redelivery_and_tick_refusals'],
      description: 'Orbit WASM advances tick on duplicate tick number instead of returning already-advanced',
      appId: 'orbit',
      buildMutatedBytes: () => buildOrbitWasm({ acceptDuplicateTick: true }),
    }),

    // 6. CHIP-8 invalid opcode unhandled
    makeWasmMutation({
      id: 'mut.apps.chip8_invalid_opcode_unhandled',
      suite: 'games',
      targetTestIds: ['games.t2.chip8_invalid_opcode_and_stack_overflow_traps'],
      description: 'CHIP-8 WASM silently ignores invalid opcodes instead of halting cleanly with diagnostic',
      appId: 'chip8',
      buildMutatedBytes: () => buildChip8Wasm({ ignoreInvalidOpcode: true }),
    }),

    // 7. Playable board posts forged turn signer accepted
    makeHttpMutation({
      id: 'mut.apps.board_post_forged_signer_accepted',
      suite: 'games',
      targetTestIds: ['games.t2.board_posts_forged_signer_and_unverified_package'],
      description: 'Board game turn endpoint skips signer & Ed25519 signature validation',
      faults: { acceptForgedBoardTurnSigner: true },
    }),

    // 8a. IRC missing room write cap check (cap_denied)
    makeHttpMutation({
      id: 'mut.apps.irc_missing_cap_denied',
      suite: 'social',
      targetTestIds: ['social.t2.irc_cap_denied_unknown_verb_and_roc_utf8'],
      description: 'IRC omits cap_denied room write capability check and accepts unauthorized writes',
      faults: { ircSkipCapCheck: true },
    }),

    // 8b. IRC line-stdio ANSI 0x1B ESC byte leak
    makeHttpMutation({
      id: 'mut.apps.irc_stdio_esc_byte_leak',
      suite: 'social',
      targetTestIds: [
        'social.t1.irc_chat_commands_links_and_stdio',
        'social.t2.irc_cap_denied_unknown_verb_and_roc_utf8',
      ],
      description: 'IRC line-stdio emits ANSI 0x1B ESC bytes on stdout in violation of line protocol',
      faults: {},
      mutateStdio: { ircLeakEsc: true },
    }),

    // 9. phpBB tombstone renumbers remaining posts (#13096 regression)
    makeHttpMutation({
      id: 'mut.apps.phpbb_tombstone_renumbers_posts',
      suite: 'social',
      targetTestIds: ['social.t2.phpbb_tombstones_no_renumber_depth_and_themes'],
      description: 'phpBB renumbers post #3 to #2 when post #2 is tombstoned',
      faults: { phpbbRenumberOnTombstone: true },
    }),

    // 10. Twitter accepts tampered ATProto CAR
    makeHttpMutation({
      id: 'mut.apps.twitter_tampered_atproto_car_accepted',
      suite: 'social',
      targetTestIds: ['social.t2.twitter_char_cap_forged_token_and_bad_atproto'],
      description: 'ATProto verifier skips CAR block hash, commit signature, and MST validation',
      faults: { twitterSkipAtprotoCarVerify: true },
    }),

    // 11. Instagram bypasses magic-byte MIME check (#5342 regression)
    makeHttpMutation({
      id: 'mut.apps.instagram_spoofed_mime_rejected_bypass',
      suite: 'social',
      targetTestIds: ['social.t2.instagram_spoofed_mime_oversize_and_private_cap'],
      description: 'Instagram media upload skips magic-byte MIME verification and accepts HTML masquerading as image/png',
      faults: { instagramSkipMagicMimeCheck: true },
    }),

    // 12. AppResult mislabels unattested host outcome as verified (#2054 inv. 8 regression)
    makeHttpMutation({
      id: 'mut.apps.app_result_unattested_mislabeled_verified',
      suite: 'social',
      targetTestIds: ['social.t2.app_result_unattested_badge_and_bad_witness'],
      description: 'Global activity stream labels unattested host-only app_result as attested=true / verified',
      faults: { appResultMislabelUnattested: true },
    }),

    // 13. External chat proxy write enabled by default (#13929 regression)
    makeHttpMutation({
      id: 'mut.apps.proxy_write_enabled_by_default',
      suite: 'social',
      targetTestIds: ['social.t2.proxy_write_off_default_and_scope_ceiling'],
      description: 'Proxy adapter enables outbound write send gate by default without explicit grant',
      faults: { proxyWriteEnabledDefault: true },
    }),

    // 14. Notion repeat import creates duplicates
    makeHttpMutation({
      id: 'mut.apps.notion_repeat_import_duplicates',
      suite: 'knowledge',
      targetTestIds: ['knowledge.t1.notion_workspace_authority_and_idempotent_import'],
      description: 'Notion importer duplicates unchanged pages on repeat import instead of being idempotent',
      faults: { notionDuplicateOnReimport: true },
    }),

    // 15. Obsidian YAML frontmatter stripped/corrupted (#1369 regression)
    makeHttpMutation({
      id: 'mut.apps.obsidian_yaml_frontmatter_corrupted',
      suite: 'knowledge',
      targetTestIds: ['knowledge.t1.obsidian_vault_wikilinks_and_yaml_frontmatter'],
      description: 'Obsidian save strips YAML frontmatter instead of preserving it verbatim',
      faults: { obsidianStripFrontmatter: true },
    }),

    // 16. Obsidian #17070 regression: #save-btn stays stuck disabled after offline draft reopen (EC #11)
    makeHttpMutation({
      id: 'mut.apps.obsidian_17070_save_btn_stuck_disabled',
      suite: 'knowledge',
      targetTestIds: ['knowledge.t2.obsidian_offline_draft_save_btn_cdp_17070'],
      description: 'Obsidian web editor leaves #save-btn stuck disabled=true on offline draft reopen (#17070)',
      faults: { obsidian17070StuckDisabled: true },
    }),

    // 17. Core Graph D2 private transclusion leaks metadata/title/scope/count (EC #6)
    makeHttpMutation({
      id: 'mut.apps.core_graph_d2_private_leak',
      suite: 'knowledge',
      targetTestIds: ['knowledge.t2.core_graph_d2_private_transclusion_a1_a10'],
      description: 'Core Graph leaks private title, scope, mode, and hidden_count on unavailable D2 transclusion slot',
      faults: { coreGraphLeakPrivateMetadata: true },
    }),

    // 18. Jira hard DAG cycle accepted
    makeWasmMutation({
      id: 'mut.apps.jira_dag_cycle_accepted',
      suite: 'knowledge',
      targetTestIds: ['knowledge.t2.jira_dag_cycles_and_invalid_transitions'],
      description: 'Jira WASM skips hard dependency DAG cycle check and accepts cyclic blocks edges',
      appId: 'jira',
      buildMutatedBytes: () => buildJiraWasm({ allowDagCycle: true }),
    }),

    // 19. Mind Map descendant reparent cycle accepted
    makeWasmMutation({
      id: 'mut.apps.mind_map_descendant_cycle_accepted',
      suite: 'knowledge',
      targetTestIds: ['knowledge.t2.mind_map_descendant_cycle_and_sketch_cross_author'],
      description: 'Mind Map WASM accepts reparenting a node under its own descendant instead of refused-cycle',
      appId: 'mind-map',
      buildMutatedBytes: () => buildMindMapWasm({ allowDescendantCycle: true }),
    }),

    // 20. Sketch cross-author undo allowed
    makeWasmMutation({
      id: 'mut.apps.sketch_cross_author_undo_allowed',
      suite: 'knowledge',
      targetTestIds: ['knowledge.t2.mind_map_descendant_cycle_and_sketch_cross_author'],
      description: 'Sketch WASM allows participant B to undo participant A stroke instead of refusing cross-author undo',
      appId: 'sketch',
      buildMutatedBytes: () => buildSketchWasm({ allowCrossAuthorUndo: true }),
    }),

    // 21. Native export leaks payload files before ACL closure refusal (R11 regression)
    makeHttpMutation({
      id: 'mut.apps.native_export_writes_before_acl_fail',
      suite: 'knowledge',
      targetTestIds: ['knowledge.t2.interchange_fail_closed_native_export_and_acl'],
      description: 'Native export writes partial payload file to outDir before checking ACL closure failure (R11)',
      faults: { nativeExportWriteBeforeAclFail: true },
    }),

    // 22. Talk Page silently retargets pinned comment version on successor (#9128 §8.6 regression)
    makeHttpMutation({
      id: 'mut.apps.talk_page_silently_retargets_version',
      suite: 'knowledge',
      targetTestIds: ['knowledge.t2.talk_page_pinned_version_tamper_and_auth'],
      description: 'Talk Page mutates pinned_version from v1 to v2 when successor version v2 is created',
      faults: { talkPageSilentlyRetargetVersion: true },
    }),
  ];
}
