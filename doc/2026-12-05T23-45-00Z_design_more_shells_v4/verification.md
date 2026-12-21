# v4 outline verification — lane oc-code-08

2026-12-05; parent claim 27696 is owned by the parent session and was not dispositioned here.

## Acceptance mapping

| #6299 requirement                     | Evidence                                                                                                                                             |
| ------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| Refined scope/non-goals/key decisions | Main record: Scope and non-goals, D1–D4, trust-boundary table.                                                                                       |
| Open questions/rulings explicit       | Main record: Questions decided or explicitly deferred; none waits on an owner; schema details have named implementation children and revisit points. |
| Concrete native-linked follow-ups     | #20318, #20319, #20320; native parent #6299 on all three, #20320 blocked_by #20318.                                                                  |
| Sibling relationships                 | Main record: v1 #6296, v2 #6297, v3 #6298; no blanket implementation gate from their open containers.                                                |
| Phase 14 constraints                  | Main record and each child: local-first, anyone-hostable, p2p parity, hosted public backstop only.                                                   |
| Live coverage                         | Pilot tasks 27698, 27699 and 27700: all queued when filed, all claimed by other lanes at the reviewer's 23:45Z readback.                             |

## Live external readback

Commands used through `fleet gh` only:

```text
fleet gh api repos/developing-today/code/issues/6299/sub_issues
  => 20318 parent .../issues/6299
     20319 parent .../issues/6299
     20320 parent .../issues/6299
fleet gh api repos/developing-today/code/issues/20320/dependencies/blocked_by
  => 20318 OPEN
fleet queue show 27698 --json => queue repo-health-code-pilot, status claimed, issue 20318
fleet queue show 27699 --json => queue repo-health-code-pilot, initially queued; claimed by 23:45Z review, issue 20319
fleet queue show 27700 --json => queue repo-health-code-pilot, initially queued; claimed by 23:45Z review, issue 20320
```

Native issue IDs: 20318 = 6819285397; 20319 = 6819286224; 20320 = 6819286980. Queue enqueue validated all three `repo-task/v1` packets; only advisory body-length warnings (282–306 words), no validation errors.

Historically, an attempted `fleet queue block 27700` was refused while the task was still queued because only a claim holder may block; this worker did not claim it or change task 27696. By the reviewer's 23:45Z readback all three tasks were claimed: 27698 by `agent-next-20-local` at 23:41:41Z; 27699 by `agent-next-26-local` at 23:41:54Z; 27700 by `agent-next-19-local` at 23:42:03Z. Native dependency and issue/packet scope require the public-kit schema first. This is not reported as queue-blocked evidence.

## Source reconciliation

Read-only exploration found contract **v1 revision 22**, provider offer/request/reply already in band, six first-party suite entries, external manifest support, embedded-contract checking, static provider registry and native-shell executor seams. The outline corrects the older v1/v2 assumptions, distinguishes checker PASS from actual presentation/workflow proof, and does not claim a dynamic provider loader or SDK package exists.

Known stale book shell counts/revisions and touched author-reference corrections are explicitly included in public-kit child #20318; no unrelated book rewrite is claimed here.

## Verification scope

Documentation and external issue relationships only. `git diff --check` passed; 11 source-path references and contract v1/revision 22 provider frame names passed a read-only existence/JSON check. Read-only workhorse reviewer `ses_e5db768d29affe6Jupr6Z6W8kc` passed the design, native relations and source facts, requested only timestamp correction for live queue claims, then confirmed **PASS, no remaining gap** after inspecting both corrected final documents. No Rust build/test, hosted integration, provider execution or hardware test was run or claimed. Implementation verification belongs to the children, with exact negative fixtures and independent oracles in their acceptance.
