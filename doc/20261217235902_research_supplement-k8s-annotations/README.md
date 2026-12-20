# Kubernetes Annotations: Non-Identifying Metadata, Key Syntax, Reserved Prefixes, and Contrast with Labels

- **Batch**: `21513-b321` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F424`-`F426`)
- **Primary Source**: https://kubernetes.io/docs/concepts/overview/working-with-objects/annotations/
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose: Non-Identifying Metadata

Kubernetes annotations attach arbitrary **non-identifying metadata** to API objects under `metadata.annotations` as a string-to-string key/value map:

```json
"metadata": {
  "annotations": {
    "key1": "value1",
    "key2": "value2"
  }
}
```

Clients, controllers, libraries, and ecosystem tools read annotations for auxiliary context that does not need selector-based object grouping. Canonical use cases documented by Kubernetes include:

- Fields managed by a declarative configuration layer (distinguishing them from client/server defaults or auto-scaling overrides)
- Build, release, and image provenance (timestamps, release IDs, git branch, PR numbers, image hashes, registry addresses)
- Pointers to logging, monitoring, analytics, or audit repositories
- Client library/tool debugging metadata (name, version, build info) and rollout checkpoints
- Contact/ownership pointers (team website, directory entries) and end-user directives to engage non-standard controller features

## 2. Key Syntax and Reserved Prefixes

Valid annotation keys follow `<prefix>/<name>` where the prefix is optional and the name is required:

| Segment  | Requirement                | Max Length | Character Rules                                                                    |
| -------- | -------------------------- | ---------- | ---------------------------------------------------------------------------------- |
| `prefix` | Optional (followed by `/`) | 253 chars  | Valid DNS subdomain (dot-separated DNS labels)                                     |
| `name`   | Required                   | 63 chars   | Must start and end with alphanumeric `[a-z0-9A-Z]`; internal `-`, `_`, `.` allowed |

- **Unprefixed keys**: Presumed private to the user.
- **Automated components**: Automated system components (`kubectl`, `kube-scheduler`, `kube-apiserver`, `kube-controller-manager`, and third-party controllers) adding annotations to end-user objects MUST specify a prefix to prevent collisions.
- **Reserved prefixes**: `kubernetes.io/` and `k8s.io/` are reserved for Kubernetes core components.

## 3. Annotations vs. Labels

- **Labels** carry identifying metadata with strict value constraints (<= 63 chars, alphanumeric boundaries) so the API server can index and filter objects via label selectors.
- **Annotations** carry larger, structured or unstructured string values (such as JSON blobs, URLs, or tool configs) and cannot be queried with label selectors. Both labels and annotations can coexist on the same object.

## 4. Verification Checklist (Static Audit)

- Confirm `<prefix>/<name>` limits (253-char DNS subdomain prefix, 63-char name) and reserved `kubernetes.io/` and `k8s.io/` prefixes.
- Confirm automated components must specify a prefix while unprefixed keys are presumed private to the user.
- Confirm functional distinction between identifying Labels (selector-queryable) and non-identifying Annotations (arbitrary string values).
