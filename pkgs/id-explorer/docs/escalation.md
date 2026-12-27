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

Activation still needs the Roc effect bridge, use accounting and revocation
enforcement on every access, durable private storage and denial restore,
full user condition evaluation, app key binding and native host UI.
The DOM contract test does not establish browser or APK compositor behavior.
