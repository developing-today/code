# Research Supplement: RFC 9632 -- Finding and Using Geofeed Data

- **Batch**: `21513-b662` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G874-G876`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: IETF RFC 9632, *Finding and Using Geofeed Data* (Standards Track, August 2024) -- https://www.rfc-editor.org/info/rfc9632/
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`); awaiting integrator review and source-link verification.

## 1. Scope and Specification Summary

RFC 9632 obsoletes RFC 9092 and specifies how to augment Routing Policy Specification Language (RPSL) `inetnum:` and `inet6num:` registry objects to point to RFC 8805 geofeed files, and how consumers should prudently fetch and use those files. Geofeed files associate IP address prefixes with geographic locales using UTF-8 comma-separated values (CSV) rather than HTML or rich-text formats.

Key normative updates from RFC 9092 highlighted in RFC 9632 include:

- **Dedicated `geofeed:` attribute**: Recognizes deployment of the `geofeed:` RPSL attribute while allowing, but discouraging, an `inetnum:` object to carry both `remarks: Geofeed ...` and `geofeed:` attributes simultaneously.
- **Strict UTF-8 CSV format**: Geofeed files MUST be UTF-8 CSV as defined in RFC 8805; when geofeed data are present for an address block, geographic location hints in other registry data should be ignored.
- **Optional formal authentication**: Section 5 formalizes an optional cryptographic signature mechanism for authenticating geofeed data, while explicitly stressing that authentication remains optional and that IP Address Delegation extensions must not use `inherit`.
- **Transport and privacy posture**: Geofeed files are referenced over HTTPS URLs (Section 6), and RFC 9632 documents privacy considerations (Section 7) around bulk collection of fine-grained IP-to-locale mappings, noting that source IP addresses often do not identify individual end users (referencing RFC 6269 Section 14).

## 2. Architectural Relevance to `developing-today/code` (`pkgs/id`)

For `pkgs/id` peer discovery, relay selection, and locality-aware routing metadata:

1. **Non-authoritative locality hints**: Geofeed records bind IP prefixes (typically infrastructure or ISP allocations) to coarse geographic locales, not personal identities. Any `pkgs/id` relay-selection heuristic using IP geolocation should treat geofeed hints as soft latency/region priors rather than identity assertions.
2. **Precedence and parser hygiene**: If `pkgs/id` or auxiliary fleet tooling ingests geofeed CSVs, parsers should enforce strict UTF-8 CSV validation, reject non-CSV payloads, and treat explicit geofeed records as overriding legacy RPSL remarks.
3. **Optional signature verification**: When authenticating geofeed datasets in high-trust relay registries, verify detached signatures per RFC 9632 Section 5 without accepting `inherit` IP delegation extensions.

## 3. Verification and Follow-Up Checklist

- Confirm https://www.rfc-editor.org/info/rfc9632/ resolves and matches the August 2024 Standards Track specification.
- Ensure no forbidden auto-closing issue tokens appear in commit messages or prose.
- Track follow-up evaluation of HTTPS-only geofeed ingestion rules for relay region tagging under `#21513`.
