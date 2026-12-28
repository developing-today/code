# Launchpad Atlas transport

The Store proxy authenticates the Launchpad session before asking the
search door for results. In a private Worker configuration, the optional
service binding below reaches the sibling Worker directly. This avoids
the same-account workers.dev fetch limitation documented by
[pm-search-door](../../pm-search/worker/wrangler.toml).

    "services": [{ "binding": "PM_SEARCH_DOOR_SVC", "service": "pm-search-door" }]

The binding calls only the internal search path. Both transports require
the server-side ATLAS_DOOR_TOKEN with the launchpad:search scope. Neither
forwards the caller's authorization header or session cookie. The door
must still return the authenticated actor's scope and an OK Atlas group.

With no binding, the existing HTTPS provider uses ATLAS_DOOR_URL.
A broken binding, refusal or scope mismatch never retries the query
through that provider. Without a transport or the scoped credential,
the proxy returns 503 and no results. This example leaves deployed
bindings, credentials and build settings unchanged.
