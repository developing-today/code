# Kubernetes Field Selectors: Operators, Supported Fields, Chaining, and CRD Selectable Fields

- **Batch**: `21513-b319` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F421`-`F423`)
- **Primary Source**: https://kubernetes.io/docs/concepts/overview/working-with-objects/field-selectors/
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Semantics

Field selectors let Kubernetes API clients filter resource lists and watches based on the values of one or more resource fields rather than object labels. In `kubectl`, field selectors are passed via `--field-selector`:

```text
metadata.name=my-service
metadata.namespace!=default
status.phase=Pending
```

An empty field selector (`--field-selector ""`) matches all resources of the requested type. Unlike label selectors, field selectors evaluate structured fields on the object schema itself and are enforced server-side by the API server.

## 2. Supported Fields and Error Behavior

Supported selectable fields depend on the Kubernetes resource type:

- **Universal fields**: Every Kubernetes resource type -- including Custom Resource Definitions (CRDs) -- supports `metadata.name` and `metadata.namespace`.
- **Resource-specific fields**: Built-in resources expose additional indexed fields (for example, `status.phase` or `spec.restartPolicy` on `Pod`).
- **Unsupported field handling**: Passing an unsupported field selector returns a `BadRequest` error from the API server whose message enumerates the fields supported for that resource type.
- **CRD selectable fields**: Custom resources can opt into additional selectable fields beyond `metadata.name` and `metadata.namespace` by declaring `spec.versions[*].selectableFields` in the CustomResourceDefinition manifest.

## 3. Supported Operators

Field selectors support only equality-based operators:

| Operator | Meaning                                  |
| -------- | ---------------------------------------- |
| `=`      | Field value equals target string         |
| `==`     | Exact synonym for `=`                    |
| `!=`     | Field value does not equal target string |

Set-based operators (`in`, `notin`, `exists`) supported by label selectors are **not** supported in field selectors.

## 4. Chained Selectors and Multi-Resource Queries

Multiple field selector expressions can be joined in a comma-separated list. All clauses in a comma-separated selector must match (logical AND):

```sh
kubectl get pods --field-selector status.phase!=Running,spec.restartPolicy=Always
```

Field selectors can also be applied across multiple resource types in a single query, provided every requested resource type supports the referenced fields (such as `metadata.namespace` or `metadata.name`):

```sh
kubectl get statefulsets,services --all-namespaces --field-selector metadata.namespace!=default
```

## 5. Verification Checklist (Static Audit)

- Confirm `metadata.name` and `metadata.namespace` are documented as universally supported across all resource types including CRDs.
- Confirm only `=`, `==`, and `!=` are listed as valid field selector operators (no set-based operators).
- Confirm comma-separated clauses evaluate with logical AND and CRD extensions use `spec.versions[*].selectableFields`.
