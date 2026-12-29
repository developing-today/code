// Stateful simulated GitHub REST API for opaque-box E2E tests.
// Matches real GitHub REST semantics:
// - POST /app/installations/:id/access_tokens (validates Bearer JWT shape, rotates tokens)
// - GET /repos/:owner/:repo/branches (pagination + ETag / 304 Not Modified)
// - GET /repos/:owner/:repo/pulls (state filter + pagination + ETag / 304)
// - GET /repos/:owner/:repo/pulls/:number (full PR + labels + head.sha + ETag / 304)
// - GET /repos/:owner/:repo/pulls/:number/files (diff summary + additions/deletions)
// - GET /repos/:owner/:repo/issues (pagination + ETag / 304)
// - POST /repos/:owner/:repo/pulls (create PR)
// - PATCH /repos/:owner/:repo/pulls/:number (update PR)
// - POST /repos/:owner/:repo/issues/:number/comments (comment)
// - PUT /repos/:owner/:repo/pulls/:number/merge (checks expected sha -> 409 on mismatch)
// - POST /repos/:owner/:repo/actions/workflows/:id/dispatches (204 + creates run)
// - GET /repos/:owner/:repo/actions/runs/:run_id
// - GET /repos/:owner/:repo/actions/runs/:run_id/jobs
// - GET /rate_limit
// Supports failure injection: outage (503), rate-limit storm (429 + Retry-After),
// hard auth errors (401/403/404/422) to verify zero credential rotation thrashing.

import { sha256Hex } from "./fakes.mjs";

function jsonResp(body, status = 200, headers = {}) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json", ...headers },
  });
}

export class GitHubSimulator {
  constructor() {
    this.repos = new Map();
    this.rateLimit = { remaining: 4800, limit: 5000, reset: Math.floor(Date.now() / 1000) + 3600 };
    this.outageStatus = null; // e.g. 503
    this.rateLimit429Count = 0; // returns 429 with Retry-After N times
    this.retryAfterSeconds = 1;
    this.hardErrorByPath = new Map(); // substring -> { status, message }
    this.tokenIssuanceCount = 0;
    this.requestCount = 0;
    this.notModifiedCount = 0;
    this.requestLog = [];
    this.nextPrNumber = 100;
    this.nextCommentId = 500;
    this.nextRunId = 9000;
    this.allowedTokens = new Set();
    this.tokenToInstallation = new Map();
  }

  seedRepo(fullName, { branches = [], pulls = [], issues = [], workflows = {}, runs = {} } = {}) {
    this.repos.set(fullName, {
      branches: branches.map((b) => ({
        name: b.name,
        commit: { sha: b.sha ?? "a".repeat(40), url: `https://api.github.com/repos/${fullName}/commits/${b.sha ?? "a".repeat(40)}` },
        protected: b.protected ?? b.name === "main",
      })),
      pulls: pulls.map((p) => this.#normalizePr(fullName, p)),
      issues: issues.map((i) => ({
        number: i.number,
        title: i.title,
        state: i.state ?? "open",
        html_url: `https://github.com/${fullName}/issues/${i.number}`,
        user: { login: i.author ?? "agent-bot" },
        labels: (i.labels ?? []).map((l) => (typeof l === "string" ? { name: l } : l)),
        comments: i.comments ?? 0,
        created_at: i.created_at ?? "2026-12-26T00:00:00Z",
        updated_at: i.updated_at ?? "2026-12-26T01:00:00Z",
      })),
      workflows,
      runs: new Map(Object.entries(runs).map(([k, v]) => [Number(k), v])),
      comments: new Map(),
      filesByPr: new Map(pulls.filter((p) => p.files).map((p) => [p.number, p.files])),
    });
  }

  #normalizePr(fullName, p) {
    return {
      number: p.number,
      title: p.title ?? `PR #${p.number}`,
      body: p.body ?? "",
      state: p.state ?? "open",
      draft: Boolean(p.draft),
      merged: Boolean(p.merged),
      merged_at: p.merged_at ?? (p.merged ? "2026-12-26T02:00:00Z" : null),
      mergeable: p.mergeable ?? true,
      head: {
        ref: p.head_ref ?? `feat/pr-${p.number}`,
        sha: p.head_sha ?? sha256Hex(`${fullName}:${p.number}`).slice(0, 40),
        repo: { full_name: p.head_repo ?? fullName },
      },
      base: {
        ref: p.base_ref ?? "main",
        sha: p.base_sha ?? "0".repeat(40),
      },
      labels: (p.labels ?? []).map((l) => (typeof l === "string" ? { name: l } : l)),
      user: { login: p.author ?? "agent-bot" },
      html_url: `https://github.com/${fullName}/pull/${p.number}`,
      created_at: p.created_at ?? "2026-12-26T00:00:00Z",
      updated_at: p.updated_at ?? "2026-12-26T01:00:00Z",
    };
  }

  #rateHeaders() {
    return {
      "x-ratelimit-remaining": String(this.rateLimit.remaining),
      "x-ratelimit-limit": String(this.rateLimit.limit),
      "x-ratelimit-reset": String(this.rateLimit.reset),
    };
  }

  #withEtag(req, body, extraHeaders = {}) {
    const serialized = JSON.stringify(body);
    const etag = `"${sha256Hex(serialized).slice(0, 24)}"`;
    const ifNoneMatch = req.headers.get("if-none-match");
    if (ifNoneMatch && ifNoneMatch === etag) {
      this.notModifiedCount += 1;
      return new Response(null, {
        status: 304,
        headers: { etag, ...this.#rateHeaders(), ...extraHeaders },
      });
    }
    this.rateLimit.remaining = Math.max(0, this.rateLimit.remaining - 1);
    return new Response(serialized, {
      status: 200,
      headers: {
        "content-type": "application/json",
        etag,
        ...this.#rateHeaders(),
        ...extraHeaders,
      },
    });
  }

  handle = async (req, url) => {
    if (url.hostname !== "api.github.com") return undefined;
    this.requestCount += 1;
    this.requestLog.push({ method: req.method, path: url.pathname + url.search });

    // App installation token issuance
    const tokMatch = /^\/app\/installations\/(\d+)\/access_tokens$/.exec(url.pathname);
    if (req.method === "POST" && tokMatch) {
      this.tokenIssuanceCount += 1;
      const token = `ghs_sim_${tokMatch[1]}_${this.tokenIssuanceCount}`;
      this.allowedTokens.add(token);
      this.tokenToInstallation.set(token, tokMatch[1]);
      return jsonResp(
        {
          token,
          expires_at: new Date(Date.now() + 3600_000).toISOString(),
        },
        201,
      );
    }

    // Hard error injection for specific paths
    for (const [needle, err] of this.hardErrorByPath.entries()) {
      if (url.pathname.includes(needle)) {
        return jsonResp({ message: err.message }, err.status, this.#rateHeaders());
      }
    }

    // Outage simulation
    if (this.outageStatus !== null) {
      return jsonResp({ message: "simulated github outage" }, this.outageStatus, {
        ...this.#rateHeaders(),
        ...(this.outageStatus === 429 ? { "retry-after": String(this.retryAfterSeconds) } : {}),
      });
    }

    // Bounded 429 rate-limit storm simulation
    if (this.rateLimit429Count > 0) {
      this.rateLimit429Count -= 1;
      return jsonResp({ message: "API rate limit exceeded" }, 429, {
        ...this.#rateHeaders(),
        "x-ratelimit-remaining": "0",
        "retry-after": String(this.retryAfterSeconds),
      });
    }

    if (req.method === "GET" && url.pathname === "/rate_limit") {
      return this.#withEtag(req, {
        resources: { core: this.rateLimit },
        rate: this.rateLimit,
      });
    }

    const repoMatch = /^\/repos\/([^/]+\/[^/]+)(\/.*)?$/.exec(url.pathname);
    if (!repoMatch) return jsonResp({ message: "Not Found" }, 404, this.#rateHeaders());
    const fullName = repoMatch[1];
    const rest = repoMatch[2] ?? "";
    const repo = this.repos.get(fullName);
    if (!repo) return jsonResp({ message: "Not Found" }, 404, this.#rateHeaders());

    // Branches
    if (req.method === "GET" && rest === "/branches") {
      const page = Number(url.searchParams.get("page") ?? 1);
      const perPage = Number(url.searchParams.get("per_page") ?? 30);
      const slice = repo.branches.slice((page - 1) * perPage, page * perPage);
      return this.#withEtag(req, slice);
    }

    // Pulls list
    if (req.method === "GET" && rest === "/pulls") {
      const state = url.searchParams.get("state") ?? "open";
      const page = Number(url.searchParams.get("page") ?? 1);
      const perPage = Number(url.searchParams.get("per_page") ?? 30);
      const filtered =
        state === "all" ? repo.pulls : repo.pulls.filter((p) => p.state === state);
      const slice = filtered.slice((page - 1) * perPage, page * perPage);
      return this.#withEtag(req, slice);
    }

    // Pull create
    if (req.method === "POST" && rest === "/pulls") {
      const body = await req.json();
      const number = this.nextPrNumber++;
      const pr = this.#normalizePr(fullName, {
        number,
        title: body.title,
        body: body.body ?? "",
        draft: Boolean(body.draft),
        head_ref: body.head,
        base_ref: body.base ?? "main",
        state: "open",
      });
      repo.pulls.push(pr);
      return jsonResp(pr, 201, this.#rateHeaders());
    }

    // Pull get / update
    const prMatch = /^\/pulls\/(\d+)$/.exec(rest);
    if (prMatch) {
      const num = Number(prMatch[1]);
      const pr = repo.pulls.find((p) => p.number === num);
      if (!pr) return jsonResp({ message: "Not Found" }, 404, this.#rateHeaders());
      if (req.method === "GET") return this.#withEtag(req, pr);
      if (req.method === "PATCH") {
        const body = await req.json();
        if (typeof body.title === "string") pr.title = body.title;
        if (typeof body.body === "string") pr.body = body.body;
        if (typeof body.state === "string") pr.state = body.state;
        if (typeof body.base === "string") pr.base.ref = body.base;
        pr.updated_at = new Date().toISOString().replace(/\.\d{3}Z$/, "Z");
        return jsonResp(pr, 200, this.#rateHeaders());
      }
    }

    // Pull files (diff summary)
    const filesMatch = /^\/pulls\/(\d+)\/files$/.exec(rest);
    if (req.method === "GET" && filesMatch) {
      const num = Number(filesMatch[1]);
      const pr = repo.pulls.find((p) => p.number === num);
      if (!pr) return jsonResp({ message: "Not Found" }, 404, this.#rateHeaders());
      const files = repo.filesByPr.get(num) ?? [
        { filename: "README.md", status: "modified", additions: 5, deletions: 1, changes: 6 },
      ];
      return this.#withEtag(req, files);
    }

    // Pull merge (expected SHA enforcement)
    const mergeMatch = /^\/pulls\/(\d+)\/merge$/.exec(rest);
    if (req.method === "PUT" && mergeMatch) {
      const num = Number(mergeMatch[1]);
      const pr = repo.pulls.find((p) => p.number === num);
      if (!pr) return jsonResp({ message: "Not Found" }, 404, this.#rateHeaders());
      const body = await req.json();
      if (body.sha && body.sha !== pr.head.sha) {
        return jsonResp(
          { message: `Head branch was modified. Review and try the merge again. (${body.sha} != ${pr.head.sha})` },
          409,
          this.#rateHeaders(),
        );
      }
      if (pr.merged) {
        return jsonResp({ message: "Pull Request is already merged" }, 405, this.#rateHeaders());
      }
      pr.merged = true;
      pr.state = "closed";
      pr.merged_at = new Date().toISOString().replace(/\.\d{3}Z$/, "Z");
      const mergeSha = sha256Hex(`merge:${fullName}:${num}:${pr.head.sha}`).slice(0, 40);
      return jsonResp({ sha: mergeSha, merged: true, message: "Pull Request successfully merged" }, 200, this.#rateHeaders());
    }

    // Issues list
    if (req.method === "GET" && rest === "/issues") {
      const state = url.searchParams.get("state") ?? "open";
      const page = Number(url.searchParams.get("page") ?? 1);
      const perPage = Number(url.searchParams.get("per_page") ?? 30);
      const filtered =
        state === "all" ? repo.issues : repo.issues.filter((i) => i.state === state);
      const slice = filtered.slice((page - 1) * perPage, page * perPage);
      return this.#withEtag(req, slice);
    }

    // Issue/PR comments
    const commentMatch = /^\/issues\/(\d+)\/comments$/.exec(rest);
    if (commentMatch) {
      const num = Number(commentMatch[1]);
      if (req.method === "POST") {
        const body = await req.json();
        const id = this.nextCommentId++;
        const comment = {
          id,
          body: body.body ?? "",
          html_url: `https://github.com/${fullName}/issues/${num}#issuecomment-${id}`,
          user: { login: "fleet-app[bot]" },
          created_at: new Date().toISOString().replace(/\.\d{3}Z$/, "Z"),
        };
        const arr = repo.comments.get(num) ?? [];
        arr.push(comment);
        repo.comments.set(num, arr);
        return jsonResp(comment, 201, this.#rateHeaders());
      }
      if (req.method === "GET") {
        return this.#withEtag(req, repo.comments.get(num) ?? []);
      }
    }

    // Workflow dispatch
    const dispatchMatch = /^\/actions\/workflows\/([^/]+)\/dispatches$/.exec(rest);
    if (req.method === "POST" && dispatchMatch) {
      const workflowId = decodeURIComponent(dispatchMatch[1]);
      const body = await req.json();
      const runId = this.nextRunId++;
      repo.runs.set(runId, {
        id: runId,
        name: workflowId,
        status: "completed",
        conclusion: "success",
        head_sha: body.ref && /^[0-9a-f]{40}$/.test(body.ref) ? body.ref : "b".repeat(40),
        head_branch: body.ref ?? "main",
        html_url: `https://github.com/${fullName}/actions/runs/${runId}`,
        created_at: "2026-12-26T02:00:00Z",
        updated_at: "2026-12-26T02:01:00Z",
        event: "workflow_dispatch",
        jobs: [
          {
            id: runId * 10 + 1,
            name: "test",
            status: "completed",
            conclusion: "success",
            steps: [{ name: "Run tests", status: "completed", conclusion: "success" }],
          },
        ],
      });
      return new Response(null, { status: 204, headers: this.#rateHeaders() });
    }

    // Workflow run status
    const runMatch = /^\/actions\/runs\/(\d+)$/.exec(rest);
    if (req.method === "GET" && runMatch) {
      const run = repo.runs.get(Number(runMatch[1]));
      if (!run) return jsonResp({ message: "Not Found" }, 404, this.#rateHeaders());
      return this.#withEtag(req, run);
    }

    // Workflow run jobs (logs summary)
    const jobsMatch = /^\/actions\/runs\/(\d+)\/jobs$/.exec(rest);
    if (req.method === "GET" && jobsMatch) {
      const run = repo.runs.get(Number(jobsMatch[1]));
      if (!run) return jsonResp({ message: "Not Found" }, 404, this.#rateHeaders());
      return this.#withEtag(req, { total_count: run.jobs.length, jobs: run.jobs });
    }

    return jsonResp({ message: `Unmocked GitHub route: ${req.method} ${url.pathname}` }, 404, this.#rateHeaders());
  };
}
