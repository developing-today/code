# Hosted graph editor admission

[Live collaboration](https://github.com/developing-today/code/issues/32507)
uses the existing ID Worker and an authenticated session service. The
native replica knows which session and which service it is connecting to.
Each connection uses one control and one data upgrade. The document and
the browser supply neither a service address nor a bearer credential.

Use the existing front door's bearer, active binding, jurisdiction and
migration checks on both upgrades. Treat both as writes. Require a fresh
registry decision and a dedicated service binding, audience and secret.
Use the existing signed caller context format. Forward only the context,
opaque pair identifier and WebSocket upgrade to a fixed service path.
Do not configure or deploy a public service here. The receiving service
must verify the context, match the admitted identity to the pending pair,
consume each half exactly once and enforce the live session policy.

**Verified when** a real front-door request reaches the bound service with
the expected signed principal on both paths, without caller credentials
or overrides. Unconfigured, unauthenticated, stale, read-only and malformed
requests must reach neither the session service nor the user's object.
Check hosted session behavior separately from activation and deployment.
