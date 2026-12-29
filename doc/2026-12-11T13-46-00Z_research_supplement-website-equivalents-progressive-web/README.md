# Supplement — Bidirectional "Website Equivalents": Structured Ingestion & Progressive Web Serving

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track F record, §4.2 (Bidirectional "Website Equivalents" Architecture) — [`doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md`](../2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md)
- **Cells covered:** `F22`–`F24` (batch `21513-b19`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §5 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track F §4.2 defines two symmetrical bridges between the open web and ID worlds:

- **Direction 1 (Normal Website -> ID App):** Ingesting public web content into clean, capability-safe ID graph entities without fragile brittle HTML scraping whenever structured feeds or metadata exist.
- **Direction 2 (ID App -> Normal Website):** Serving public or capability-gated ID worlds to ordinary web browsers with fast caching, clean semantic HTML, and installable offline shells.

This supplement anchors both directions in five ratified web and IETF standards.

## 2. Direction 1 — structured web ingestion via Atom, JSON Feed & Schema.org (`F22`)

- **Atom Syndication Format (RFC 4287, source S1):** Standardizes stable entry IDs (`<id>`), monotonic `<updated>` timestamps, typed `<content>` (`text`, `html`, `xhtml`), and `<link rel="alternate" | "enclosure">` relations — enabling idempotent Level 6 gatherer ingestion without duplicate graph nodes.
- **JSON Feed v1.1 (source S2):** Mirrors Atom's semantics in clean JSON (`version`, `items[].id`, `content_html`/`content_text`, `attachments`, `authors`, `date_published`, `date_modified`), eliminating XML parser overhead for Roc/Rust gatherer shells.
- **Schema.org / JSON-LD (source S5):** Embeds typed entity graphs (`Article`, `Event`, `Recipe`, `Product`, `Person`) directly inside `<script type="application/ld+json">` blocks on ordinary web pages.
- **Inference for ID:** A tiered website-to-ID importer should check (1) JSON Feed / Atom, (2) Schema.org JSON-LD, and (3) sanitized HTML readability extraction only as a last resort — recording the exact source tier and HTTP `ETag` on every ingested snapshot.

## 3. Direction 2 — progressive web serving via RFC 9111 Caching & W3C Web App Manifest (`F23`)

- **HTTP Caching (RFC 9111, source S3):** Standardizes shared vs. private caches (`Cache-Control: public, max-age=..., immutable` for content-addressed ID blobs vs. `private, no-store` for capability-scoped private world views), conditional revalidation (`ETag` / `If-None-Match` -> `304 Not Modified`), and `Vary` headers for content negotiation.
- **W3C Web Application Manifest (source S4):** Provides a declarative JSON manifest (`name`, `start_url`, `display`, `icons`, `scope`) letting a browser install an ID web-gateway world as a standalone desktop/mobile app icon without app-store gatekeeping.

## 4. Bidirectional serving contract matrix (`F24`)

| Direction         | Content Tier                          | Primary Standard                                       | Cache / Privacy Rule                                                 | Source     |
| :---------------- | :------------------------------------ | :----------------------------------------------------- | :------------------------------------------------------------------- | :--------- |
| **Website -> ID** | Syndicated posts & podcasts           | RFC 4287 Atom / JSON Feed v1.1                         | Conditional `GET` via `ETag`/`If-Modified-Since` in Level 6 gatherer | S1, S2, S3 |
| **Website -> ID** | Structured events / recipes / pages   | Schema.org JSON-LD                                     | Map typed JSON-LD nodes into quarantined external graph entities     | S5         |
| **ID -> Website** | Public content-addressed blobs/assets | RFC 9111 `public, immutable`                           | Serve directly from CDN/edge cache with zero origin hit              | S3         |
| **ID -> Website** | Private capability-scoped world views | Semantic HTML + W3C App Manifest + `private, no-store` | Never cache private capability responses in shared proxies           | S3, S4     |

## 5. Primary sources (all live-verified HTTP 200 on `2026-12-11`)

- **S1:** IETF RFC 4287 — _The Atom Syndication Format_: <https://datatracker.ietf.org/doc/html/rfc4287>
- **S2:** JSON Feed — _Version 1.1 Specification_: <https://www.jsonfeed.org/version/1.1/>
- **S3:** IETF RFC 9111 — _HTTP Caching_: <https://datatracker.ietf.org/doc/html/rfc9111>
- **S4:** W3C — _Web Application Manifest_: <https://www.w3.org/TR/appmanifest/>
- **S5:** Schema.org — _Getting Started with Structured Data_: <https://schema.org/docs/gs.html>
  | Direction | Content Tier | Primary Standard | Cache / Privacy Rule | Source |
  | :--- | :--- | :--- | :--- | :--- |
  | **Website -> ID** | Syndicated posts & podcasts | RFC 4287 Atom / JSON Feed v1.1 | Conditional `GET` via `ETag`/`If-Modified-Since` in Level 6 gatherer | S1, S2, S3 |
  | **Website -> ID** | Structured events / recipes / pages | Schema.org JSON-LD | Map typed JSON-LD nodes into quarantined external graph entities | S5 |
  | **ID -> Website** | Public content-addressed blobs/assets | RFC 9111 `public, immutable` | Serve directly from CDN/edge cache with zero origin hit | S3 |
  | **ID -> Website** | Private capability-scoped world views | Semantic HTML + W3C App Manifest + `private, no-store` | Never cache private capability responses in shared proxies | S3, S4 |
- **S1:** IETF RFC 4287 — _The Atom Syndication Format_: <https://datatracker.ietf.org/doc/html/rfc4287>
- **S2:** JSON Feed — _Version 1.1 Specification_: <https://www.jsonfeed.org/version/1.1/>
- **S3:** IETF RFC 9111 — _HTTP Caching_: <https://datatracker.ietf.org/doc/html/rfc9111>
- **S4:** W3C — _Web Application Manifest_: <https://www.w3.org/TR/appmanifest/>
- **S5:** Schema.org — _Getting Started with Structured Data_: <https://schema.org/docs/gs.html>
