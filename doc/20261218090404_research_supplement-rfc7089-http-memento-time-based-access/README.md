# RFC 7089 -- HTTP Framework for Time-Based Access to Resource States (Memento)

- **Track / Cells**: Track C (`C451`, `C452`, `C453`)
- **Primary Source**: H. Van de Sompel, M. Nelson, and R. Sanderson, _RFC 7089: HTTP Framework for Time-Based Access to Resource States -- Memento_ (Informational, December 2013): https://www.rfc-editor.org/info/rfc7089/

## Architectural Abstractions

RFC 7089 defines **datetime negotiation** over HTTP/HTTPS so clients can navigate from a live web resource to its archived prior states (snapshots) and discover complete archival timelines. It introduces four resource roles:

- **Original Resource (`URI-R`)**: The live resource whose state evolves over time.
- **Memento (`URI-M`)**: A frozen resource encapsulating the state of `URI-R` at a specific archival datetime `T`.
- **TimeGate (`URI-G`)**: A resource supporting HTTP datetime negotiation to select the `URI-M` closest to a client-requested timestamp.
- **TimeMap (`URI-T`)**: A machine-readable list (commonly `application/link-format`) enumerating all known `URI-M` snapshots for `URI-R` along with their archival datetimes.

### 1. HTTP Headers (Section 2.1)

- **`Accept-Datetime`** (request header): Sent by a user agent to a TimeGate (`URI-G`) to express the desired archival timestamp in IMF-fixdate (HTTP-date) format.
- **`Memento-Datetime`** (response header): MUST be returned by every Memento (`URI-M`) to identify the response as a frozen snapshot and state its exact archival datetime (e.g., `Memento-Datetime: Wed, 29 Sep 2010 08:58:15 GMT`).
- **`Vary: accept-datetime`**: MUST be included in TimeGate (`URI-G`) responses that perform datetime negotiation, and **MUST NOT** be included on a distinct Memento (`URI-M`) response (so caches treat `URI-M` as an immutable representation).

### 2. Link Relation Types & Discovery (Section 2.2)

Memento uses HTTP `Link` headers (RFC 5988 / RFC 8288) with dedicated relation types:

- `rel="original"`: Bridges a Memento (`URI-M`), TimeGate (`URI-G`), or TimeMap (`URI-T`) back to the live `URI-R`.
- `rel="timegate"`: Advertised by `URI-R` (or `URI-M`) to point clients to the negotiating `URI-G`.
- `rel="timemap"`: Points to `URI-T` (optionally carrying `type`, `from`, and `until` attributes).
- `rel="memento"`: Links to a `URI-M` and MUST include a `datetime` attribute; may be combined with navigational relations (`first`, `last`, `prev`, `next`).

### 3. Deployment Patterns (Section 4)

RFC 7089 supports multiple deployment topologies: separate `URI-R` and `URI-G` (typical of external web archives), combined `URI-R == URI-G` (versioned wikis/CMSs), fixed resources, and standalone Mementos without a TimeGate.

- **Primary Source**: H. Van de Sompel, M. Nelson, and R. Sanderson, _RFC 7089: HTTP Framework for Time-Based Access to Resource States -- Memento_ (Informational, December 2013): https://www.rfc-editor.org/info/rfc7089/
