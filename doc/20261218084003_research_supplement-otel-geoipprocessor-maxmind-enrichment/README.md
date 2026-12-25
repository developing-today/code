# OpenTelemetry Collector `geoipprocessor`

- **Track / Cells**: Track G (`G448`, `G449`, `G450`)
- **Primary Sources**:
  - OpenTelemetry Collector Contrib Explorer, _GeoIP Processor (`geoipprocessor`)_: https://explorer.opentelemetry.io/collector/components/contrib/geoipprocessor
  - OpenTelemetry Collector Contrib component proposal & SemConv mapping: https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/32663

## Purpose & Pipeline Role

The **`geoipprocessor`** in `opentelemetry-collector-contrib` enriches spans, logs, and metrics with geographic and network metadata (city, country, region, continent, postal code, latitude/longitude, ASN/organization) derived from IP address attributes using local MaxMind databases (such as GeoLite2 City or ASN `.mmdb` files).

### 1. Input Resolution & Graceful Filtering

- **Context and source attribute**: Operates on resource or record/span/datapoint attributes (commonly extracting from `source.address` or a configured IP attribute prepared by an upstream `transformprocessor` / `ParseJSON` stage).
- **Non-routable IP handling**: Private RFC 1918 addresses, loopback addresses, and malformed or non-IP strings (e.g., Unix sockets or hostnames) are skipped gracefully without failing the pipeline or emitting noisy lookup errors.

### 2. Semantic Convention Attribute Output

Enrichment populates OpenTelemetry semantic convention `geo.*` (and network/ASN) attributes on the target telemetry record, including:

- Geographic identity: `geo.continent_code`, `geo.country_iso_code`, `geo.country_name`, `geo.region_iso_code`, `geo.region_name`, `geo.city_name`, `geo.postal_code`.
- Coordinates: `geo.location.lat` and `geo.location.lon`.
- Network metadata (when using ASN/ISP databases): `as.number`, `as.organization.name`.

### 3. Operational Considerations

- **Local MMDB lifecycle**: Because lookups execute in-process against a local `.mmdb` file (`providers.maxmind.database_path`), enrichment adds minimal latency and zero external network dependency per telemetry record, but operators must plan out-of-band `.mmdb` refresh and reload procedures.
- **Pipeline ordering & privacy**: Place `transformprocessor` before `geoipprocessor` to normalize/extract the IP field into `source.address`, and place `redactionprocessor` or attribute deletion _after_ `geoipprocessor` if raw client IP addresses must be stripped after coarse geographic attributes (`geo.country_iso_code`, `geo.city_name`) have been derived.
  - OpenTelemetry Collector Contrib Explorer, *GeoIP Processor (`geoipprocessor`)*: https://explorer.opentelemetry.io/collector/components/contrib/geoipprocessor
- **Pipeline ordering & privacy**: Place `transformprocessor` before `geoipprocessor` to normalize/extract the IP field into `source.address`, and place `redactionprocessor` or attribute deletion *after* `geoipprocessor` if raw client IP addresses must be stripped after coarse geographic attributes (`geo.country_iso_code`, `geo.city_name`) have been derived.
