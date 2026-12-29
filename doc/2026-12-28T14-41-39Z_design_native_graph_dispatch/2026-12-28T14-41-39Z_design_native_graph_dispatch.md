# A private native host for graph.get

The scalar and page adapters in id-worlds verify answers, but only tests drive
them. For #32432, give a trusted host a bounded native launch that services the
Roc worker's own pending request and retains the result for offline replay.

The host supplies an already admitted signed program bundle and the independently
pinned manifest digest. Require an explicit graph.get declaration, the exact
publisher, app and worker build, current viewer authorization and a public label
on every delivered object. A new worker starts from the signed bytes for each
turn. Use the normal hardened native worker and participant-zero delivery.
A failure discards the worker and withholds the output.

Keep this interface out of the shared world actor. Its journal and observers
serve a whole world, while each graph read belongs to one viewer. Preserve the
existing answer format and bind the private replay receipt to the exact manifest,
seed, input and answer journal. The trusted host retains journals separately from
receipts. No public provider, network endpoint, deployment or ranking changes.

**Verified when** the real Core Graph worker can inspect a file by either ID,
the native reader can follow a paged projection, and live and offline runs agree.
Tests must refuse undeclared capabilities, mismatched admissions, nonpublic or
unclassified dependencies, withdrawal, altered replay inputs and extra effects.
