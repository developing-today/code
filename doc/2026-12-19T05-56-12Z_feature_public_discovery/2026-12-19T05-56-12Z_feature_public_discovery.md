# Public service discovery for ID (#28057)

ID peers need to locate public rooms, players, boards, servers and replay providers before they know a host. A typed, operator-declared public selector drives both Mainline lookup and a live request to the resulting Iroh endpoint. Discovery must never walk local worlds, saves, credentials, private graph data or social contacts. Mainline indexes are public and stale records can outlive withdrawal. Require a fresh authenticated response and expire it locally. Keep explicit direct peers separate from all public lookups. Leave content transfer and trust decisions to their respective protocols.

**Verified when** two independently keyed endpoints answer a third client on isolated loopback, only requested active services are visible, stale or invalid responses fail closed and a local Mainline test network resolves an announced selector. A separate deployment receipt is needed to demonstrate external reachability and independent administration.
