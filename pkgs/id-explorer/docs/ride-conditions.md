# Grouping additional permission requests (#32438, #32570, #32571)

A wallet may choose which additional asks can share a prompt. Every
visible row still needs its own choice and has its own signed decision.
The default is a separate decision for every additional ask. The original
launch diff covers only the signed asked-for set.

Create the policy inside the authenticated host. Load the user's rules
from the private wallet and supply a synchronous lookup over trusted,
already verified metadata. For example, a wallet can group small graph
reads from an art collection while keeping drafts separate and blocking
requests for a private folder.

```js
const rideAlong = rideAlongPolicy({
  user,
  attributes: ({ publisher, app, buildSha256, op, ref }) => inventory.lookup(publisher, app, buildSha256, op, ref),
  rules: [
    { effect: "share", when: { all: [{ field: "op", is: "graph.get" }, { field: "namespace", is: "studio" }, { field: "path", like: "art/**" }, { field: "maxUses", lte: 3 }, { not: { field: "purpose", is: "export" } }] } },
    { effect: "separate", when: { field: "path", like: "art/drafts/**" } },
    { effect: "block", when: { field: "path", like: "art/private/**" } },
  ],
});
const wallet = createLaunchPolicy({ user, keys, prompt, append, rideAlong });
```

Only a policy compiled for the same user may be supplied. The launch
host passes it to its private permission channel on every open, including
a warm launch. A direct `createEscalation` host can pass the same
`rideAlong` with matching `actor`. Abort the session and replace the
policy when switching users or editing rules. Rule data is compiled by
value. An existing host classifier can further restrict grouping.

## Filter semantics

Each rule contains `effect` and `when`. Compose predicates with
`{all: [...]}`, `{any: [...]}` and `{not: predicate}`. Lists contain at
most 64 entries, expressions have at most eight levels and all rules
together can contain up to 256 predicate nodes.

| Filter input                   | Source and comparison                                             |
| ------------------------------ | ----------------------------------------------------------------- |
| `app`, `publisher`             | Verified admission identity                                       |
| `op`, `ref`                    | Parsed operation class and optional exact graph reference         |
| `maxUses`, `expires`           | Requested use count and absolute Unix milliseconds                |
| `namespace`, `path`, `purpose` | Trusted canonical attributes, with slash-separated relative paths |
| `currency`, `rateType`         | Trusted currency ID and rate metadata                             |
| `cap`, `cumulativeCap`         | Per-transaction and cumulative integer minor units                |
| `rateLimit`, `rateWindowMs`    | Maximum count and positive interval, supplied together            |
| `capabilities`                 | Verified capability names, matching any member of the list        |

Use `is` for equality and `lte` or `gte` for inclusive numeric bounds.
Numbers are nonnegative safe integers. Currency quantities also accept
canonical decimal strings of up to 39 digits for exact comparisons.
Text supports `like` with a trailing `*` inside one segment or a final
`**` for zero or more whole segments. Matching is case sensitive.
Use `not` to exclude matching attributes or capabilities. Combine
overlapping mandatory bounds with `all`.

A block takes priority over separate, which takes priority over share.
Rules are order independent. An absent fact stays unknown under negation.
An unknown result cannot qualify an ask for sharing or lift a restriction.
For instance, a currency-specific block should also specify the applicable
operation class if unrelated operations lack currency metadata. An invalid
lookup or a thrown error blocks the ask. The optional lookup receives only
the verified identity, operation and exact reference. It cannot replace
the request's limits, inject an effect or use guest explanations as facts.

## Worker behavior and limits

The app's signed no-additional marker and the host's exact grant ceiling
are checked before classification. The declared-later and warned exception
paths keep their own disclosures. An ask blocked by policy gets the
ordinary denial result. The classifier never creates a grant.

The worker looks ahead at most eight adjacent permission requests from
one wants list, within the remaining effect budget. A shared prompt
requires a distinct eligible scope and explicit sharing permission for
every row. The host rechecks the plan after the worker pays for all
effects and their fuel. Each ask counts toward anti-nagging limits.
An open prompt never changes its rows. Withdrawal or timeout aborts the
run. Before each later result, the worker rereads the guest's outstanding
requests. A withdrawn or changed ask cannot install its staged grant.
A decision that was already signed remains in the private journal.

This private worker still admits only exact public graph reads and clock
ticks. Metadata filters select a prompt policy. They do not add wildcard
access, payment operations, durable credentials or automatic signing.
Any future spend host must independently enforce authority and all caps
when an operation executes.
