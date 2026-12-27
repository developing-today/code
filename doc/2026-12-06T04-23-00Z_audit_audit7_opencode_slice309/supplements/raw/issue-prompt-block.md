## Problem

The Antigravity wire schema contains `response.promptFeedback`, but the stream parser does not retain or report `promptFeedback.blockReason`. If Google returns a blocked response with no candidates and includes usage, the protocol can finish as an empty successful `stop`; without usage, it can end without a terminal event. Callers lose the only indication that policy blocked the prompt.

## Evidence

- PR #1457's [Codex review finding](https://github.com/developing-today-forks/opencode/pull/1457#discussion_r4448844418) describes both failure shapes.
- Current `packages/ai/src/protocols/antigravity.ts` declares `promptFeedback` in the event schema, but does not consume it; `finish()` derives its result from `finishReason` and usage.
- The later #1414 closure report records live parity for one successful Antigravity request, but does not cover the prompt-block response shape. The possible closure correction is recorded on code#13871: https://github.com/developing-today/code/issues/13871#issuecomment-7451471898.

## Acceptance criteria

- A prompt-block response becomes a content-filter/content-policy failure or the established equivalent; it never becomes an empty successful completion.
- A terminal event is emitted consistently whether or not the blocked response includes usage.
- Tests cover a blocked response with usage and without usage. The oracle is the provider event sequence and the resulting typed failure/finish reason.

## Scope

- Change the Antigravity protocol parser and focused tests only.
- Preserve existing streaming and non-streaming behavior for unblocked responses.
