# Research Supplement: OpenTelemetry Collector Contrib -- `couchdbreceiver`

- **Batch**: `21513-b400` (Track G, cells `G529-G531`)
- **Primary Sources**:
  - OpenTelemetry Collector Contrib `couchdbreceiver/metadata.yaml`: <https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/couchdbreceiver/metadata.yaml>
  - Go Package Reference (`couchdbreceiver`): <https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/couchdbreceiver>

## 1. Collection Endpoint and Configuration

The `couchdbreceiver` (`type: couchdb`, `class: receiver`, `beta` stability for metrics) polls a CouchDB node via the `/_node/{node-name}/_stats/couchdb` HTTP statistics API. Key optional settings include:

- **`endpoint`**: Target CouchDB URL (default `http://localhost:5984`), with TLS options provided via the collector's `configtls` package.
- **`collection_interval`**: Scrape cadence parsed by Go's `time.ParseDuration` (default `60s`; supports `ns`, `us`, `ms`, `s`, `m`, `h`).

## 2. Resource Attributes and Emitted Metrics

Every scraped metric is tagged with the enabled resource attribute `couchdb.node.name` (`string`). Core default-enabled metrics (`stability: development`) include:

- **Request latency & throughput**: `couchdb.average_request_time` (gauge, `ms`), `couchdb.httpd.bulk_requests` (cumulative sum), `couchdb.httpd.requests` (cumulative sum with `http.method` enum `COPY`, `DELETE`, `GET`, `HEAD`, `OPTIONS`, `POST`, `PUT`), and `couchdb.httpd.responses` (cumulative sum with `http.status_code`).
- **Database & view activity**: `couchdb.database.open` (`{databases}`), `couchdb.database.operations` (`operation` enum `writes`, `reads`), `couchdb.httpd.views` (`temporary_view_reads`, `view_reads`), and `couchdb.file_descriptor.open` (`{files}`).

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the OpenTelemetry URLs resolve.
