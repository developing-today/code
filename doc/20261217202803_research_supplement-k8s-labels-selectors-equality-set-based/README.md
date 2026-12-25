# Kubernetes Labels and Selectors: Syntax, Equality, and Set-Based Matching

- **Track / Cells**: Track F (`F415`-`F417`)
- **Batch**: `21513-b314` (`code-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: <https://kubernetes.io/docs/concepts/overview/working-with-objects/labels/>
- **Companion Source**: <https://kubernetes.io/docs/concepts/overview/working-with-objects/common-labels/>

## 1. Label Data Model and Validation Rules

Labels are key/value pairs attached to Kubernetes objects (such as Pods, Nodes, Services, and Deployments) to specify identifying attributes that are meaningful to users and controllers without implying core semantics to the control plane:

- **Mutability and uniqueness**: Labels can be attached at object creation time and added or modified at any time afterward. Each key must be unique for a given object.
- **Key structure**: A valid label key has an optional DNS subdomain prefix (up to 253 characters, separated by `/`) and a required name segment (1 to 63 characters, starting and ending with `[a-z0-9A-Z]` and containing `-`, `_`, `.`, and alphanumerics). The `kubernetes.io/` and `k8s.io/` prefixes are reserved for Kubernetes core components.
- **Value constraints**: Valid label values must be 63 characters or fewer (and may be empty). Unless empty, a value must begin and end with an alphanumeric character (`[a-z0-9A-Z]`) with dashes (`-`), underscores (`_`), dots (`.`), and alphanumerics between.

## 2. Label Selectors: Equality-Based and Set-Based Requirements

Unlike unique names and UIDs, labels are non-identifying across a cluster; **label selectors** are the core grouping primitive used by clients and controllers to identify sets of objects:

1. **Logical conjunction only**: Multiple requirements separated by commas act as a logical `AND` (`&&`). There is no top-level logical `OR` (`||`) operator between distinct label keys.
2. **Equality-based requirements**: Support `=`, `==` (synonymous with `=`), and `!=` operators (for example, `environment=production,tier!=frontend`). All Kubernetes resources, including `Service` and `ReplicationController`, support equality-based selectors.
3. **Set-based requirements**: Support `in`, `notin`, and `exists` (written as `key` for existence and `!key` for non-existence) -- for example, `environment in (production, qa),tier notin (frontend, backend),partition,!qa`.
4. **Structured API representation**: Newer workload controllers (`Job`, `Deployment`, `ReplicaSet`, `DaemonSet`) express selectors using a `LabelSelector` object containing `matchLabels` (a map of `{key: value}`, equivalent to `In` with a single-element value list) and `matchExpressions` (a list of `{key, operator, values}` where `operator` is `In`, `NotIn`, `Exists`, or `DoesNotExist`). All requirements from both fields are ANDed together.

## 3. CLI, REST API, and Empty-Selector Semantics

- **REST and `kubectl` queries**: Equality-based and set-based requirements can be mixed in a single comma-separated `labelSelector` query parameter or `kubectl get pods -l '...'` flag.
- **Empty selector vs. null selector**: In `LabelSelector` objects, an empty selector (`{}`) matches **every** object, whereas a `null` selector matches **no** objects. For `In` and `NotIn`, the `values` array must be non-empty; for `Exists` and `DoesNotExist`, the `values` array must be empty.

## 4. Relevance to Spec-Gen and Controller Invariants

Validating label syntax and selector evaluation semantics is foundational for Kubernetes API conformance and controller reconciliation:

- Controller generators must enforce strict 63-character name/value limits, DNS-subdomain prefix bounds, and non-empty `values` invariants for `In`/`NotIn` expressions.
- Query planners and admission checks should cover overlapping `matchLabels` + `matchExpressions` conjunctions, empty-value labels (`key=`), and the distinction between `{}` (match all) and `null` (match none).
