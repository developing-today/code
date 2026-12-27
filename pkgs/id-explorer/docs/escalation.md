# Mid-run permissions (#32571)

This internal module has no public entry point. The host supplies the
#32570 admission verifier and decision signer, the wallet actor, a pinned
app public key, session identity and the original host policy ceiling.
The ceiling uses exact content refs and `time.tick`. A missing permission
in that ceiling cannot be granted. The user's narrower launch selection
does not replace the host ceiling.

The sole guest input to `request` is a decoded `permission.request` effect
with an id and args containing a scope, positive use cap, absolute expiry
in milliseconds and optional reason and context strings. Never pass host
objects, functions or DOM handles to a guest. A signed no-additional
marker blocks all scopes beyond the launch set before user policy runs.
For eligible scopes outside both declared sets, the host displays its own
warning and sets the signed out-of-ceiling bit.

Keep one `escalationState` per authenticated user across runs and load
persisted permanent denials into it. The defaults allow four requests per
minute per publisher and app, with a five-minute per-scope cooldown after
denial. A duplicate gets pending. Adjacent requests share a static dialog
only if the user's policy explicitly returns `share` for each. Without
a classifier each request has its own decision. A policy can also return
`separate` or `block`.

The host's pause operation suspends the guest and returns a resume
function. The web adapter belongs in the trusted top-level document above
an isolated frame. The host owns the 60-second timeout, the admission
and session abort signals and the choice controls. Call `close` when a
run ends. A standing grant requires an explicit choice. Every accepted
decision goes to private storage as a signed graph record including a
commitment to the admission and no free text from the app. Return its
descriptor ID from `retain` only after durable storage. Treat the returned
grant as evidence for host-side enforcement. A guest echoing its contents
has no authority.

## Private worker integration (#32438)

Only the trusted launch host opts in by supplying `host.escalation` with
`appKey`, shared `state`, `pause`, `prompt`, `retain` and optional policy
controls. The launch policy supplies the wallet signer, identity, verifier
and the original host ceiling. No channel opens for replay. Without this
opt-in the worker continues to refuse permission effects.

The app emits a request in its ABI v1 wants list. The worker settles it in
an effects round and sends one participant-zero result for that request
ID. A subsequent wants list can contain the granted operation. Permission
effects settle serially, with no worker-side batching. The original fuel,
byte, effect and wall budgets include consent and waiting. A timeout or
withdrawal closes the channel and signals the private retention callback.

The launch host tracks each new session or one-off grant privately by
exact object or tick. It charges one use per attempted scalar read,
range window or tick, checks live authorization before starting and
before delivery, and clears the table when the run ends. This profile
refuses standing choices and overlapping launch permissions. The general
decision module retains its explicit standing option for future hosts.

Activation still needs durable private storage and denial restoration,
full user condition evaluation, app key binding, native UI and the
authoring surface. Replay of a permission effect remains unsupported.
