import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { MissingArtifactError } from '../../lib/assertions.mjs';
import { DEFAULT_DRIVE_ROOT_ID, buildToolchainEnv } from '../../lib/targets.mjs';

export const suiteMeta = {
  suite: 'pipeline',
  name: 'Git Conform/DCO, Numbered Patch Series, PR Manifest, Drive Parity & Read-Only Replay',
  tier: [1, 2],
  description:
    'Verifies central branch linear history, .conform.yaml & DCO 1.1 compliance (#71), numbered format-patches, Drive parity & SHA-256 content integrity, 100% read-only git am tree replay (#72), single authoritative PR_SERIES_MANIFEST.{json,md} (#73), and Feature #30 / #11967 Bedside & Away out-of-scope triage (#30).',
  features: [30, 71, 72, 73],
  edgeCases: [],
};

function detectGitBranchName(repoDir, fallbackRef) {
  if (!repoDir || !fs.existsSync(repoDir)) return fallbackRef;
  try {
    const out = execFileSync('git', ['-C', repoDir, 'rev-parse', '--abbrev-ref', 'HEAD'], {
      env: buildToolchainEnv(),
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'ignore'],
    }).trim();
    if (out && out !== 'HEAD') return out;
  } catch {
    // Fall back to configured ref
  }
  return fallbackRef;
}

function resolvePipelineConfig(ctx) {
  const cs = ctx.targets?.coreSuite;
  const pipelineRepo = cs?.pipelineRepo ?? ctx.repoRoot;
  const headRef = cs?.headRef ?? ctx.headRef ?? 'HEAD';
  const explicitBranch = cs?.branchName ?? ctx.branchName ?? null;
  const branchName = explicitBranch
    ?? (headRef && headRef !== 'HEAD' ? headRef : detectGitBranchName(pipelineRepo, 'HEAD'));
  return {
    pipelineRepo,
    fleetRepo: cs?.fleetRepo ?? ctx.fleetRoot,
    drivePath: cs?.drivePath ?? ctx.drivePath,
    driveMode: cs?.driveMode ?? ctx.driveMode ?? 'local-dir',
    driveListingJson: cs?.driveListingJson ?? null,
    driveRepoName: cs?.driveRepoName ?? ctx.driveRepoName ?? 'developing-today-code',
    driveRootId: cs?.driveRootId ?? ctx.driveRootId ?? DEFAULT_DRIVE_ROOT_ID,
    branchName,
    branchFolderId: cs?.branchFolderId ?? ctx.branchFolderId ?? null,
    baseRef: cs?.baseRef ?? ctx.baseRef ?? 'main',
    headRef,
    fleetBaseRef: cs?.fleetBaseRef ?? ctx.fleetBaseRef ?? 'main',
    fleetHeadRef: cs?.fleetHeadRef ?? ctx.fleetHeadRef ?? 'HEAD',
  };
}

export function getTests() {
  return [
    // =========================================================================
    // TIER 1 (5 tests)
    // =========================================================================
    {
      id: 'pipeline.git.linear_history_conform_and_dco',
      tier: 1,
      suite: 'pipeline',
      features: [71],
      edgeCases: [],
      title: 'Central branch history is strictly linear above baseRef and every commit obeys .conform.yaml and DCO 1.1',
      tags: ['git', 'conform', 'dco', 'linear-history'],
      async run(ctx) {
        const cfg = resolvePipelineConfig(ctx);
        ctx.assert.assertDirExists(cfg.pipelineRepo, 'pipeline git repository');

        const policyRes = ctx.probes.git_drive.loadConformPolicy(cfg.pipelineRepo, { required: true });
        ctx.assert.assertNoViolations(policyRes, 'loadConformPolicy');
        ctx.assert.assertEqual(policyRes.policy.maxHeaderLength, 89, '.conform.yaml header.length must be 89');
        ctx.assert.assertEqual(policyRes.policy.scopes.has('agents'), false, 'Forbidden scope agents must not be allowed');
        ctx.assert.assertEqual(policyRes.policy.scopes.has('id'), true, 'Scope id must be allowed');

        const inspected = ctx.probes.git_drive.verifyCommitsConformAndDco(cfg.pipelineRepo, {
          baseRef: cfg.baseRef,
          headRef: cfg.headRef,
          conformPolicy: policyRes.policy,
          requireConform: true,
          requireLinear: true,
          maxHeaderLength: 89,
          minCommits: 1,
          forbidAgentsScope: true,
        });
        ctx.assert.assertNoViolations(inspected, 'verifyCommitsConformAndDco');
        ctx.assert.assert(inspected.data.commits.length >= 1, 'Branch must have at least 1 commit above baseRef');
      },
    },

    {
      id: 'pipeline.git.conform_boundary_and_negative_rules',
      tier: 1,
      suite: 'pipeline',
      features: [71],
      edgeCases: [],
      title: 'Conform policy enforces 89-char Unicode boundary, forbids agents/empty scopes, allows breaking !, and requires final-paragraph DCO',
      tags: ['conform', 'dco', 'boundary'],
      async run(ctx) {
        const cfg = resolvePipelineConfig(ctx);
        const policyRes = ctx.probes.git_drive.loadConformPolicy(cfg.pipelineRepo, { required: true });
        ctx.assert.assertNoViolations(policyRes, 'loadConformPolicy');
        const policy = policyRes.policy;

        // Exact 89-char ASCII and multi-byte Unicode (89 code points, >89 UTF-8 bytes) pass; 90 fails
        const exact89 = `docs: ${'a'.repeat(83)}`;
        ctx.assert.assertEqual([...exact89].length, 89);
        ctx.assert.assertEqual(ctx.probes.git_drive.validateCommitHeader(exact89, policy).length, 0, 'Exact 89-char header must pass');

        const unicode89 = `docs: ♛🚀 ${'a'.repeat(80)}`;
        ctx.assert.assertEqual([...unicode89].length, 89);
        ctx.assert.assert(Buffer.byteLength(unicode89, 'utf8') > 89, 'Unicode header must exceed 89 UTF-8 bytes');
        ctx.assert.assertEqual(ctx.probes.git_drive.validateCommitHeader(unicode89, policy).length, 0, '89 Unicode code-point header must pass');

        const over90 = `docs: ♛🚀 ${'a'.repeat(81)}`;
        ctx.assert.assertEqual([...over90].length, 90);
        const longViol = ctx.probes.git_drive.validateCommitHeader(over90, policy);
        ctx.assert.assert(longViol.some((v) => v.code === 'CONFORM_HEADER_TOO_LONG'), '90-char header must fail CONFORM_HEADER_TOO_LONG');

        // Forbidden scope 'agents' & empty scope 'feat(): ...' fail
        const agentsViol = ctx.probes.git_drive.validateCommitHeader('feat(agents): forbidden scope test', policy, { forbidAgentsScope: true });
        ctx.assert.assert(agentsViol.some((v) => v.code === 'CONFORM_DISALLOWED_SCOPE'), 'agents scope must fail CONFORM_DISALLOWED_SCOPE');
        const emptyScopeViol = ctx.probes.git_drive.validateCommitHeader('feat(): empty scope test', policy);
        ctx.assert.assert(emptyScopeViol.some((v) => v.code === 'CONFORM_EMPTY_SCOPE'), 'Empty scope must fail CONFORM_EMPTY_SCOPE');

        // Breaking marker '!' and omitted scope pass
        ctx.assert.assertEqual(ctx.probes.git_drive.validateCommitHeader('test(e2e)!: breaking contract check', policy).length, 0);
        ctx.assert.assertEqual(ctx.probes.git_drive.validateCommitHeader('docs: omitted scope check', policy).length, 0);

        // DCO final trailer paragraph enforcement & malformed trailer rejection
        const missingDco = ctx.probes.git_drive.validateCommitDco('feat(id): test\n\nBody without trailer.\n');
        ctx.assert.assertEqual(missingDco.ok, false, 'Missing Signed-off-by must fail DCO');
        const malformedDco = ctx.probes.git_drive.validateCommitDco('feat(id): test\n\nSigned-off-by: Dev NoEmail\n');
        ctx.assert.assertEqual(malformedDco.ok, false, 'Signed-off-by without <email> must fail DCO');
        const bodyOnlyDco = ctx.probes.git_drive.validateCommitDco('feat(id): test\n\nSigned-off-by: Dev <dev@example.com>\n\nTrailing prose breaks trailer.\n');
        ctx.assert.assertEqual(bodyOnlyDco.ok, false, 'Signed-off-by outside final paragraph must fail DCO');
        const validDco = ctx.probes.git_drive.validateCommitDco('feat(id): test\n\nBody text.\n\nSigned-off-by: Dev <dev@example.com>\n');
        ctx.assert.assertEqual(validDco.ok, true, 'Valid final-paragraph Signed-off-by must pass DCO');
      },
    },

    {
      id: 'pipeline.patches.format_patch_numbering_headers_and_sha',
      tier: 1,
      suite: 'pipeline',
      features: [72],
      edgeCases: [],
      title: 'Binary git format-patch generates contiguous 0001..NNNN patches with exact mbox headers, SHAs, and SHA-256 digests',
      tags: ['format-patch', 'binary-patches', 'sha256'],
      async run(ctx) {
        const cfg = resolvePipelineConfig(ctx);
        const inspected = ctx.probes.git_drive.verifyCommitsConformAndDco(cfg.pipelineRepo, {
          baseRef: cfg.baseRef,
          headRef: cfg.headRef,
          requireConform: true,
          requireLinear: true,
        });
        ctx.assert.assertNoViolations(inspected, 'verifyCommitsConformAndDco');

        const outDir = ctx.mkTempDir('format-patches-');
        const fp = ctx.probes.git_drive.generateFormatPatches(cfg.pipelineRepo, {
          baseRef: cfg.baseRef,
          headRef: cfg.headRef,
          outDir,
          expectedCommits: inspected.data.commits,
        });
        ctx.assert.assertNoViolations(fp, 'generateFormatPatches');
        ctx.assert.assertEqual(fp.patches.length, inspected.data.commits.length, 'Patch count must equal commit count');
        for (let i = 0; i < fp.patches.length; i++) {
          const p = fp.patches[i];
          const prefix = `${String(i + 1).padStart(4, '0')}-`;
          ctx.assert.assert(p.filename.startsWith(prefix), `Patch ${p.filename} must start with ${prefix}`);
          ctx.assert.assertEqual(p.commitSha, inspected.data.commits[i].sha, 'Patch commit SHA must match commit order 1:1');
          ctx.assert.assertMatch(p.sha256, /^[0-9a-f]{64}$/, 'Patch must compute valid SHA-256 digest');
        }
      },
    },

    {
      id: 'pipeline.manifest.schema_dag_contiguous_ranges_and_md_sync',
      tier: 1,
      suite: 'pipeline',
      features: [73],
      edgeCases: [],
      title: 'PR_SERIES_MANIFEST.{json,md} validates schema v1, DAG dependencies, contiguous 1..N ranges, and Markdown sync',
      tags: ['manifest', 'pr-series', 'dag'],
      async run(ctx) {
        const cfg = resolvePipelineConfig(ctx);
        const manifestJsonPath = path.join(cfg.pipelineRepo, 'PR_SERIES_MANIFEST.json');
        const manifestMdPath = path.join(cfg.pipelineRepo, 'PR_SERIES_MANIFEST.md');
        ctx.assert.assertFileExists(manifestJsonPath, 'PR_SERIES_MANIFEST.json');
        ctx.assert.assertFileExists(manifestMdPath, 'PR_SERIES_MANIFEST.md');

        const verified = ctx.probes.git_drive.verifyPrSeriesManifest({
          repoPath: cfg.pipelineRepo,
          baseRef: cfg.baseRef,
          headRef: cfg.headRef,
          manifestJsonPath,
          manifestMdPath,
          expectedDriveRootId: cfg.driveRootId,
          requireFeature30Triage: true,
        });
        ctx.assert.assertNoViolations(verified, 'verifyPrSeriesManifest');
        ctx.assert.assertEqual(verified.data.manifest.schema_version, 1);
        ctx.assert.assert(verified.data.prCount >= 1, 'Manifest must define at least one PR');
      },
    },

    {
      id: 'pipeline.drive.patch_parity_and_sha256_integrity',
      tier: 1,
      suite: 'pipeline',
      features: [72],
      edgeCases: [],
      title: 'Drive patch series maintains 1:1 filename, byte-size, SHA-256 content parity, zero stale patches, and required metadata files',
      tags: ['drive-parity', 'sha256'],
      async run(ctx) {
        const cfg = resolvePipelineConfig(ctx);
        const inspected = ctx.probes.git_drive.verifyCommitsConformAndDco(cfg.pipelineRepo, {
          baseRef: cfg.baseRef,
          headRef: cfg.headRef,
          requireConform: true,
          requireLinear: true,
        });
        ctx.assert.assertNoViolations(inspected, 'verifyCommitsConformAndDco');

        const outDir = ctx.mkTempDir('drive-expected-');
        const fp = ctx.probes.git_drive.generateFormatPatches(cfg.pipelineRepo, {
          baseRef: cfg.baseRef,
          headRef: cfg.headRef,
          outDir,
          expectedCommits: inspected.data.commits,
        });
        ctx.assert.assertNoViolations(fp, 'generateFormatPatches');

        if (cfg.driveMode !== 'live' && !cfg.drivePath) {
          throw new MissingArtifactError('drivePath', 'Missing drivePath for non-live Drive parity check');
        }
        const parity = ctx.probes.git_drive.verifyDriveParity({
          expectedPatches: fp.patches,
          mode: cfg.driveMode,
          drivePath: cfg.drivePath,
          driveRepoName: cfg.driveRepoName,
          driveRootId: cfg.driveRootId,
          branchName: cfg.branchName,
          branchFolderId: cfg.branchFolderId,
          requiredMetaFiles: ['README.md', 'PR_SERIES_MANIFEST.md', 'PR_SERIES_MANIFEST.json'],
          verifySha256: cfg.driveMode === 'local-dir',
        });
        ctx.assert.assertNoViolations(parity, 'verifyDriveParity');
        ctx.assert.assertEqual(parity.data.drivePatchCount, fp.patches.length, 'Drive patch count must match local format-patch count');
      },
    },

    // =========================================================================
    // TIER 2 (5 tests)
    // =========================================================================
    {
      id: 'pipeline.replay.readonly_git_am_clean_tree_match',
      tier: 2,
      suite: 'pipeline',
      features: [72],
      edgeCases: [],
      title: '100% read-only git am replay reproduces exact cryptographic HEAD^{tree} including binary WASM patches without modifying repo',
      tags: ['git-am', 'readonly-replay', 'tree-match'],
      async run(ctx) {
        const cfg = resolvePipelineConfig(ctx);
        const inspected = ctx.probes.git_drive.verifyCommitsConformAndDco(cfg.pipelineRepo, {
          baseRef: cfg.baseRef,
          headRef: cfg.headRef,
          requireConform: true,
          requireLinear: true,
        });
        ctx.assert.assertNoViolations(inspected, 'verifyCommitsConformAndDco');

        const headBefore = execFileSync('git', ['-C', cfg.pipelineRepo, 'rev-parse', 'HEAD'], {
          env: buildToolchainEnv(),
          encoding: 'utf8',
        }).trim();
        const statusBefore = execFileSync('git', ['-C', cfg.pipelineRepo, 'status', '--porcelain'], {
          env: buildToolchainEnv(),
          encoding: 'utf8',
        });

        const outDir = ctx.mkTempDir('replay-patches-');
        const fp = ctx.probes.git_drive.generateFormatPatches(cfg.pipelineRepo, {
          baseRef: cfg.baseRef,
          headRef: cfg.headRef,
          outDir,
          expectedCommits: inspected.data.commits,
        });
        ctx.assert.assertNoViolations(fp, 'generateFormatPatches');

        const replay = ctx.probes.git_drive.verifyReadOnlyGitAmReplay({
          repoPath: cfg.pipelineRepo,
          baseRef: cfg.baseRef,
          headRef: cfg.headRef,
          patchPaths: fp.patches.map((p) => p.fullPath),
          expectedTreeSha: inspected.data.headTreeSha,
        });
        ctx.assert.assertNoViolations(replay, 'verifyReadOnlyGitAmReplay');
        ctx.assert.assertEqual(replay.data.treeMatches, true, 'Replayed git am tree SHA must match HEAD^{tree} byte-for-byte');
        ctx.assert.assertEqual(replay.data.appliedCount, fp.patches.length);

        // Prove zero mutations to target repository
        const headAfter = execFileSync('git', ['-C', cfg.pipelineRepo, 'rev-parse', 'HEAD'], {
          env: buildToolchainEnv(),
          encoding: 'utf8',
        }).trim();
        const statusAfter = execFileSync('git', ['-C', cfg.pipelineRepo, 'status', '--porcelain'], {
          env: buildToolchainEnv(),
          encoding: 'utf8',
        });
        ctx.assert.assertEqual(headAfter, headBefore, 'Read-only replay must not alter HEAD');
        ctx.assert.assertEqual(statusAfter, statusBefore, 'Read-only replay must not alter working tree status');
      },
    },

    {
      id: 'pipeline.triage.feature_30_bedside_and_away_out_of_scope',
      tier: 2,
      suite: 'pipeline',
      features: [30, 73],
      edgeCases: [],
      title: 'Feature #30 (Bedside & Away / #11967) is explicitly triaged out-of-scope in both PR_SERIES_MANIFEST.json and .md',
      tags: ['feature-30', 'bedside-and-away', 'triage'],
      async run(ctx) {
        const cfg = resolvePipelineConfig(ctx);
        const manifestJsonPath = path.join(cfg.pipelineRepo, 'PR_SERIES_MANIFEST.json');
        const manifestMdPath = path.join(cfg.pipelineRepo, 'PR_SERIES_MANIFEST.md');
        ctx.assert.assertFileExists(manifestJsonPath, 'PR_SERIES_MANIFEST.json');
        ctx.assert.assertFileExists(manifestMdPath, 'PR_SERIES_MANIFEST.md');

        const verified = ctx.probes.git_drive.verifyPrSeriesManifest({
          repoPath: cfg.pipelineRepo,
          baseRef: cfg.baseRef,
          headRef: cfg.headRef,
          manifestJsonPath,
          manifestMdPath,
          requireFeature30Triage: true,
        });
        ctx.assert.assertNoViolations(verified, 'verifyPrSeriesManifest(requireFeature30Triage)');

        const triage = verified.data.manifest.out_of_scope_triage;
        ctx.assert.assert(Array.isArray(triage) && triage.length >= 1, 'out_of_scope_triage must be non-empty');
        const entry = triage.find((t) => t.feature_id === 30 && Array.isArray(t.issues) && t.issues.includes(11967));
        ctx.assert.assert(Boolean(entry), 'Must include explicit feature_id === 30 / issue #11967 triage entry');
        ctx.assert.assertMatch(entry.title, /bedside\s*(&|and)\s*away/i, 'Triage entry title must name Bedside & Away');
        ctx.assert.assertIncludes(['out_of_scope', 'external_blocked', 'separate_repo'], entry.disposition);
        ctx.assert.assert(String(entry.reason || '').trim().length >= 15, 'Triage reason must be substantive (>=15 chars)');

        const md = fs.readFileSync(manifestMdPath, 'utf8');
        ctx.assert.assertIncludes(md, '#11967', 'PR_SERIES_MANIFEST.md must reference #11967');
        ctx.assert.assertMatch(md, /bedside\s*(&|and)\s*away/i, 'PR_SERIES_MANIFEST.md must document Bedside & Away');
      },
    },

    {
      id: 'pipeline.fleet.repo_linear_history_and_dco_without_conform',
      tier: 2,
      suite: 'pipeline',
      features: [71],
      edgeCases: [],
      title: 'Fleet repository obeys linear history, conventional commits, and DCO 1.1 under fallback policy (no .conform.yaml)',
      tags: ['fleet', 'dco', 'linear-history'],
      async run(ctx) {
        const cfg = resolvePipelineConfig(ctx);
        if (!cfg.fleetRepo) {
          throw new MissingArtifactError('fleetRepo', 'Missing fleet repository path');
        }
        ctx.assert.assertDirExists(cfg.fleetRepo, 'fleet repository');

        const policyRes = ctx.probes.git_drive.loadConformPolicy(cfg.fleetRepo, { required: false });
        ctx.assert.assertNoViolations(policyRes, 'loadConformPolicy(fleet, required=false)');

        const inspected = ctx.probes.git_drive.verifyCommitsConformAndDco(cfg.fleetRepo, {
          baseRef: cfg.fleetBaseRef,
          headRef: cfg.fleetHeadRef,
          conformPolicy: policyRes.policy,
          requireConform: false,
          requireLinear: true,
          minCommits: 1,
        });
        ctx.assert.assertNoViolations(inspected, 'verifyCommitsConformAndDco(fleet)');
        ctx.assert.assert(inspected.data.commits.length >= 1, 'Fleet branch must contain >= 1 commit above baseRef');
      },
    },

    {
      id: 'pipeline.drive.mock_json_listing_parity_and_readonly_contract',
      tier: 2,
      suite: 'pipeline',
      features: [72],
      edgeCases: [],
      title: 'Drive listing JSON / readonly fetch matches expected numbered patch filenames, sizes, and metadata without mutation',
      tags: ['drive-listing', 'mock-json', 'readonly'],
      async run(ctx) {
        const cfg = resolvePipelineConfig(ctx);
        const inspected = ctx.probes.git_drive.verifyCommitsConformAndDco(cfg.pipelineRepo, {
          baseRef: cfg.baseRef,
          headRef: cfg.headRef,
          requireConform: true,
          requireLinear: true,
        });
        ctx.assert.assertNoViolations(inspected, 'verifyCommitsConformAndDco');

        const outDir = ctx.mkTempDir('listing-patches-');
        const fp = ctx.probes.git_drive.generateFormatPatches(cfg.pipelineRepo, {
          baseRef: cfg.baseRef,
          headRef: cfg.headRef,
          outDir,
          expectedCommits: inspected.data.commits,
        });
        ctx.assert.assertNoViolations(fp, 'generateFormatPatches');

        const listingMode = cfg.driveListingJson ? 'mock-json' : cfg.driveMode;
        const listingPath = cfg.driveListingJson ?? cfg.drivePath;
        if (listingMode !== 'live' && !listingPath) {
          throw new MissingArtifactError('driveListing', 'Missing Drive listing JSON or Drive mirror path');
        }
        if (listingMode === 'mock-json') {
          ctx.assert.assertFileExists(listingPath, 'drive listing json');
        }

        const fetched = ctx.probes.git_drive.fetchDriveEntries({
          mode: listingMode,
          drivePath: listingPath,
          mockListingPath: listingMode === 'mock-json' ? listingPath : null,
          driveRepoName: cfg.driveRepoName,
          driveRootId: cfg.driveRootId,
          branchName: cfg.branchName,
          branchFolderId: cfg.branchFolderId,
        });
        ctx.assert.assertNoViolations(fetched, 'fetchDriveEntries');
        ctx.assert.assert(fetched.data.entries.length >= fp.patches.length + 3, 'Drive listing must include all patches + 3 meta files');

        const parity = ctx.probes.git_drive.verifyDriveParity({
          expectedPatches: fp.patches,
          driveEntries: fetched.data.entries,
          requiredMetaFiles: ['README.md', 'PR_SERIES_MANIFEST.md', 'PR_SERIES_MANIFEST.json'],
        });
        ctx.assert.assertNoViolations(parity, 'verifyDriveParity(listing)');
      },
    },

    {
      id: 'pipeline.manifest.drive_mirror_manifest_sync_and_apply_instructions',
      tier: 2,
      suite: 'pipeline',
      features: [72, 73],
      edgeCases: [],
      title: 'Repo and Drive mirror manifests stay byte-identical (or size-verified in live/mock-json) with valid git am apply_commands, issue links, and Drive root ID',
      tags: ['manifest-sync', 'drive-mirror', 'apply-instructions'],
      async run(ctx) {
        const cfg = resolvePipelineConfig(ctx);
        const repoJsonPath = path.join(cfg.pipelineRepo, 'PR_SERIES_MANIFEST.json');
        const repoMdPath = path.join(cfg.pipelineRepo, 'PR_SERIES_MANIFEST.md');
        ctx.assert.assertFileExists(repoJsonPath, 'repo PR_SERIES_MANIFEST.json');
        ctx.assert.assertFileExists(repoMdPath, 'repo PR_SERIES_MANIFEST.md');

        const verified = ctx.probes.git_drive.verifyPrSeriesManifest({
          repoPath: cfg.pipelineRepo,
          baseRef: cfg.baseRef,
          headRef: cfg.headRef,
          manifestJsonPath: repoJsonPath,
          manifestMdPath: repoMdPath,
          expectedDriveRootId: cfg.driveRootId,
          requireFeature30Triage: true,
        });
        ctx.assert.assertNoViolations(verified, 'verifyPrSeriesManifest');

        const manifest = verified.data.manifest;
        ctx.assert.assertEqual(manifest.drive_root_id, cfg.driveRootId, 'drive_root_id must match canonical antigravity-patches root');
        ctx.assert.assertIncludes(manifest.apply_instructions, 'git am', 'Top-level apply_instructions must include git am');
        for (const pr of manifest.prs) {
          ctx.assert.assert(Array.isArray(pr.apply_commands) && pr.apply_commands.some((c) => c.includes('git am')), `${pr.id} must include git am apply_command`);
          ctx.assert.assert(Array.isArray(pr.verification_commands) && pr.verification_commands.length >= 1, `${pr.id} must include verification_commands`);
          const totalIssues = (pr.issues?.fixes?.length ?? 0) + (pr.issues?.refs?.length ?? 0);
          ctx.assert.assert(totalIssues >= 1, `${pr.id} must link at least one GitHub issue`);
        }

        if (cfg.driveMode === 'local-dir') {
          if (!cfg.drivePath) throw new MissingArtifactError('drivePath', 'Missing local-dir drivePath');
          const driveJsonPath = path.join(cfg.drivePath, 'PR_SERIES_MANIFEST.json');
          const driveMdPath = path.join(cfg.drivePath, 'PR_SERIES_MANIFEST.md');
          ctx.assert.assertFileExists(driveJsonPath, 'drive PR_SERIES_MANIFEST.json');
          ctx.assert.assertFileExists(driveMdPath, 'drive PR_SERIES_MANIFEST.md');
          ctx.assert.assertEqual(
            fs.readFileSync(driveJsonPath, 'utf8'),
            fs.readFileSync(repoJsonPath, 'utf8'),
            'Drive PR_SERIES_MANIFEST.json must match repo copy byte-for-byte',
          );
          ctx.assert.assertEqual(
            fs.readFileSync(driveMdPath, 'utf8'),
            fs.readFileSync(repoMdPath, 'utf8'),
            'Drive PR_SERIES_MANIFEST.md must match repo copy byte-for-byte',
          );
        } else {
          const listingPath = cfg.driveListingJson ?? cfg.drivePath;
          const fetched = ctx.probes.git_drive.fetchDriveEntries({
            mode: cfg.driveMode,
            drivePath: listingPath,
            mockListingPath: cfg.driveMode === 'mock-json' ? listingPath : null,
            driveRepoName: cfg.driveRepoName,
            driveRootId: cfg.driveRootId,
            branchName: cfg.branchName,
            branchFolderId: cfg.branchFolderId,
          });
          ctx.assert.assertNoViolations(fetched, 'fetchDriveEntries(manifest sync)');
          const byName = new Map(fetched.data.entries.map((e) => [e.name, e]));
          for (const [name, localPath] of [
            ['PR_SERIES_MANIFEST.json', repoJsonPath],
            ['PR_SERIES_MANIFEST.md', repoMdPath],
          ]) {
            const entry = byName.get(name);
            ctx.assert.assert(Boolean(entry), `Drive listing must include ${name}`);
            if (entry.size !== undefined && entry.size !== null) {
              const localBytes = fs.statSync(localPath).size;
              ctx.assert.assertEqual(
                Number(entry.size),
                localBytes,
                `Drive ${name} byte size (${entry.size}) must match local repo copy (${localBytes})`,
              );
            }
          }
        }
      },
    },
  ];
}
