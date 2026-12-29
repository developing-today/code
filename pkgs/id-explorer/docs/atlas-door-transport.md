# Launchpad Atlas transport

The Store proxy authenticates the Launchpad session before asking the
search door for results. In a private Worker configuration, the optional
service binding below reaches the sibling Worker directly. This avoids
the same-account workers.dev fetch limitation documented by
[pm-search-door](../../pm-search/worker/wrangler.toml).

    "services": [{ "binding": "PM_SEARCH_DOOR_SVC", "service": "pm-search-door", "entrypoint": "LaunchpadSearch" }]

The binding calls only the internal search path. Both transports require
the server-side ATLAS_DOOR_TOKEN with the launchpad:search scope. Neither
forwards the caller's authorization header or session cookie. The door
must still return the authenticated actor's scope and an OK Atlas group.

With no binding, an independent HTTPS provider can use ATLAS_DOOR_URL.
The public PM endpoint does not accept Launchpad credentials.
A broken binding, refusal or scope mismatch never retries the query
through that provider. Without a transport or the scoped credential,
the proxy returns 503 and no results. This example leaves deployed
bindings, credentials and build settings unchanged.

## Server identity and activation

The named entrypoint identifies the trusted calling service. Bind it
only to the Launchpad Worker that derives its active ID from the catalog
and checks it again before delivering the response. Restrict who can
configure that binding. The entrypoint trusts the bound server to assert
the active identity. A token, request header or body alone cannot select
it. The public PM route keeps its separate PM credentials.

Before activation, retire legacy app caller rows, provision a fresh
server-only caller with the single Launchpad scope, and verify the
Atlas service client has its scoped grant and ceiling under #31062.
The bound service and both scope echoes must be exercised together.
Never infer a graph key from a Launchpad account string or claim
ownership for an unstamped session. Keep the reader disabled until
those checks and the principal mapping are in place.
