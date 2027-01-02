// Plain-words descriptions for fleet/host/pool/agent tools, shown on
// the consent page (#36387 follow-up: consent must match tools, and a
// tick box with no description is not informed consent).
//
// Mirror of the descriptions fleet-hosted serves in tools/list
// (pkgs/fleet/hosted-worker/src/mcp-tools.ts +
// extended-mcp-tools.ts), kept honest by test/fleet-parity.test.ts:
// if a hosted description changes, that test fails until this mirror
// is updated. Template interpolations in hosted sources are shown
// as "…" here.

export const FLEET_TOOL_DESCRIPTIONS: Readonly<Record<string, string>> = {
  "fleet.enrollment.status":
    "Report agent identity, granted scopes/repos, GitHub rate-limit budget, git replica freshness, and read-only mirror mode.",
  "fleet.replica.repos": "List published read-only replica repositories and freshness status from git.security.cab.",
  "fleet.repo.branches.list":
    "List repository branches (paginated, ETag-cached, read-only mirror fallback on GitHub outage).",
  "fleet.repo.pulls.list": "List pull requests (paginated, ETag-cached, read-only mirror fallback on GitHub outage).",
  "fleet.repo.pulls.get":
    "Get full pull request details including head/base SHA, draft, merged, mergeable, and labels.",
  "fleet.repo.pulls.diff":
    "Get bounded pull request diff summary (changed files list, additions, deletions, file count).",
  "fleet.repo.pulls.comments.list":
    "List pull request review comments (paginated, read-only mirror fallback on GitHub outage).",
  "fleet.repo.pulls.reviews.list": "List pull request reviews (paginated, read-only mirror fallback on GitHub outage).",
  "fleet.repo.checks.list":
    "List check runs and combined commit statuses for a commit ref/SHA (supports source=auto|github|mirror when pull_number is given).",
  "fleet.repo.issues.get":
    "Get the current GitHub issue by repository and number, including its body, state, and labels.",
  "fleet.repo.issues.list": "List repository issues (paginated, ETag-cached).",
  "fleet.repo.issues.comments.list": "List comments on an issue or pull request (paginated, ETag-cached).",
  "fleet.repo.issues.graph": "Get issue parent, sub-issues, blocked-by, and blocking dependency graph.",
  "fleet.repo.commits.list": "List repository commits (paginated, ETag-cached).",
  "fleet.repo.commits.get": "Get commit details including stats and bounded changed files.",
  "fleet.repo.compare": "Compare two commits/refs in a repository.",
  "fleet.repo.file.get": "Read a repository file at an optional ref with bounded byte size.",
  "fleet.repo.tree": "List the Git tree of a repository at a ref.",
  "fleet.repo.metadata": "Fetch repository metadata (default branch, visibility, topics, permissions) from GitHub.",
  "fleet.repo.labels.list": "List labels defined on a repository.",
  "fleet.repo.milestones.list": "List milestones on a repository.",
  "fleet.repo.assignees.list": "List available assignees on a repository.",
  "fleet.repo.releases.list": "List releases for a repository.",
  "fleet.repo.tags.list": "List Git tags for a repository.",
  "fleet.github.search": "Search GitHub issues/PRs or code.",
  "fleet.github.rate_limit":
    "Return full GitHub App pool rate-limit status across core, search, and graphql resources.",
  "fleet.query": "Run a structured metadata query against the Fleet Metadata store.",
  "fleet.sessions.resolve": "Resolve a Fleet session record owned by the authenticated caller.",
  "fleet.sessions.resume":
    "Resume an open hosted Fleet session owned by the authenticated caller (mirrors POST /v1/sessions/resume).",
  "fleet.ingestion.backfill.runs": "List recorded metadata backfill runs (mirrors GET /v1/ingestion/backfill/runs).",
  "fleet.ingestion.divergence":
    "Run a metadata divergence report across configured or requested repositories (mirrors POST /v1/ingestion/divergence).",
  "fleet.repo.branch.create":
    "Create a feature branch from an existing commit SHA through the hosted GitHub App pool (refuses main/master; idempotency_key required).",
  "fleet.repo.file.put":
    "Create or update a file on a feature branch through the hosted GitHub App pool (refuses main/master; idempotency_key required).",
  "fleet.repo.commit.create":
    "Create a multi-file commit (up to 100 files, UTF-8 or base64, executable/symlink modes, optional branch creation and author) via the Git Data API using the hosted GitHub App pool (refuses main/master; idempotency_key required).",
  "fleet.repo.commits.push":
    "Push a chain of 1 to 20 commits atomically to a non-default branch (optionally creating the branch from a base ref/SHA) using the hosted GitHub App pool (refuses main/master; idempotency_key required).",
  "fleet.repo.patch.apply":
    "Apply a unified diff, single `git format-patch` mbox, or multi-patch series onto a non-default branch (tracks file overlays across commits; supports dry_run and create_branch_from; refuses main/master; idempotency_key required).",
  "fleet.repo.git.push":
    "Push a base64-encoded `git bundle` (v2/v3) or raw Git packfile + ref updates via Smart HTTP `git-receive-pack` using the hosted GitHub App pool (max 12 MiB decoded; refuses main/master; idempotency_key required).",
  "fleet.repo.branch.delete":
    "Delete a feature branch through the hosted GitHub App pool (refuses main/master; idempotency_key required).",
  "fleet.pr.create": "Create a pull request through the hosted GitHub App rotation (idempotency_key required).",
  "fleet.pr.update": "Update a pull request title, body, or open/closed state (idempotency_key required).",
  "fleet.pr.comment": "Post a comment on a pull request (idempotency_key required).",
  "fleet.pr.review": "Submit a pull request review guarded by expected_head_sha (idempotency_key required).",
  "fleet.pr.merge":
    "Merge a pull request with expected_head_sha guard, refusing protected labels (\u2026), with post-write readback. idempotency_key required.",
  "fleet.issue.create": "Create a GitHub issue through the hosted credential pool (idempotency_key required).",
  "fleet.issue.update": "Update a GitHub issue with optional expected_state guard (idempotency_key required).",
  "fleet.issue.comment": "Post a comment on a GitHub issue (idempotency_key required).",
  "fleet.issue.labels.update":
    "Add or remove labels on a GitHub issue/PR (refuses removing protected labels \u2026 without fleet:github:admin; idempotency_key required).",
  "fleet.issue.assignees.set": "Set assignees on a GitHub issue/PR (idempotency_key required).",
  "fleet.repo.milestones.create":
    "Create a repository milestone (requires fleet:github:admin; idempotency_key required).",
  "fleet.queue.enqueue": "Enqueue a repo-task/v1 packet into the durable Fleet D1 queue (idempotency_key required).",
  "fleet.queue.claim":
    "Claim a task from the durable Fleet D1 queue for an authorized repository (idempotency_key required).",
  "fleet.queue.status": "Get queue health summary or single task status from the durable Fleet D1 queue.",
  "fleet.queue.readback": "Read back a task by task_id or list tasks in a queue from the durable Fleet D1 queue.",
  "fleet.queue.verb":
    "Execute a Fleet Queue verb against the durable queue store. Safe operational verbs require fleet:queue; admin/repair/cancel/reprioritize verbs require fleet:queue:admin.",
  "fleet.queue.list": "List tasks in the durable Fleet Queue.",
  "fleet.queue.show": "Show a single Fleet Queue task by task_id.",
  "fleet.queue.health": "Return Fleet Queue health metrics.",
  "fleet.queue.timeline": "Read the event timeline for a Fleet Queue task.",
  "fleet.queue.meta": "Read Fleet Queue metadata keys (read-only).",
  "fleet.queue.staleness": "Compute Fleet Queue staleness report.",
  "fleet.queue.needs_user": "List Fleet Queue items needing user action.",
  "fleet.queue.signal_count": "Return signal counts from the Fleet Queue.",
  "fleet.queue.lane_share_rows": "Return lane share rows from the Fleet Queue.",
  "fleet.queue.outbox.list": "List creation_outbox entries from the Fleet Queue (read-only).",
  "fleet.queue.outbox.metrics": "Return creation_outbox metrics from the Fleet Queue (read-only).",
  "fleet.queue.note.list": "List notes attached to a Fleet Queue task.",
  "fleet.queue.note.add": "Add a note to a Fleet Queue task (idempotency_key required).",
  "fleet.queue.link.list": "List links attached to a Fleet Queue task.",
  "fleet.queue.link.add": "Add a link to a Fleet Queue task (idempotency_key required).",
  "fleet.queue.stack.list": "List merge-intent stack entries in the Fleet Queue.",
  "fleet.queue.heartbeat": "Extend a leased Fleet Queue task heartbeat (idempotency_key required).",
  "fleet.queue.checkpoint": "Write a checkpoint on a leased Fleet Queue task (idempotency_key required).",
  "fleet.queue.park": "Park a Fleet Queue task (idempotency_key required).",
  "fleet.queue.release": "Release a leased Fleet Queue task (idempotency_key required).",
  "fleet.queue.wake": "Wake a parked Fleet Queue task (idempotency_key required).",
  "fleet.queue.block": "Mark a Fleet Queue task blocked (idempotency_key required).",
  "fleet.queue.unblock": "Unblock a Fleet Queue task (idempotency_key required).",
  "fleet.queue.fail": "Mark a Fleet Queue task failed (idempotency_key required).",
  "fleet.queue.complete": "Mark a Fleet Queue task complete (idempotency_key required).",
  "fleet.sessions.open":
    "Open a hosted Fleet session record owned by the authenticated caller (mirrors POST /v1/sessions).",
  "fleet.sessions.close":
    "Close an open hosted Fleet session owned by the authenticated caller (mirrors POST /v1/sessions/close).",
  "fleet.queue.cancel": "Cancel a Fleet Queue task (requires fleet:queue:admin; idempotency_key required).",
  "fleet.queue.revive":
    "Revive a failed/cancelled Fleet Queue task (requires fleet:queue:admin; idempotency_key required).",
  "fleet.queue.reprioritize":
    "Change a Fleet Queue task priority (requires fleet:queue:admin; idempotency_key required).",
  "fleet.queue.repair": "Run Fleet Queue repair verb (requires fleet:queue:admin; idempotency_key required).",
  "fleet.queue.lane":
    "Inspect or update Fleet Queue lane state (requires fleet:queue:admin; idempotency_key required).",
  "fleet.sync.queue_github":
    "Run a hosted Fleet queue-github flow sync (requires fleet:queue:admin; idempotency_key required).",
  "fleet.sync.project": "Run a hosted Fleet project-reconcile sync (mirrors POST /v1/sync/project).",
  "fleet.ingestion.sweep":
    "Run an ingestion sweep across configured or requested repositories (mirrors POST /v1/ingestion/sweep).",
  "fleet.ingestion.backfill":
    "Run a metadata backfill across configured or requested repositories (mirrors POST /v1/ingestion/backfill).",
  "fleet.secrets.list":
    "List stored secret names and count from the Fleet Secrets Door (metadata only; never returns values).",
  "fleet.secrets.exists":
    "Check whether a named secret exists in the Fleet Secrets Door (metadata only; never returns values).",
  "fleet.secrets.sync_status":
    "Inspect Fleet Secrets Door configuration and stored secret metadata (names/count only; never returns values).",
  "fleet.secrets.sync":
    "Write or rotate named secrets in the Fleet Secrets Door (write-only; returns written names only, never echoes values).",
  "fleet.oidc.grants.list": "List all static and dynamic GitHub Actions OIDC grants managed by the Fleet Secrets Door.",
  "fleet.oidc.grants.upsert":
    "Create or update a dynamic GitHub Actions OIDC grant (supports org wildcards owner/*, repo, workflow, ref, events, mode read/write/mcp, secret names, scopes, and mapped MCP tools).",
  "fleet.oidc.grants.delete": "Delete a dynamic GitHub Actions OIDC grant by id.",
  "fleet.workflow.dispatch":
    "Dispatch any repository GitHub Actions workflow by filename through the hosted GitHub App pool (idempotency_key required).",
  "fleet.test.dispatch":
    "Dispatch a typed test profile (\u2026) or allowlisted workflow (\u2026). Returns real run_id/job_ids/head_sha or run_pending=true. idempotency_key required.",
  "fleet.test.status": "Fetch workflow run status, conclusion, head SHA, branch, and timestamps.",
  "fleet.test.logs": "Fetch a bounded, secret-redacted summary of workflow run logs/jobs.",
  "fleet.test.artifacts.list": "List workflow run CI artifact metadata (no download tokens or raw URLs).",
  "fleet.actions.workflows.list": "List GitHub Actions workflows in a repository.",
  "fleet.actions.runs.list": "List GitHub Actions workflow runs in a repository.",
  "fleet.actions.runs.rerun": "Rerun a GitHub Actions workflow run (idempotency_key required).",
  "fleet.actions.runs.cancel": "Cancel a GitHub Actions workflow run (idempotency_key required).",
  "fleet.decisions.sets.list": "List decision sets from the Fleet Decisions Door.",
  "fleet.decisions.sets.get": "Get a single decision set by set_id from the Fleet Decisions Door.",
  "fleet.decisions.sets.create":
    "Create or refresh a decision set via the Fleet Decisions Door (mirrors POST /v1/decisions/sets).",
  "fleet.decisions.sets.retire": "Retire a decision set by set_id (mirrors POST /v1/decisions/sets/:setId/retire).",
  "fleet.decisions.import":
    "Import a decision set record or chunked part via the Fleet Decisions Door (mirrors POST /v1/decisions/import).",
  "fleet.decisions.draft.get": "Fetch a decision set draft by set_id (mirrors GET /v1/decisions/sets/:setId/draft).",
  "fleet.decisions.draft.put": "Save a decision set draft by set_id (mirrors PUT /v1/decisions/sets/:setId/draft).",
  "fleet.decisions.drafts.list": "List decision drafts from the Fleet Decisions Door.",
  "fleet.decisions.feed": "List decision events feed from the Fleet Decisions Door.",
  "fleet.feed.get": "Fetch the latest hosted Fleet feed snapshot.",
  "fleet.feed.health": "Check hosted Fleet feed health and freshness.",
  "fleet.feed.publish": "Publish a hosted Fleet feed snapshot (mirrors POST /v1/feed).",
  "fleet.feed.ainventory_sources": "List Google Drive workbook sources indexed in fleet-config D1.",
  "fleet.bridge.agents": "List registered agents from the Fleet message bridge.",
  "fleet.bridge.messages": "Read messages from the Fleet message bridge log.",
  "fleet.bridge.send": "Send a message via the Fleet message bridge (idempotency_key required).",
  "fleet.kv.pipeline": "Execute a scoped Hrana pipeline request against the Fleet KV primary store.",
  "fleet.kv.memberships": "Append a KV tenancy membership mutation (mirrors POST /v1/kv/memberships).",
  "fleet.kv.namespace_owners": "Append a KV namespace ownership mutation (mirrors POST /v1/kv/namespace-owners).",
  "host.list": "List all registered hosts, purposes, capabilities, transports, and warnings.",
  "host.get": "Get one host record and its latest telemetry snapshot.",
  "host.create": "Register a new host or check in a container host with deduplication.",
  "host.checkin": "Check in a host (supports shared client IDs, unique container IDs, and auto-pool enrollment).",
  "host.update": "Update host enabled state, status, purposes, capabilities, or tags.",
  "host.purpose.set": "Enable or disable a single purpose on a host.",
  "host.capability.set": "Configure a single capability on a host (enabled, poolable, expected).",
  "host.transport.set": "Replace host transports[] or upsert/remove a single transport entry on a host.",
  "host.delete": "Remove a host from the registry and all pools.",
  "host.selftest": "Run an independent capability self-test against a host over its configured transport.",
  "host.configure":
    "Push remote configuration or repair command to a host via Cloudflare Tunnel, Tailscale relay, SSH relay, or Desktop Commander.",
  "host.telemetry.get": "Get the latest telemetry snapshot for a host (from external telemetry DB, never D1/R2).",
  "host.telemetry.history": "Get recent telemetry samples for a host.",
  "host.telemetry.ingest": "Ingest a host telemetry snapshot into the configured external telemetry store.",
  "host.exec": "Execute a command on a direct host or pool with sticky session affinity and watch checks.",
  "host.commander.call": "Invoke any Desktop Commander MCP tool on a host or pool with sticky session affinity.",
  "host.commander.exec": "Run a process via Desktop Commander start_process on a host or pool.",
  "host.commander.read_file": "Read a file via Desktop Commander read_file on a host or pool.",
  "host.commander.write_file": "Write a file via Desktop Commander write_file on a host or pool.",
  "host.commander.list_dir": "List directory entries via Desktop Commander list_directory on a host or pool.",
  "host.commander.process_list": "List running processes via Desktop Commander list_processes on a host or pool.",
  "host.commander.process_kill": "Terminate a process by PID via Desktop Commander kill_process on a host or pool.",
  "ai.rerank": "Rerank documents against a query through the AI router pool (free tier first, cost recorded).",
  "ai.embed": "Embed text through the AI router. Default space matches stored Atlas vectors; other spaces are shadow/migration only.",
  "ai.decision": "Ask typed decision questions about a state through the AI router pool (Clef/OpenCode/Groq/Jev/OpenAI/Anthropic; Gemini disabled).",
  "ai.batch_submit": "Submit a batch of rerank/embed/decision items to the AI router; retrieve results later by job id.",
  "ai.batch_retrieve": "Retrieve an AI router batch job and its results by job id.",
  "ai.usage": "Show AI router usage today: per-provider spend, calls, cooldowns, free tiers.",
  "ai.pool": "Show the AI router provider pool: enabled, favor ratio, mode, free tiers, caps.",
  "ai.pool_set": "Change AI router pool entries (enabled/favor/mode per provider); changes notify the Live feed. Gemini stays disabled.",
  "ai.providers": "Check every AI provider: keyed, health, free-tier allowance and rollover period.",
  "ai.queries": "List recent recorded AI router queries with provider, cost, and redacted parameters.",
  "ai.events": "List recent AI pool events: free-tier rollovers, pool changes, cooldowns.",
  "host.local_mcp.servers":
    "List the local MCP servers configured on a host (for example the laptop's stdio servers). Needs that host awake; hosted tools work while it sleeps.",
  "host.local_mcp.search":
    "Search the tools of a host's local MCP servers by name or description. Needs that host awake.",
  "host.local_mcp.call":
    "Call one tool on a host's local MCP server (server + tool + arguments). Runs on that host, so it must be awake; arguments are checked, never raw shell.",
  "host.session.list": "List sticky host/pool sessions.",
  "host.session.history": "Inspect request and machine history for a sticky session_id.",
  "host.session.close": "Close an active sticky host/pool session.",
  "pool.list": "List all host pools and their members.",
  "pool.get": "Get one host pool by pool_id.",
  "pool.create": "Create a host pool with required, wanted, and excluded capabilities.",
  "pool.update": "Update host pool name, description, enabled state, auto-enroll, session age, or capability filters.",
  "pool.delete": "Delete a host pool by pool_id.",
  "pool.member.add": "Add or update a host member in a pool.",
  "pool.member.remove": "Remove a host member from a pool.",
  "pool.member.drain": "Drain or undrain an existing host member in a pool.",
  "pool.select_preview": "Preview which host a pool would pick next using least-busy round-robin scoring.",
  "agent.models": "List available coding agent models on a host or pool.",
  "agent.run": "Launch a coding agent task on a host or pool, accepting model, prompt, directory, and session_id.",
  "agent.session.list": "List coding agent sessions on a host or pool.",
  "agent.session.get": "Get a coding agent session by ID on a host or pool.",
  "agent.session.messages": "List messages in a coding agent session on a host or pool.",
  "agent.session.prompt": "Send a follow-up prompt to a coding agent session on a host or pool.",
  "agent.session.interrupt": "Interrupt a running coding agent session on a host or pool.",
  "fleet.remote.list": "List fleet remote targets (backed by the multi-host registry).",
  "fleet.remote.show": "Show one fleet remote target by host ID or hostname.",
  "fleet.remote.stats": "Show summary stats across all registered fleet remotes.",
  "fleet.remote.add": "Register or update a fleet remote host target.",
  "fleet.remote.remove": "Remove a fleet remote host target by host ID or hostname.",
  "fleet.orgs.list":
    "List GitHub organizations visible to the configured Fleet GitHub App pool (with D1 cache fallback).",
  "fleet.orgs.sync": "Query live GitHub App installations and personal orgs, refreshing the D1 orgs cache.",
  "fleet.deploy.registry": "Return known Cloudflare Worker deployable units and health endpoints.",
  "fleet.deploy.plan": "Compute affected deployable units from a list of changed file paths.",
  "fleet.cert.algorithms": "List supported PKI/WebCrypto signature and key algorithms.",
  "fleet.cert.profile": "Describe the fleet PKI certificate profile for a named role.",
  "fleet.cert.inventory":
    "List configured verify key IDs, SHA-256 fingerprints, signing key IDs, and host cert reference names (never secret values).",
  "fleet.cert.explain":
    "Parse and inspect a PEM block, v1.ed25519 stamp_sig, base64url Ed25519 public key, or configured key_id.",
  "fleet.cert.verify": "Verify a stamp provenance object or raw Ed25519 signature via WebCrypto.",
  "fleet.cert.doctor": "Run PKI configuration and live WebCrypto Ed25519 sign/verify health checks.",
  "fleet.agent.kinds": "List supported fleet agent enrollment kinds.",
  "fleet.agent.doctor":
    "Check hosted fleet control-plane health (hosts, pools, telemetry backend, queue, bridge, shortlist).",
  "fleet.agent.next":
    "Resolve the next piece of work down the intake ladder (unread bridge commands -> shortlist -> queued tasks).",
  "fleet.agent.shortlist.list": "List prioritized items on the hosted agent work shortlist.",
  "fleet.agent.shortlist.add": "Add or update an item on the hosted agent work shortlist.",
  "fleet.agent.shortlist.remove": "Remove an item from the hosted agent work shortlist by id.",
  "fleet.dispatch.status": "Check hosted dispatch service status and active host pool readiness.",
  "fleet.dispatch.launch":
    "Launch a GitHub Actions workflow dispatch OR execute a build command on an eligible host/pool.",
  "fleet.dispatch.enqueue": "Enqueue work onto the hosted Fleet Queue via dispatch.",
  "fleet.dispatch_test.status": "Check dispatch-test runner pool readiness.",
  "fleet.dispatch_test.scan":
    "Scan online build hosts, enabled pools, and active GitHub Actions runs for free CI capacity.",
  "fleet.dispatch_test.submit": "Submit a typed dispatch-test CI run via an allowlisted test profile or workflow_id.",
};
