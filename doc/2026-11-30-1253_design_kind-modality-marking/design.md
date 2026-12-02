# Design — provider/model kind marking + input-modality capability marking for routing

Issue: [#10306](https://github.com/developing-today/code/issues/10306) · Design parent: #9399 (design mill) · Lane: 0622-J, 2026-11-30
Status: design proposal. **No config changes are made by this document** (per #10306's own gate); implementation is filed as a follow-on issue.

## 0. What already landed since the issue was filed (current state, verified on main 2026-11-30)

#10306 was filed 2026-11-14. On 2026-11-23, #13675 landed a first, partial
mechanisation in `.opencode/opencode.jsonc`, and this design builds on it
rather than replacing it:

- **`model_designations`** (top-level, keyed by bare model id): each entry
  carries `purposes` from a closed vocabulary — chat, decision, embed,
  rerank, recommend, transcribe, speak, guard — and optionally
  `capabilities` from a second closed vocabulary — visual, pdf, audio-in,
  audio-bidir, tts, stt — plus a `source` provenance string (models.dev
  and/or the provider's live model-list endpoint, per entry).
- **Pools declare `purpose`** in `model_routes` (absent = chat). The
  `systemone` pool declares `"purpose": "decision"`.
- **Enforcement exists**: `bin/check-opencode-route-rules.mjs` checks every
  pool; a designated model whose purposes exclude chat can never resolve
  into a chat-purpose pool. This mechanised the system1 convention that
  #10306 cited as comment-only (Jev / System One, whose chat calls return
  400).
- Designated today: the decision models (jev-1.13-free, jev-1.13,
  gpt-6-luna-decision, gemini-decision-1, gpt-6-luna as chat+decision),
  the Gemini embedding pair, Groq Whisper (transcribe; stt, audio-in),
  the Canopy Orpheus pair (speak; tts), and the Llama prompt-guard pair.

## 1. The gaps this design closes

1. **Coverage is opt-in.** An absent designation is "legacy unrestricted":
   every chat model is undesignated, so the checker proves the negative
   (a designated non-chat model stays out of chat pools) but not the
   positive (every routable model is known-kind). #10306's acceptance
   requires the positive.
2. **No provider-level kind.** Endpoint protocol kinds exist
   (`options.endpoints` entries such as `google-decisions` /
   `google-embed`) but nothing declares what a _provider route_ serves,
   so a pool cannot state "this provider only carries decision traffic"
   ahead of model resolution.
3. **No voice kind.** gpt-live-1 (Zen, per-minute realtime voice) still
   has no seat: `speak`/`transcribe` are one-shot purposes and
   `audio-bidir` is a capability, but a realtime session is a distinct
   routing kind — it is not interchangeable with chat at any fallback
   boundary.
4. **Chat-model modalities are not in the catalog.** `capabilities` is
   populated only for the designated non-chat models. A request carrying
   an image, PDF, or audio input therefore cannot skip legs that cannot
   accept it; failover is not scoped per capability (the capabilities
   supplement's §0/§1 rules from PR #9550 remain unmechanised for chat
   pools). Known casualty from the issue: Nemotron Super VL is
   vision-capable but sits in text pools where vision input never
   reaches it.
5. **Ingestion is artisanal.** Each designation's provenance was gathered
   by hand. models.dev already publishes per-model input/output
   modalities and context limits for most catalogued models; there is no
   repeatable ingestion + gap-list pass.

## 2. Axis 1 — kind marking (schema)

Keep the landed vocabulary and storage; extend coverage and add the two
missing pieces. **Kind lives in exactly one place per subject**: model
kind in `model_designations` (bare model id), provider kind on the
provider route, pool acceptance in the pool's existing `purpose` field.
No second catalog is introduced.

- **Model kind** = the entry's `purposes` list (unchanged). Add one
  purpose: **`voice`** — a realtime bidirectional-audio session endpoint
  (gpt-live-1 is the first member). A `voice` model must also carry
  capability `audio-bidir`; the checker enforces that pairing.
- **Provider kind**: optional `serves` list on a provider route, drawn
  from the same purposes vocabulary (e.g. the google.* aliases serve
  chat, decision, embed — matching their endpoint descriptors). Absent =
  unrestricted, as today; the checker cross-checks `serves` against the
  designations of the models the route actually carries and flags a
  route that carries a model outside its declared `serves`.
- **Pool acceptance** = `purpose` (unchanged, absent = chat). A pool
  accepts exactly the models whose purposes include its purpose.
- **Coverage rule (the positive check)**: every model id that resolves
  in any pool's targets must have a `model_designations` entry. The
  checker gains a coverage mode that lists undesignated routable models;
  it ships as a warning first (see migration) and becomes an error once
  the cataloguing pass completes. "Routable" = appears in a pool's
  targets or in a provider's model catalog referenced by a target —
  the same resolution the checker already performs.

## 3. Axis 2 — input-modality capabilities (schema + enforcement)

- **Vocabulary unchanged**: visual, pdf, audio-in, audio-bidir, tts, stt.
  Chat models gain `capabilities` entries: `visual` and/or `pdf` where
  the catalog asserts image/PDF input; audio input for a chat model is
  `audio-in`. Output modalities are out of scope except where they are
  already purposes (speak = audio out, embed, decision).
- **Catalog ingestion**: a repeatable pass (script under `bin/`, beside
  the existing checker) that reads models.dev's published modality and
  context data and diffs it against `model_designations`, emitting a
  gap list — never writing config directly. Hand-marks remain only for
  models models.dev does not assert (the Zen decision ids are the
  standing example: asserted by Zen's live `/v1/models`, absent from
  models.dev) and for stealth/free models with unknown data (Beam's
  unknown context is the standing example). Every hand-mark keeps the
  existing per-entry `source` provenance discipline: catalog first,
  provider's own live list second, hand-mark last and named as such.
- **Request-side gating (router enforcement point)**: leg eligibility is
  computed per request, not per pool. A request's required capability set
  is derived from its inputs (image part → visual; PDF part → pdf; audio
  part → audio-in; realtime session → voice + audio-bidir). A leg is
  eligible only if its model's capabilities ⊇ the required set. This
  check runs **at every selection step, including class-fallback
  boundaries** — a fallback into a lower class never widens modality
  eligibility. If no leg in the pool satisfies the set, the request
  fails closed with a named no-capable-leg error rather than degrading
  to a text-only leg that would silently drop the input.
- **Interaction with `limited`**: per-target context caps (`limited`
  class) are an independent axis — a leg must pass both the capability
  check and its context cap for the request's size; neither substitutes
  for the other.
- **Failover scoping** (supplement §0/§1): failover stays inside the
  request's capability set — a failed visual leg fails over to the next
  visual-capable leg, never to a text-only leg.

## 4. Migration of existing seats

1. **systemone / decision — already migrated** by #13675 (pool purpose +
   designations + checker). It is the worked example and the template:
   declare purpose, designate models with provenance, let the checker
   hold the line. No further work except the coverage pass below.
2. **Cataloguing pass**: run the ingestion diff; designate every routable
   chat model with its models.dev-asserted modalities; hand-mark the gap
   list (Zen-only ids, stealth/free models) with named sources. This is
   data-only — no target, weight, or ordering changes.
3. **VL gap fix**: with Nemotron Super VL designated `visual`, the
   request-side gating makes vision input reach it; no pool move is
   needed or proposed.
4. **Voice seat**: designate gpt-live-1 `voice` + `audio-bidir`; add a
   `voice`-purpose pool only when a consumer exists — the kind lands
   first so the seat is a config addition, not a schema change.
5. **Checker flip**: once the cataloguing pass shows zero undesignated
   routable models, coverage becomes an error, and `serves` declarations
   are added to the provider routes whose traffic is kind-restricted
   (google.* first, mirroring their endpoint descriptors).

## 5. Non-goals and invariants

- No changes to pool membership, weights, ordering, pricing, or the
  ratified queue values; designation data never reorders a pool.
- No new services, catalogs, or config files: everything lives in
  `.opencode/opencode.jsonc` beside the existing policy blocks, enforced
  by the existing checker family.
- Kind/capability data is routing metadata only; it never authorises
  spend, seating, or provider changes by itself.

## 6. Follow-on

Implementation (ingestion script, cataloguing pass, checker coverage
mode + `voice` purpose, router request-side gating) is filed as a
separate issue and linked from #10306; this document is its design basis.
