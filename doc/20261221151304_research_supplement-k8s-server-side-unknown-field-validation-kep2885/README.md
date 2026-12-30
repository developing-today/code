# Kubernetes KEP-2885: Server-Side Unknown Field Validation Research Supplement

- **Batch**: `21513-b496` (`code-producer-seat`)
- **Track / Cells**: Track F (`F658-F660`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [Kubernetes KEP-2885 -- Server Side Unknown Field Validation](https://github.com/kubernetes/enhancements/blob/master/keps/sig-api-machinery/2885-server-side-unknown-field-validation/README.md) (SIG API Machinery)

## 1. Problem Statement & Design Goal

Historically, `kube-apiserver` silently dropped unknown or misspelled fields in JSON/YAML payloads during deserialization, forcing `kubectl` and every other Kubernetes client to download OpenAPI schemas and duplicate client-side validation logic. Client-side validation suffered from version skew, slow bug-fix rollout, and inconsistent coverage across non-`kubectl` clients.

KEP-2885 moves unknown-field and duplicate-field validation onto `kube-apiserver` via an opt-in query parameter so all clients can enforce schema fidelity consistently without duplicating validation logic.

## 2. API Surface (`?fieldValidation=...`) & `kubectl` Modes

KEP-2885 introduces the `fieldValidation` query parameter on `POST` (Create), `PUT` (Update), and `PATCH` (JSON Patch, JSON Merge Patch, Strategic Merge Patch, and Server-Side Apply) requests:

- **`Strict`**: Rejects the request with an error whenever unknown or duplicate fields are present in the payload.
- **`Warn`**: Accepts the request (preserving backward compatibility) while returning validation warnings in HTTP response warning headers.
- **`Ignore`**: Disables server-side unknown-field validation (default for existing clients that do not pass the parameter, avoiding unintended breaking changes or overhead).

`kubectl --validate` maps intent-based values (`strict`/`true`, `warn`, `ignore`/`false`) to server-side `fieldValidation` automatically whenever the connected API server supports it, falling back to client-side validation only on older servers.

## 3. Validation Mechanics & Performance Characteristics

- **Typed & CRD coverage**: The test matrix spans built-in typed objects, CRDs with structural OpenAPI schemas, and untyped/schemaless CRDs across JSON, YAML, and every patch type (using `TypedValue` schema checks for Apply and unknown-field tracking during `mergeMap` for Strategic Merge Patch).
- **Overhead & gating**: KEP-2885 alpha benchmarks measured ~2-5% higher request latency and ~4-8% higher memory usage for JSON/YAML requests when validation is active, with negligible impact on high-frequency system components using Protobuf; when disabled, unknown-field path tracking is bypassed completely.

## 4. References

- Kubernetes Enhancements, SIG API Machinery, KEP-2885: https://github.com/kubernetes/enhancements/blob/master/keps/sig-api-machinery/2885-server-side-unknown-field-validation/README.md
