# Choose the right recovery for an ID conflict

An editor draft conflict is not evidence that a device key forked. A signed graph-journal resolution is not an editor's Save button. This guide records the interface and evidence boundaries for [#27650](https://github.com/developing-today/code/issues/27650).

| What the user sees | What the interface should offer | What has authority |
| --- | --- | --- |
| Two document drafts differ after a reconnect. | Keep both drafts, show what changed, and make the proposed result reviewable before writing. Keep the unchosen draft on cancellation. | The permission to edit that document. The proposed [web conflict UX](https://github.com/developing-today/code/issues/26263) does not approve a key change. |
| A device event chain is frozen at a recorded fork. | Explain that edits after the boundary cannot apply from that chain. Show which manager action is pending. Do not tell the person to retry with the same device key. | The recorded manager removal and re-enrolment with a different device key in the [store recovery vocabulary](../../../pkgs/id/crates/id-store/src/fork_recovery.rs). These state tests alone do not prove client integration. |
| Two branches of a signed graph journal diverged. | Preview the surviving and archived branches, affected entries, and any proposed reintegration. Label the preview as not applied. | The [signed journal verification contract](../../../pkgs/id/crates/id-core/src/graph/journal_reconcile/tests.rs), including fork/genesis binding, branch digests, and approver checks. It is not the device re-enrolment protocol. |

For the guided recovery milestone in [IDEA-0686](https://github.com/developing-today/code/issues/27653), verify inspection without writing first. Then separately verify that a refused or cancelled reconciliation preserves both inputs and leaves the active head unchanged. An authorized resolution needs an independently checked durable receipt. None of these source tests substitute for testing that journey in the TUI, web, or Android client.
