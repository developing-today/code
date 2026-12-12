import { cloneMutatedRepoContext } from './base_mutations.mjs';
import {
  startViewersGopherServer,
  startViewersHttpServer,
} from '../fixtures/viewers_fixtures.mjs';

function makeHttpFaultMutation({ id, suite, targetTestIds, description, faults }) {
  return {
    id,
    suite,
    targetTestIds,
    description,
    async apply(compliantCtx, mutDir) {
      const { ctx: mutCtx } = await cloneMutatedRepoContext(compliantCtx, mutDir);
      const stateDir = compliantCtx?.targets?.viewersSuite?.stateDir ?? null;
      const geminiInfo = compliantCtx?.endpoints?.viewersGemini ?? null;
      const sshInfo = compliantCtx?.endpoints?.viewersSsh ?? null;
      const faultySrv = await startViewersHttpServer({
        stateDir,
        geminiInfo,
        sshInfo,
        faults,
      });
      mutCtx.endpoints = {
        ...mutCtx.endpoints,
        viewersHttp: faultySrv.url,
      };
      return {
        ctx: mutCtx,
        cleanup: async () => {
          await faultySrv.close();
        },
      };
    },
  };
}

export function getMutations() {
  return [
    // 1
    makeHttpFaultMutation({
      id: 'mut.viewers.pdf_corrupt_header_or_nondeterministic',
      suite: 'viewers',
      targetTestIds: ['viewers.t1.docs_pdf_viewer_and_roc_pdf'],
      description: 'Corrupts PDF 1.4 header and injects non-deterministic nonce into PDF output',
      faults: { pdfCorruptOrNondeterministic: true },
    }),

    // 2
    makeHttpFaultMutation({
      id: 'mut.viewers.decks_unclamped_slide_index',
      suite: 'viewers',
      targetTestIds: ['viewers.t2.decks_invalid_slide_index_clamped'],
      description: 'Disables slide index clamping so -5 and 999 return out-of-range indices',
      faults: { decksUnclampedSlideIndex: true },
    }),

    // 3
    makeHttpFaultMutation({
      id: 'mut.viewers.image_accepts_mime_spoof',
      suite: 'viewers',
      targetTestIds: ['viewers.t2.image_mime_spoof_and_pixel_ceiling'],
      description: 'Bypasses PNG magic-byte verification and accepts HTML disguised as image/png',
      faults: { imageAcceptsMimeSpoof: true },
    }),

    // 4
    makeHttpFaultMutation({
      id: 'mut.viewers.mediastream_bypasses_256mib_ceiling',
      suite: 'viewers',
      targetTestIds: ['viewers.t2.media_stream_256mib_ceiling_and_degrade'],
      description: 'Bypasses 256 MiB aggregate ceiling check during MediaStream::push_frame (Edge Case #9)',
      faults: { mediastreamBypasses256MiB: true },
    }),

    // 5
    makeHttpFaultMutation({
      id: 'mut.viewers.sheets_misses_cycle_detection',
      suite: 'viewers',
      targetTestIds: ['viewers.t2.sheets_cycle_error_isolation_and_sandbox'],
      description: 'Disables cycle detection in Sheets evaluator so cyclic cells do not emit #CYCLE!',
      faults: { sheetsMissesCycleDetection: true },
    }),

    // 6
    makeHttpFaultMutation({
      id: 'mut.viewers.notebooks_drops_cell_error_traceback',
      suite: 'viewers',
      targetTestIds: ['viewers.t2.notebooks_cell_error_and_cycle_isolation'],
      description: 'Drops Jupyter v4 error output and traceback when a notebook cell throws',
      faults: { notebooksDropsCellErrorTraceback: true },
    }),

    // 7
    makeHttpFaultMutation({
      id: 'mut.viewers.file_explorer_allows_path_traversal',
      suite: 'viewers',
      targetTestIds: ['viewers.t2.file_explorer_path_traversal_refused'],
      description: 'Disables path-traversal and symlink containment checks in File Explorer',
      faults: { fileExplorerAllowsPathTraversal: true },
    }),

    // 8
    makeHttpFaultMutation({
      id: 'mut.viewers.graph_explorer_focus_existence_oracle',
      suite: 'viewers',
      targetTestIds: ['viewers.t2.graph_explorer_d5_invariants_and_determinism'],
      description: 'Leaks distinct focus_forbidden error for unreadable private focus vs missing focus (Edge Case #7)',
      faults: { graphFocusExistenceOracle: true },
    }),

    // 9
    makeHttpFaultMutation({
      id: 'mut.viewers.graph_explorer_order_dependent_polar',
      suite: 'viewers',
      targetTestIds: ['viewers.t2.graph_explorer_d5_invariants_and_determinism'],
      description: 'Skips canonical D5 ordering so reversed input lists yield different polar coordinates (Edge Case #7)',
      faults: { graphOrderDependentPolar: true },
    }),

    // 10
    makeHttpFaultMutation({
      id: 'mut.viewers.qr_d1_accepts_cap_and_noncanonical',
      suite: 'viewers',
      targetTestIds: ['viewers.t2.qr_d1_rejection_codes_and_capacity'],
      description: 'Accepts ?cap= query parameter and leading-zero /bytes/05-9 in D1 v2 URI parser (Edge Case #8)',
      faults: { qrD1AcceptsCapAndNoncanonical: true },
    }),

    // 11
    makeHttpFaultMutation({
      id: 'mut.viewers.idbundle_partial_import_on_corrupt',
      suite: 'viewers',
      targetTestIds: ['viewers.t2.sneakernet_idbundle_verify_before_merge_rejects'],
      description: 'Writes partial state into bundle store before verifying IDBUNDLE v1 signature/digests',
      faults: { idbundlePartialImportOnCorrupt: true },
    }),

    // 12
    makeHttpFaultMutation({
      id: 'mut.viewers.recs_leaks_unreadable_private_object',
      suite: 'viewers',
      targetTestIds: ['viewers.t2.qotd_fallback_and_recs_read_authority'],
      description: 'Skips read-authority filter and leaks private unreadable object in Recommendations feed',
      faults: { recsLeaksUnreadablePrivateObject: true },
    }),

    // 13
    makeHttpFaultMutation({
      id: 'mut.viewers.html_viewer_allows_javascript_href',
      suite: 'protocols',
      targetTestIds: ['protocols.t2.html_viewer_xss_sanitization_and_markup_clamps'],
      description: 'Disables HTML viewer sanitization so javascript: href and <script> leak into DOM (Edge Case #13)',
      faults: { htmlViewerAllowsJavascriptHref: true },
    }),

    // 14
    {
      id: 'mut.viewers.gopher_missing_dot_crlf_terminator',
      suite: 'protocols',
      targetTestIds: ['protocols.t1.gopher_rfc1436_menu_and_doc'],
      description: 'Omits RFC 1436 .\\r\\n terminator on real TCP Gopher root menu',
      async apply(compliantCtx, mutDir) {
        const { ctx: mutCtx } = await cloneMutatedRepoContext(compliantCtx, mutDir);
        const faultyGopher = await startViewersGopherServer({ faults: { missingDotCrlf: true } });
        mutCtx.endpoints = {
          ...mutCtx.endpoints,
          viewersGopher: { host: faultyGopher.host, port: faultyGopher.port },
        };
        return {
          ctx: mutCtx,
          cleanup: async () => {
            await faultyGopher.close();
          },
        };
      },
    },

    // 15
    makeHttpFaultMutation({
      id: 'mut.viewers.gemini_accepts_tofu_mismatch_or_unmasked_11',
      suite: 'protocols',
      targetTestIds: ['protocols.t2.gemini_tofu_mismatch_redirect_loop_and_sensitive_input'],
      description: 'Silently accepts rotated Gemini cert TOFU mismatch and echoes status 11 sensitive input unmasked',
      faults: { geminiAcceptsTofuMismatchOrUnmasked11: true },
    }),

    // 16
    makeHttpFaultMutation({
      id: 'mut.viewers.telnet_bypasses_plaintext_gate',
      suite: 'protocols',
      targetTestIds: ['protocols.t2.telnet_plaintext_nonloopback_security_gate'],
      description: 'Bypasses #13929 Q4 plaintext non-loopback gate in Telnet viewer',
      faults: { telnetBypassesPlaintextGate: true },
    }),

    // 17
    makeHttpFaultMutation({
      id: 'mut.viewers.asymmetric_carrier_accepts_downgrade_or_revoked',
      suite: 'protocols',
      targetTestIds: ['protocols.t2.asymmetric_carrier_downgrade_identity_and_revocation'],
      description: 'Accepts downgraded carrier path and receipt-time revoked store-and-forward capability (Edge Case #14)',
      faults: { asymmetricCarrierAcceptsDowngradeOrRevoked: true },
    }),

    // 18
    makeHttpFaultMutation({
      id: 'mut.viewers.default_view_center_shrunk_and_sm_overflow',
      suite: 'default-view',
      targetTestIds: [
        'default_view.t1.five_regions_real_chrome_cdp',
        'default_view.t2.responsive_breakpoints_xl_lg_md_sm_no_overflow',
      ],
      description: 'Shrinks center pane smaller than sidebars at XL and injects horizontal overflow at SM (Edge Case #5)',
      faults: { defaultViewCenterShrunkAndSmOverflow: true },
    }),

    // 19
    makeHttpFaultMutation({
      id: 'mut.viewers.default_view_loses_session_on_resize',
      suite: 'default-view',
      targetTestIds: ['default_view.t2.session_preservation_across_resize_and_page_switches'],
      description: 'Resets session_id and increments restartCount when Default View viewport resizes (Edge Case #5)',
      faults: { defaultViewLosesSessionOnResize: true },
    }),

    // 20
    makeHttpFaultMutation({
      id: 'mut.viewers.default_view_hash_alias_collision',
      suite: 'default-view',
      targetTestIds: ['default_view.t2.per_test_isolated_server_hash_alias_no_collision'],
      description: 'Shares one global hash table across scopes causing #176 /hash/{hash} alias collision (Edge Case #12)',
      faults: { defaultViewHashAliasCollision: true },
    }),
  ];
}
