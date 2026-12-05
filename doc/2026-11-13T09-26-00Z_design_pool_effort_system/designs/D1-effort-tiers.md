# D1 — Effort tiers, overlays, provider mappings, and limits

**Program:** developing-today/code#9399. **Version:** D1, V2 mechanism design.
**Status:** ready for review; no runtime changes or tier values are implemented
by this document. **Binding inputs:** `../main.md` AD1–AD4 and component map;
`../brief.md` §§3–4; `../questions.md` Q6; `../baseline/v1-pools-efforts.md`
§§b.3–b.5 and c; `../research/R1-routing-effort-sota.md` §§1, 7–8. The
statement inventory being covered is the preserved mill artifact at
`origin/design/pool-effort-system`, commit
`c258fd7bb5ab82c85fea50f14bce9492a984c0cd`.

## 0. Decision summary

| Question                                 | D1 decision                                                                                                                                                                                                                                                      |
| ---------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Which effort names can a caller request? | Canonical `low`, `medium`, `high`. Until a real fourth rung is designed, `xhigh`, `max`, `ultra`, and `fast` normalize to canonical `high`. Unknown names fail validation.                                                                                       |
| What does `medium` mean?                 | The current effective behavior of each selectable pool member, preserved as its baseline. It does not assert that the provider's native variant is named `medium`.                                                                                               |
| How do low and high start?               | Keyed overlays on the medium member set. A missing low/high entry inherits the member's medium mapping and records `inherited-medium`; it does not invent a provider variant. A complete alternate list is allowed when scaling needs a genuinely different set. |
| How does a tier reach a provider?        | A single explicit rung map per provider/door/model resolves a canonical tier to the exact native variant. Provider vocabularies are data, not a global enum.                                                                                                     |
| What if one member cannot honor a tier?  | Skip that member and record `unsupported-tier` with the requested tier and member identity. Never silently remap. If no member remains, the pool returns a typed `unsupported-tier` result before dispatch.                                                      |
| What do old remaps become?               | Explicit, declared rung-map rows with a reason and provenance. They remain visible in attempt records.                                                                                                                                                           |
| How are limits combined?                 | For each of input, output, cache, and total, use the minimum positive known limit across the provider/model, door policy, pool member, referenced tier, and selected pool tier. Unknown is `null`, never zero or unlimited.                                      |
| Which routes require all three tiers?    | Every consumer-selectable pool. A measurement-only trial route is explicitly marked experimental and is not offered as a pool; its fixed experiment arms remain owned by D4.                                                                                     |

The design keeps the mechanism separate from empirical values. D1 defines how
to express and resolve a tier; D3 supplies the durable measurements and D4
supplies trial evidence for provisional low/high values. A missing value may
inherit medium under the explicit rule above, so an unmeasured tier never
causes a fabricated equivalence.

## 1. Scope and version boundary

D1 is the V2 configuration and resolution contract for consumer-selectable
route pools. It covers canonical effort vocabulary, aliases, per-provider
resolution, medium-baseline migration, low/high overlay semantics, explicit
cross-pool equivalence, unsupported-tier behavior, and context limits.

D1 does not choose or automatically learn model rankings, tune category
confidence, choose a provider for an individual request, or enable models to
change their own tier. Those are D2, D3, D4, or V4 decisions. The tier is an
input to a route; it is not another provider-order policy.

The V1 audit is a dated snapshot from 2026-11-13. It records that route pins
hide variants, some doors silently remap `medium` to `high`, and the config
does not represent input or cache limits. The implementation slices must
re-audit current `main`, the current fork schema, and each live provider's
variant vocabulary before migrating configuration. The V1 tables identify
what to check; they are not a current provider catalog.

### 1.1 Consumer pools and measurement routes

For D1, a **consumer pool** is a route that a category, agent, task, or caller
may select by pool name. Each consumer pool resolves all three canonical
tiers. A route whose only purpose is a pre-registered measurement arm (for
example an A/B or round-robin effort trial) is a **measurement route**, not a
consumer pool. It keeps its explicit experiment arms and is not advertised as
a low/medium/high-selectable pool. D4 owns those arms and their isolation.
This distinction prevents a trial's mixed low/high members from being
misrepresented as the medium baseline.

## 2. V1 facts that constrain D1

The preserved baseline in `../baseline/v1-pools-efforts.md` records:

1. Effort is currently a per-leaf `variant` pin, not a tier available to
   callers. A pinned leaf can make a route advertise no variants.
2. Provider/model vocabularies differ. The same name such as `low` or
   `medium` is not comparable across models or doors.
3. The current config contains silent mappings, including DeepSeek
   `medium → high` on Go and ClinePass. A successful request therefore does
   not prove that the requested effort ran.
4. Route caps currently express context and output in different ways. Input
   and cache caps, and one complete strictest-wins input/output/cache/total
   contract, are not represented.
5. Some catalog-only providers do not declare variants or limits in the
   config. Their data is unknown until refreshed or probed; D1 must not fill
   those gaps from a stale comment.

The baseline examples are useful migration fixtures. In particular, a
provider/model leaf whose current medium behavior is actually a native
`high` request remains **canonical medium** until the data is intentionally
changed in a reviewed overlay. The effective request stays the same during
the schema migration.

## 3. Canonical vocabulary and resolution order

### 3.1 Canonical tiers and aliases

The only canonical tiers in V2 are `low`, `medium`, and `high`. The following
input aliases normalize before pool lookup:

| Input name | Canonical tier | Reason                                                |
| ---------- | -------------- | ----------------------------------------------------- |
| `xhigh`    | `high`         | compatibility rule from brief §4 and questions log Q6 |
| `max`      | `high`         | compatibility rule from brief §4 and questions log Q6 |
| `ultra`    | `high`         | compatibility rule from brief §4                      |
| `fast`     | `high`         | compatibility rule from brief §4                      |

Alias matching is case-insensitive after trimming ASCII whitespace. The
canonical form is stored alongside the original request so a later review
can distinguish an explicit `high` from a compatibility alias. Aliases are
input normalization only; they do not overwrite or delete a provider's
native variant vocabulary. A future fourth canonical tier requires a
versioned design and migration; it must not be smuggled in by adding a new
alias.

An unknown request tier is rejected as `unsupported-tier` before provider
dispatch. It does not fall back to medium. A request may also carry a native
variant string for compatibility with existing callers, but that string is
accepted only when the selected provider/model has one unique reverse mapping
to a canonical tier. Ambiguous or unlisted native strings are rejected.

### 3.2 Identity and per-provider mapping

A rung-map key is the tuple **(provider/door, model, canonical tier)**. The
door is part of identity because one model can expose different variants or
limits through different providers. A provider/model alias is resolved to a
stable catalog identity before the rung map is consulted.

Each rung-map row contains:

- the canonical tier and the exact native provider variant, or an explicit
  `omitted` value when that provider has no native effort parameter;
- a `declared` flag and a short reason for any non-identity mapping;
- provenance: `observed-current`, `measured`, `extrapolated-from-AA`,
  `aliased`, or `ruled`;
- an evidence reference and an evidence date; and
- an optional quality/cost/speed band for cross-model comparisons.

For example, the old Go-door `medium → high` behavior becomes one explicit
row for that provider/model. It is no longer an invisible remap in the route
expander. The request and attempt record retain both `requested_tier` and
`native_variant`; unsupported or skipped leaves record their provider/model,
door, canonical tier, and reason.

V2 resolution order is:

1. Normalize the caller's tier and alias to `low|medium|high`.
2. Resolve the selected consumer pool and any cross-pool tier reference.
3. Expand its members using the pool's configured strategy.
4. For each member, resolve its provider/door/model identity and look up the
   canonical tier's explicit rung row.
5. Apply that member's effective limits and skip it if the request exceeds a
   known cap.
6. Dispatch with the exact native variant from the rung row and retain the
   requested tier, native variant, mapping id, alias (if any), and limits in
   the attempt record.

If some members do not support the tier, the route may continue with the
remaining members and records each unsupported skip. If none remains, the
route returns `unsupported-tier`. A mapped native variant rejected by a
provider is a provider/configuration failure; it is not retried at medium.

## 4. Medium is the compatibility baseline

For each consumer pool, its current ordered/weighted/round-robin members form
the canonical `medium` tier. Preserve the pool's current behavior exactly:
current pins become explicit provider rung rows, including rows whose
canonical medium currently maps to native `high`, `xhigh`, or a provider
default. The canonical label describes the fleet's relative tier; the native
variant describes what the provider actually receives.

This rule gives a safe migration oracle: before and after adding the D1
schema, the selected provider/door/model sequence and effective native
variant for every current medium pool must be identical, absent a separately
reviewed config change. `medium` is the default request tier when callers
omit a tier.

Every consumer pool has a low, medium, and high resolution. For low or high:

- If the pool has no overlay and no complete tier list, inherit its medium
  member set and each member's medium rung mapping. Record this as
  `inherited-medium`.
- If it has an overlay, apply that overlay to the medium list and each
  affected member's rung mapping.
- If it has `members:` as a complete list, use that list as the tier's
  members; it may omit a member that is inappropriate at that effort.

An absent low/high overlay is therefore an explicit compatibility default,
not an unsupported provider rung. An **explicit** row for an unsupported
native variant is still unsupported and is not replaced by medium.

## 5. Overlay and member-list semantics

Low and high use keyed operations over stable member identity (`ref` plus
provider/door where needed), never list indexes. The supported operations
are:

| Operation        | Meaning                                                                                                                    |
| ---------------- | -------------------------------------------------------------------------------------------------------------------------- |
| `set`            | Set a member's native effort mapping for this canonical tier.                                                              |
| `add`            | Add a member with a rung mapping at an explicit stable position (`first`, `last`, `before:<member>`, or `after:<member>`). |
| `remove`         | Remove the keyed member from this tier; the tombstone prevents a lower-priority layer from restoring it.                   |
| `replace`        | Replace the tier's complete member list with an explicitly ordered list.                                                   |
| `replace-effort` | Replace one keyed member's native rung mapping without changing its pool membership.                                       |

Every operation includes a priority and source. The medium base is the
default layer. Lower numeric priority wins, following NixOS override
semantics. Equal-priority operations that set different values for the same
member/tier are a configuration error. Order is explicit through a stable
member anchor or the list in a `replace`; config position and numeric list
index are never precedence rules.

Illustrative shape (field names are the D1 contract; no current config is
changed here):

```jsonc
{
  "model_route_pools": {
    "workhorse": {
      "effort": {
        "default": "medium",
        "tiers": {
          "low": {
            "operations": [{ "op": "set", "member": "opencode-go-plans/deepseek-v4.1-flash", "native": "low", "priority": 200, "provenance": "measured", "evidence": "D4 trial id" }],
          },
          "high": {
            "operations": [{ "op": "replace-effort", "member": "_claude/claude-fable-5-2", "native": "high", "priority": 200, "provenance": "observed-current", "evidence": "config line at migration" }],
          },
        },
      },
    },
  },
}
```

The V2 parser validates the whole resolved pool, not just the requested
leaf. It rejects duplicate member keys, dangling `before`/`after` anchors,
conflicting equal-priority operations, invalid native variants, and a
consumer pool that cannot resolve all three canonical tiers. A valid tier
may inherit medium; a tier with an explicit but unsupported mapping may not.

## 6. Cross-pool equivalence is explicit data

A low or high tier may reference another pool/tier, for example
`summit#low` referencing `workhorse#high`. This is an equivalence candidate,
not a statement that the native provider efforts or model names are equal.
Each reference records:

- source pool and canonical tier;
- provenance and evidence date;
- which comparison axes are supported (`quality`, `cost`, `speed`); and
- a measured or proposed quality band, with the source measurements and
  sample count when available.

D1 does not choose a universal numeric quality margin. R1 shows that the
same named effort is not comparable across providers and that measured
quality/cost/speed can trade off. D4 owns trial hypotheses, margins, sample
sizes, and review/revert dates. A cross-pool equivalence with no evidence is
marked `proposed`, not used as an automatic replacement for a measured row.

Tier references form a directed acyclic graph. The existing visited-set
guard applies to pools and leaves. A cycle is rejected by config validation
and remains guarded at runtime as `cycle-skipped`; a leaf key includes the
provider/door, model, and exact native variant so one call never attempts
the same leaf twice through different pool references.

## 7. Evidence policy for per-model and per-provider values

An effort word is a provider/model-specific control, not a quality score.
Every non-inherited low/high mapping is therefore evidence-backed and
provisional until reviewed:

### 7.1 Per-model/provider vocabulary and evidence source

1. Use the current provider/model's documented native vocabulary, validated
   against the current schema or a live catalog/probe. Do not infer a
   provider's enum from another door for the same model.
2. Use Artificial Analysis (AA) at a pinned version/date plus real fleet
   measurements when both exist. Record which data is observed and which is
   extrapolated. AA-only rows remain `extrapolated-from-AA`.

### 7.2 Comparison dimensions

3. Compare quality, cost per success, and speed separately. D1 stores the
   equivalence and provenance; D3 defines the data source and D4 validates
   the decision with pre-registered trials.

### 7.3 Missing or unhelpful low/high values

4. If no useful low/high rung is supported, omit the overlay so that tier
   inherits medium. Do not promote an unsupported provider value or label a
   guessed value measured.

### 7.4 Preserving current mappings

5. When an existing native value must be remapped to preserve medium, record
   that remap explicitly with `observed-current` evidence. The request log
   continues to show the canonical tier and actual native value separately.

Existing issue #9018 is a related Luna measurement pattern; #9381 is a
related DeepSeek low/high trial; #8211 is related AA history/versioning work;
and openCode#2203 covers a provider adapter's native reasoning parameter.
These are inputs, not substitutes for the D1 resolver, aliases, overlays,
or per-tier limit contract.

## 8. Context limits: strictest known bound wins

### 8.1 Sources and aggregation

The normalized limit object is `{input, output, cache, total}` in tokens.
Each field is a positive integer or `null`. `null` means unknown and does
not mean zero or infinity. For each field independently:

```text
effective(metric, leaf, pool, tier) = min(all positive known limits that apply)
```

The candidate values are the provider/model native limit, provider/door
policy cap, leaf/target cap, any referenced pool/tier cap, and the selected
pool/tier cap. A tier may lower a limit; it may not widen a stricter model,
door, target, or referenced-tier limit. The existing `context` cap maps to
`total` during migration. It remains in effect until a more specific native
total is known.

### 8.2 Validation and request behavior

Validation rejects zero/negative values and rejects `cache > input` when
both are known. It does not derive an unknown cache or input limit from a
context number. If a field has no known bound, the effective value is
`null`; the request is not skipped for that field, and the attempt records
the missing source. If a known request size exceeds any applicable bound,
skip that leaf as `tier-limit-exceeded` before provider dispatch. For a
cross-pool tier reference, take the minimum of the referenced effective
limit and the receiving tier's own cap.

### 8.3 V1 gaps and migration boundary

The V1 baseline has examples of native context caps (for example 1,000,000
context for Haiku) and stricter policy caps (`limited` Haiku at 388,000,
Luna at 100,000, Terra at 388,000). V1 has no input/cache limits and only a
partial output model. D1 adds representation and resolution rules; populating
all values is a data/migration slice, not an excuse to invent limits.

## 9. Interaction with the other designs

- **D2** consumes D1's canonical tier through its existing category `variant`
  field. A category may use a canonical tier or a documented alias; D2 must
  not add a second `effort` field or bypass D1's provider/model resolution.
- **D3** supplies the granular measurements and versioned AA/real-data
  provenance used to populate values. D1's schema is independent of D3's
  storage implementation.
- **D4** defines trial arms and acceptance margins. A D1 equivalence is not
  promoted from proposed to measured until D4's registered oracle passes.
- **D5** may use the canonical tier as a tie-break; it cannot invent a
  provider mapping.
- **V4** adaptive tier choice and self-selected rungs are outside this D1
  design. They must use the same validation, evidence, and cycle guards.

### 9.1 Implementation sequence

The proposed issue-ready implementation slices are in
`../slices/D1-slices.json`. The routing engine's tier schema lands before
consumer overlays; tier limits land after the overlay interface; migration
preserves medium before any value retuning. Evidence-backed low/high values
depend on D3's data contract and D4's trial contract. D2's category tier
integration depends on the first D1 resolver slice. These dependencies are
hard edges only where an interface or file is shared; independent research
and D3/D4 design can continue in parallel.

## 10. Defaults for open D1 questions

| Question                                                                                    | Default                                                                               | Why / how to change                                                                                                                          |
| ------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| What if no low/high overlay exists?                                                         | Inherit medium membership and mapping; record `inherited-medium`.                     | Brief §4 permits no overlay or the same value as medium. A later evidence-backed overlay is additive and reversible.                         |
| What if an explicit native rung is unsupported?                                             | Skip that leaf with `unsupported-tier`; fail the route if no leaves remain.           | Prevents the V1 silent-remap measurement defect. Add a declared provider/model mapping to change it.                                         |
| How should a route preserve current `#high`/`#xhigh` pins when medium becomes the baseline? | Store the exact effective current native variant in that leaf's canonical-medium row. | “Current seats as medium” is behavior-preserving, not a claim that native high equals medium. A reviewed mapping change can later retune it. |
| What if a native variant string is requested directly?                                      | Accept only one unique per-member reverse mapping; otherwise reject as unsupported.   | Maintains compatibility without allowing one string to mean different canonical tiers on the same provider/model.                            |
| How should unknown context limits behave?                                                   | Keep `null`, apply every known stricter bound, and record uncertainty.                | Unknown vendor data is not a safe reason to skip all requests or to claim unlimited context.                                                 |
| What tier is appropriate for an experiment route with mixed high/low members?               | Mark it measurement-only and exclude it from consumer tier advertisement.             | Keeps D4's experiment arms interpretable and reserves “every pool has three tiers” for selectable pools.                                     |
| What numeric quality margin defines cross-pool equivalence?                                 | None is universal; each D4 trial declares one with evidence and sample size.          | Model quality, cost, and speed vary by provider and task. A margin is a trial choice, not a global tier constant.                            |

Questions log Q6 already records the `max → high` default. These D1 defaults
apply it together with `xhigh`, `ultra`, and `fast`; they do not withdraw or
rewrite any Drew ruling on the parent issue.

## 11. Statement coverage: T3 and T4

This table covers all 23 rows classified as T3 or T4 in
`inventory/statement-map.json` at the preserved inventory commit above.
`D1-slices.json` carries the same ID-to-section map in machine-readable
form. Existing issues are noted as related inputs; a `related` inventory
entry does not count as complete coverage by itself.

| Statement ID | Source phrase / requirement                           | Direct D1 target                | Related existing issue                        |
| ------------ | ----------------------------------------------------- | ------------------------------- | --------------------------------------------- |
| B3.1         | strictest context limits in/out/cache/total per model | §8.1–8.2                        | —                                             |
| B3.2         | strictest limits apply while going up the pool        | §8.2                            | —                                             |
| B4.1         | low/high and at least low/medium/high for every pool  | §§1.1, 4                        | #9018 related trial pattern                   |
| B4.2         | low/medium/high at least                              | §3.1                            | —                                             |
| B4.3         | align current seats as medium                         | §4                              | #9381 related trial baseline                  |
| B4.4         | medium is the default                                 | §§3.1, 4                        | —                                             |
| B4.5         | use AA scores and other factors                       | §7.1–7.2                        | #8211 related AA history                      |
| B4.6         | per-model/provider relative low/high equivalent       | §§3.2, 7                        | —                                             |
| B4.7         | separate member lists may be needed per model         | §5, `replace`                   | —                                             |
| B4.8         | overlays may extend the defaults                      | §5                              | —                                             |
| B4.9         | xhigh/max/ultra/fast alias to high until implemented  | §3.1                            | openCode#2203 related native-vocabulary issue |
| B4.10        | overlays must support setting any effort              | §5, `set`                       | —                                             |
| B4.11        | setting an effort                                     | §5, `set`                       | —                                             |
| B4.12        | removing a model-effort                               | §5, `remove`                    | —                                             |
| B4.13        | replacing a model or model-effort                     | §5, `replace`, `replace-effort` | —                                             |
| B4.14        | no good low/high may be too weak, expensive, or slow  | §7.3–7.4                        | —                                             |
| B4.15        | use medium or omit an unhelpful overlay               | §4, §10                         | —                                             |
| B4.16        | cross-pool equivalences are real                      | §6                              | —                                             |
| B4.17        | summit low may equal workhorse high                   | §6                              | —                                             |
| B4.18        | or sit between workhorse high and summit low          | §6                              | —                                             |
| B4.19        | factors other than quality can dominate               | §6–7                            | —                                             |
| B4.20        | speed or cost per point can dominate                  | §6–7                            | —                                             |
| B4.21        | present and implement low/medium/high for every pool  | §§1.1, 4, 9.1                   | —                                             |

Coverage oracle: exactly 23 distinct T3/T4 statement IDs are listed in the
machine map; every one points to a D1 heading. The remaining inventory has
other themes (including D3 data collection and D4 trial design) and is not
silently claimed complete by D1.

## 12. Sources and evidence boundaries

- `../brief.md` §§3–4: strict limits, canonical medium, low/high, overlays,
  aliases, cross-pool comparisons.
- `../questions.md` Q6: `max` alias default.
- `../main.md` AD1–AD4 and the D1/D2/D3/D4 dependency map.
- `../baseline/v1-pools-efforts.md` §§b.3–b.5, c.1–c.3: current pins,
  remaps, context/output gaps, and policy-cap examples.
- `../research/R1-routing-effort-sota.md` §§1, 7–8: per-provider vocabulary,
  explicit overlays, quality bands, and why numeric equivalence belongs to
  the trial/data design.
- `../inventory/statement-map.json` at
  `c258fd7bb5ab82c85fea50f14bce9492a984c0cd`: the 23 source rows mapped in
  §11.
- #9018, #9381, #8211, and openCode#2203 are related evidence/issues, not
  proof that the D1 contract is already implemented.
