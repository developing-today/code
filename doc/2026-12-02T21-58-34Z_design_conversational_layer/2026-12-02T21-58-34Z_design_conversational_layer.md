# Conversational layer for the PM aggregator

- **Issue:** [#1255](https://github.com/developing-today/code/issues/1255)
- **Parent:** [#1184](https://github.com/developing-today/code/issues/1184)
- **Date:** 2026-12-02
- **Status:** v1 design; implementation slices are linked below.

## Decision summary

The v1 conversation lives on a new `/ask` surface in the PM aggregator dashboard. It answers questions from the aggregator's existing read models and returns citations and freshness for every factual result. Reads are the default. A write is a single structured proposal, shown with its target and effect, and requires the user to confirm it in the UI. Confirmation submits the existing dashboard action shape to `POST /api/actions`; the conversational model never calls a downstream system or executes a tool directly.

The write path inherits the existing identity boundary: the route verifies the IdP owner/orchestrator role and derives the persisted author from Cloudflare Access. If the route accepts an outage-queued action, it remains visibly unverified until the claimant confirms it with a fresh login. The conversation cannot confirm an outage claim. No conversation-specific identity or write bypass is added.

## Surface and conversation state

- `/ask` is the v1 entry point, behind the same PM dashboard entry and authentication as other write-capable pages. The existing `/chat` surface remains the prompt/thread view; the two surfaces have different jobs.
- The conversation is one browser-owned session. The client may retain its visible turns in session storage; the server does not store raw free-form prompts or model responses in v1.
- Every request to the answer service is stateless and carries only the turns needed for that answer. The server obtains source data through named aggregator readers and the configured model adapter. Model/provider selection stays in server configuration; credentials never reach the browser.
- If the model adapter or a source is unavailable, the page says which part is unavailable and offers a cited read result only when one was actually returned. It does not fill gaps from model memory.

## Grounding and freshness

The answer service may read only registered aggregator views. It cannot issue raw SQL, fetch arbitrary URLs, call GitHub directly, run a shell command, or invoke a downstream product API. Each factual answer item carries one or more source references:

```json
{
  "text": "The item is waiting on the release gate.",
  "citations": [
    {
      "ref": "developing-today/code#12819",
      "title": "Native GA packaging, distribution, and release gate",
      "url": "https://github.com/developing-today/code/issues/12819",
      "observedAt": "2026-12-02T20:00:00Z",
      "freshness": "current"
    }
  ]
}
```

`observedAt` and `freshness` come from the source contract, not model inference. Fixture-backed, stale, partial, or missing reads are named in the answer. A claim with no source reference is presented as an unverified suggestion or omitted. The UI makes each citation open its canonical page.

V1 questions are bounded to current project, issue, pull request, queue, report, and session records already exposed by the aggregator. Open-ended forecasting, external research, bulk summaries with no bounded source set, and actions over several objects are out of scope.

## Action safety

The model returns a typed proposal, never a command:

```json
{
  "objectRef": "developing-today/code#12819",
  "kind": "triage",
  "verb": "snooze",
  "payload": { "until": "2026-12-03T20:00:00Z" },
  "why": "The Android packaging slice is already queued.",
  "citations": ["developing-today/code#12819"]
}
```

Before any write, the UI shows the target, verb, payload/effect, and cited reason. Only an explicit confirm button sends one proposal. A decline, edit, or timeout sends nothing. The client cannot invoke `/api/actions/batch`; v1 submits one validated `DashAction` to `POST /api/actions` and displays the returned action ID and state. Unsupported verbs, multiple targets, missing citations, and stale target versions are refused with a useful explanation.

The existing route remains the policy boundary: it checks the IdP bearer for the `owner` or `orchestrator` role, derives the author from the verified Access identity, validates the action, and appends it to the audited action store. The orchestration/session consumer remains the only executor and reports `applied` or `rejected` through the current result route. The conversational service never posts GitHub comments or writes the Project, Kaneo, Pad, Grist, or a session server.

During an Access outage, the current route's local-network outage queue remains authoritative. Any queued record is labeled `outage-queued`, is not exposed as a verified action, and needs the claimant's fresh-login confirmation. The conversation may report that status; it cannot approve the claim. If the route does not accept the queued form, the write fails closed.

## Audit and idempotency

The action store remains the audit ledger for confirmed side effects: actor (the Access-derived `DashAuthor`), action ID, target, kind/verb/payload, creation time, and consumer result. The confirmed action also carries an `origin` reference with the conversation session ID, turn ID, and proposal ID. This lets an auditor move from the action to the turn's source references without storing the raw transcript. `clientToken` remains the idempotency key; a retry cannot create a second action.

Read-only turns are not promoted into action records. The browser's visible transcript is not treated as audit evidence. A consumer result, not the model's text, is the authority for whether an action happened.

## Identity and scope of #1253

The earlier #1253 record remains the cross-product identity design. #1255 v1 consumes the aggregator behavior already in main: the IdP write-role check and the Access-derived author gate. It does not redesign Kaneo/Pad/Grist identity, migrate legacy comments/records, introduce a new role mapping, or settle the global outage policy. If the aggregator identity/action contract changes, the action adapter and tests are updated in the implementation slices.

## Implementation slices

These issues are linked directly to #1184, which has 12 of its 100 GitHub sub-issue slots in use. Each issue is also marked as implementing #1255.

1. [#18557 — grounded read-only `/ask`](https://github.com/developing-today/code/issues/18557), queue task 27095 — add the page and query adapter over named aggregator readers; return structured answer items with canonical citations and freshness; no action/tool interface. Test source-bound answers, missing/stale/fixture behavior, and refusal of unregistered sources.
2. [#18559 — confirmed action proposal and audit correlation](https://github.com/developing-today/code/issues/18559), queue task 27096 — add typed proposal rendering and explicit confirmation through `POST /api/actions`; record `origin` turn/proposal IDs in the existing action ledger; reject multi-object or stale proposals; verify role, Access author, outage-queued and consume-once behavior. This task is blocked on #18557/task 27095.

## Open questions

**Questions requiring Drew: none for v1.** The default model adapter comes from server configuration; v1 says “unavailable” when it is not configured. Only owner/orchestrator roles can submit writes through the existing route. Any later expansion to agent write roles or downstream product actions is a new design decision, not an implied permission.

## Change log

- 2026-12-02: chose `/ask`, read-only-by-default grounding, explicit single-action confirmation, current IdP+Access write gates, and the existing action/outage ledger; narrowed #1255's identity dependency to the aggregator contract.
