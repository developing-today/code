// Merge-intent pure core (#18276): a faithful port of the native
// broker's merge_intent.rs rules — the ordering, append, restack,
// and state-transition rules for recorded PR stacks — so the
// hosted door's stack verbs (stack-record / stack-list /
// stack-transition / stack-restack) decide exactly what the
// native verbs decide. Nothing here does I/O: the verbs in
// queue.ts read the stack rows through the QueueStore, ask this
// core to plan, and write the planned row back.
//
// When GitHub writes are unavailable, finished work stacks
// locally: each new branch is based on the previous branch's tip
// rather than on main, and the intended merge order is recorded
// in the merge_intents table — so the stack state (branches,
// order, owners) is fully visible from the database alone while
// GitHub is down. A replay pass walks a stack bottom-up: push the
// branch, open the PR, merge it, rebase the next branch onto the
// new main. A conflict surfacing at replay belongs to the
// lane/session that authored the change: the recorded intent
// names that owner, and replay routes the conflict back instead
// of resolving it anonymously.

/** Lifecycle of one merge intent.
 *
 * - `intended`: recorded during the outage; not yet replayed.
 * - `replaying`: the replay pass is working this intent now.
 * - `landed`: pushed, PR opened and merged in recorded order.
 * - `conflicted`: replay hit a conflict; ownership is routed to
 *   the authoring lane and the stack above it waits — replay
 *   never resolves another lane's conflict anonymously.
 * - `abandoned`: the authoring lane withdrew the intent. */
export type IntentState = "intended" | "replaying" | "landed" | "conflicted" | "abandoned";

export function parseIntentState(s: string): IntentState | null {
  switch (s) {
    case "intended":
    case "replaying":
    case "landed":
    case "conflicted":
    case "abandoned":
      return s;
    default:
      return null;
  }
}

/** The only legal moves. A conflicted intent returns to
 *  `replaying` when its owner has resolved the conflict and the
 *  replay pass picks the stack up again; terminal states
 *  (`landed`, `abandoned`) never move. */
export function canTransition(from: IntentState, to: IntentState): boolean {
  switch (`${from}->${to}`) {
    case "intended->replaying":
    case "intended->abandoned":
    case "replaying->landed":
    case "replaying->conflicted":
    case "replaying->abandoned":
    case "conflicted->replaying":
    case "conflicted->abandoned":
      return true;
    default:
      return false;
  }
}

/** One recorded merge intent in core shape: a finished branch,
 *  its place in the stack's merge order, and the lane/session
 *  that authored it. (The stored row — StackRow in
 *  queue-store.ts — adds id, conflict_detail, and timestamps.) */
export interface MergeIntent {
  stack_id: string;
  position: number;
  repo: string;
  branch: string;
  base_branch: string;
  head_sha: string | null;
  /** The recorded head of the base branch's intent at the moment
   *  this branch was stacked (or last restacked) onto it: the
   *  base-tip linkage. Null when the base is main or no head was
   *  recorded for the base. If the base intent's head later moves
   *  (a restack rebuilds it), this intent's linkage goes stale
   *  and the intent stays taint-blocked until it is itself
   *  restacked — refreshing the base alone cannot establish that
   *  an unchanged descendant is clean. */
  base_head_sha: string | null;
  issue_number: number | null;
  pr_number: number | null;
  owner_lane: string;
  owner_worker: string;
  owner_session: string | null;
  state: IntentState;
}

/** The position a new intent takes in `stackId`: one past the
 *  current maximum (0 for an empty stack), so appends preserve
 *  the order work was finished in. */
export function nextPosition(existing: MergeIntent[], stackId: string): number {
  let max: number | null = null;
  for (const i of existing) {
    if (i.stack_id === stackId && (max === null || i.position > max)) max = i.position;
  }
  return max === null ? 0 : max + 1;
}

/** The branch a new stack entry bases on: the current tip of the
 *  stack (the highest-position non-abandoned intent's branch), or
 *  `main` when the stack is empty — each new branch is based on
 *  the previous branch's tip rather than on main. */
export function nextBaseBranch(existing: MergeIntent[], stackId: string): string {
  let tip: MergeIntent | null = null;
  for (const i of existing) {
    if (i.stack_id === stackId && i.state !== "abandoned" && (tip === null || i.position > tip.position)) {
      tip = i;
    }
  }
  return tip === null ? "main" : tip.branch;
}

/** A request to append one finished branch to a stack, as
 *  recorded by the authoring lane during an outage. The broker's
 *  record endpoint builds this from the request body; the append
 *  rules (position, base) are decided here, in the pure core, so
 *  the storage layer cannot drift from the replay semantics. */
export interface AppendRequest {
  stack_id: string;
  repo: string;
  branch: string;
  base_branch: string | null;
  head_sha: string | null;
  issue_number: number | null;
  pr_number: number | null;
  owner_lane: string;
  owner_worker: string;
  owner_session: string | null;
}

/** The fields an append must carry to be recorded: a stack, a
 *  repo, a branch, and the authoring owner (lane + worker) a
 *  later conflict will be routed to. An append without an owner
 *  is rejected — recording it would strand its replay conflict
 *  with nobody to route to. Returns the refusal text, or null
 *  when the append is well-formed. */
export function validateAppend(req: AppendRequest): string | null {
  const fields: Array<[string, string]> = [
    ["stack_id", req.stack_id],
    ["repo", req.repo],
    ["branch", req.branch],
    ["owner_lane", req.owner_lane],
    ["owner_worker", req.owner_worker],
  ];
  for (const [field, value] of fields) {
    if (value.trim() === "") {
      return `merge-intent record requires a non-empty ${field}`;
    }
  }
  if (req.base_branch !== null && req.base_branch.trim() === "") {
    return "merge-intent record requires a non-empty base_branch when one is given";
  }
  return null;
}

/** A stack lives in one repository: an append naming a different
 *  repo than the rows already recorded under its `stack_id` is
 *  rejected — otherwise planAppend would base the new branch on
 *  a tip from another repository. Returns the refusal text, or
 *  null when the append fits the stack. */
export function validateAppendAgainstStack(existing: MergeIntent[], req: AppendRequest): string | null {
  const other = existing.find((i) => i.stack_id === req.stack_id && i.repo !== req.repo);
  if (other !== undefined) {
    return (
      `merge-intent stack ${req.stack_id} already records repo ${other.repo}; ` +
      `refusing append for repo ${req.repo}`
    );
  }
  return null;
}

/** Plan the row an append inserts: position from nextPosition,
 *  base from the request's explicit base or nextBaseBranch (the
 *  current tip, so each new branch stacks on the previous one),
 *  state `intended`. The inferred base is the stack construction
 *  contract — a branch recorded without an explicit base asserts
 *  it was built on the stack tip; a caller whose branch was built
 *  on a different base passes that real base explicitly. */
export function planAppend(existing: MergeIntent[], req: AppendRequest): MergeIntent {
  const baseBranch = req.base_branch ?? nextBaseBranch(existing, req.stack_id);
  // Base-tip linkage: record the base intent's head as of this
  // append, so a later rebuild of the base is detectable from
  // the recorded stack alone.
  const baseIntent = existing.find((i) => i.stack_id === req.stack_id && i.branch === baseBranch);
  return {
    stack_id: req.stack_id,
    position: nextPosition(existing, req.stack_id),
    repo: req.repo,
    branch: req.branch,
    base_branch: baseBranch,
    head_sha: req.head_sha,
    base_head_sha: baseIntent !== undefined ? baseIntent.head_sha : null,
    issue_number: req.issue_number,
    pr_number: req.pr_number,
    owner_lane: req.owner_lane,
    owner_worker: req.owner_worker,
    owner_session: req.owner_session,
    state: "intended",
  };
}

/** A request to re-record one intent's base after its author has
 *  restacked the branch onto a new base. Recording a branch again
 *  is impossible — the append path INSERTs and UNIQUE (repo,
 *  branch) refuses the second row — and the transition verb moves
 *  only lifecycle state, so without this refresh a descendant
 *  restacked off a withdrawn branch stayed blocked by its stale
 *  recorded ancestry forever: abandonedTaintedBranches derives
 *  the taint from the recorded base_branch chain, and nothing
 *  could update it. */
export interface RestackRequest {
  stack_id: string;
  position: number;
  new_base_branch: string;
  /** The restacked branch's new head, when the author recorded
   *  it: a restack rewrites the branch, so the recorded head
   *  moves with the base. Null keeps the recorded head. */
  new_head_sha: string | null;
}

/** Plan the metadata refresh a restack acknowledgement applies:
 *  the intent at `req.position` in `req.stack_id`, with its
 *  recorded base (and head, when given) replaced. The rules keep
 *  the refresh from becoming a laundering path for withdrawn
 *  changes:
 *
 * - terminal intents (`landed`, `abandoned`) are sealed — their
 *   recorded base is history, never refreshed;
 * - the new base is `main`, or the branch of another intent in
 *   the same stack that is neither abandoned nor itself tainted
 *   by an abandoned ancestor (restacking onto a still-tainted
 *   branch would keep the withdrawn commits in the ancestry);
 * - an intent cannot be based on its own branch.
 *
 * Taint is derived from the recorded chain on every walk. This
 * refresh unblocks the restacked intent only: its descendants
 * keep the base-tip linkage they recorded when they were stacked
 * on this branch's OLD head, so they stay blocked until each is
 * itself restacked onto the new tip. The refresh also re-records
 * this intent's own linkage to its new base's current head.
 *
 * Throws an Error carrying the native refusal text. */
export function planRestack(intents: MergeIntent[], req: RestackRequest): MergeIntent {
  if (req.new_base_branch.trim() === "") {
    throw new Error("merge-intent restack requires a non-empty new base_branch");
  }
  if (req.new_head_sha !== null && req.new_head_sha.trim() === "") {
    throw new Error("merge-intent restack requires a non-empty head_sha when one is given");
  }
  const intent = intents.find((i) => i.stack_id === req.stack_id && i.position === req.position);
  if (intent === undefined) {
    throw new Error(`merge-intent restack: no intent at stack ${req.stack_id} position ${req.position}`);
  }
  if (intent.state === "landed" || intent.state === "abandoned") {
    throw new Error(
      `merge-intent restack: intent at stack ${req.stack_id} position ${req.position} is ${intent.state} (terminal); ` +
        "its recorded base is sealed",
    );
  }
  if (req.new_base_branch === intent.branch) {
    throw new Error("merge-intent restack: an intent cannot be based on its own branch");
  }
  if (req.new_base_branch !== "main") {
    const base = intents.find((i) => i.stack_id === req.stack_id && i.branch === req.new_base_branch);
    if (base === undefined) {
      throw new Error(
        `merge-intent restack: new base ${JSON.stringify(req.new_base_branch)} is not "main" and no intent in ` +
          `stack ${req.stack_id} records it`,
      );
    }
    if (base.position > intent.position) {
      throw new Error(
        `merge-intent restack: new base ${JSON.stringify(req.new_base_branch)} is recorded ABOVE the intent at ` +
          `stack ${req.stack_id} position ${req.position} (base at position ${base.position}); restacking onto a ` +
          "descendant would cycle the stack -- restack onto main or a branch recorded below it",
      );
    }
    const tainted = abandonedTaintedBranches(intents, req.stack_id);
    if (base.state === "abandoned" || tainted.has(base.branch)) {
      throw new Error(
        `merge-intent restack: new base ${JSON.stringify(req.new_base_branch)} still carries an abandoned ` +
          "intent's changes; restack onto a live base or main",
      );
    }
  }
  const updated: MergeIntent = { ...intent, base_branch: req.new_base_branch };
  if (req.new_head_sha !== null) {
    updated.head_sha = req.new_head_sha;
  }
  if (req.new_base_branch === "main") {
    updated.base_head_sha = null;
  } else {
    const base = intents.find((i) => i.stack_id === req.stack_id && i.branch === req.new_base_branch);
    updated.base_head_sha = base !== undefined ? base.head_sha : null;
  }
  return updated;
}

/** Branches in `stackId` that still carry an abandoned intent's
 *  changes: the abandoned intents' own branches, plus —
 *  transitively — every branch stacked on one of them (its
 *  base_branch names a tainted branch). An abandoned intent is
 *  its author withdrawing the change; a descendant replayed
 *  without restacking would merge the withdrawn commits along
 *  with its own, so both walks stop before the first tainted
 *  intent: replay refuses descendants that still contain
 *  abandoned changes until their author restacks them off the
 *  withdrawn branch.
 *
 * A restack acknowledgement for one intent does NOT clear its
 * descendants: rebuilding branch B on main says nothing about
 * branch C stacked on B's old tip — C's history still contains
 * the original commits. So when the stack holds an abandoned
 * intent, an intent whose recorded base-tip linkage
 * (base_head_sha) no longer matches its base intent's current
 * head is tainted as well, until that intent is itself restacked
 * (which re-records its linkage). Stacks with no abandoned
 * intent are unaffected: a stale linkage there has no withdrawn
 * changes to launder. */
export function abandonedTaintedBranches(intents: MergeIntent[], stackId: string): Set<string> {
  const tainted = new Set<string>();
  for (const i of intents) {
    if (i.stack_id === stackId && i.state === "abandoned") tainted.add(i.branch);
  }
  const hasAbandoned = tainted.size > 0;
  for (;;) {
    let grew = false;
    for (const i of intents) {
      if (i.stack_id !== stackId || tainted.has(i.branch)) continue;
      if (tainted.has(i.base_branch)) {
        tainted.add(i.branch);
        grew = true;
        continue;
      }
      // Stale base-tip linkage: this intent was stacked on a tip
      // of its base that the base no longer records — the base
      // was rebuilt (restacked) and this intent was not. Its
      // ancestry is unverified against the new base.
      if (hasAbandoned) {
        const base = intents.find((b) => b.stack_id === stackId && b.branch === i.base_branch);
        if (base !== undefined && i.base_head_sha !== base.head_sha) {
          tainted.add(i.branch);
          grew = true;
        }
      }
    }
    if (!grew) break;
  }
  return tainted;
}

/** The replay walk for one stack: the `intended` intents in
 *  recorded order, bottom first. Finished entries — `landed`
 *  (already merged by an earlier replay pass) and `abandoned`
 *  (withdrawn) — are excluded outright: they are done, and a
 *  landed bottom entry must not stop a resumed walk. The walk
 *  then stops at the first live non-intended entry — a
 *  `conflicted` or `replaying` intent blocks everything stacked
 *  above it — so only the intended prefix is returned. */
export function replayPrefix(intents: MergeIntent[], stackId: string): MergeIntent[] {
  const tainted = abandonedTaintedBranches(intents, stackId);
  const ordered = intents
    .filter((i) => i.stack_id === stackId && i.state !== "abandoned" && i.state !== "landed")
    .sort((a, b) => a.position - b.position);
  const walk: MergeIntent[] = [];
  for (const i of ordered) {
    if (i.state !== "intended" || tainted.has(i.branch)) break;
    walk.push(i);
  }
  return walk;
}
