# Kubernetes Downward API subPath and resourceFieldRef Divisor Linting Rules

Linting-rules record for Pod manifests in this fleet: two Downward
API behaviours are invisible in a manifest review and expensive in
production. A downwardAPI volume mounted with `subPath` stops
receiving updates — the kubelet's atomic symlink swap that refreshes
projected label/annotation files never reaches a subPath mount, so
the container reads the values from Pod start forever, silently.
And a `resourceFieldRef` exposure with the wrong `divisor` reports
CPU or memory limits off by orders of magnitude (a limit of `500m`
exposed with divisor `1` reads as 0 in whole units; a memory limit
exposed with divisor `1Mi` vs `1` differs by 1048576×), which
applications then use for heap sizing and worker counts.

Filed for developing-today/code#25235 (batch 21513-b127, Track F
follow-up; refs #21513, #18437, #20785). Source supplement:
research-supplement-k8s-downward-api-fieldref-resourcefieldref-volume-updates-21513-b127-v1.

## 1. Scope and method

In scope: every Pod spec the repo owns — raw manifests, Helm charts,
kustomize bases/overlays, Nix-rendered manifests, and Pod specs
embedded in operators/controllers in code. Each rule below is
stated as a lint rule with an ID, the exact manifest shape it fires
on, the severity, and the accepted suppressions. Rules run against
rendered manifests (post-templating), because subPath and divisor
values are frequently produced by chart values; linting templates
alone misses the rendered truth. A manifest set with no downwardAPI
use is recorded as "no downwardAPI surface — rules armed, nothing
to fire on", a completed result, not a gap in this record.

## 2. Rule DA-SUBPATH-1: downwardAPI volume mount must not use subPath

- [ ] Fires on: any `volumeMounts[].subPath` (or `subPathExpr`)
      whose `name` refers to a volume whose source is
      `downwardAPI`. Severity: error. Rationale: subPath binds the
      mount to the inode present at container start; the kubelet
      updates downwardAPI files by atomically swapping a symlinked
      directory (`..data`), and a subPath mount never follows the
      swap, so label/annotation changes are invisible until restart.
- [ ] The same check covers `projected` volumes containing a
      `downwardAPI` source: a projected volume mounted with subPath
      freezes every source in the projection, not only the
      downwardAPI items.
- [ ] Accepted suppressions, which must be written at the mount as
      an annotation/comment the linter reads: the field is consumed
      only at process start (e.g. a one-shot init read of
      `metadata.name`), or the value is immutable for the Pod's life
      by construction (name/namespace/UID). "We restart often" is
      not a suppression.
- [ ] The fix the rule message names: mount the downwardAPI volume
      without subPath and reference the file path inside the volume,
      or move the single-file need to an env `fieldRef` exposure
      (which has no update semantics promised either, and is honest
      about it).

## 3. Rule DA-RESREF-1: resourceFieldRef divisor must match the consumer's unit

- [ ] Fires on: any env `valueFrom.resourceFieldRef` (or downwardAPI
      file item with `resourceFieldRef`) whose `divisor` is absent
      (defaults to `1`) while the resource is `limits.cpu` /
      `requests.cpu` — whole-core units silently truncate a
      fractional limit (`500m` → `0`, `1500m` → `1`). Severity:
      error for CPU, warning for memory (where `1` means bytes and
      is at least exact, merely unwieldy).
- [ ] The rule carries the valid divisor sets: CPU — `1`, `1m`
      (millicores); memory — `1`, `1k`, `1M`, `1G`, `1T`, `1P`,
      `1E`, `1Ki`, `1Mi`, `1Gi`, `1Ti`, `1Pi`, `1Ei`. A divisor
      outside the set for the resource (e.g. `1Mi` on CPU) is an
      error in its own right: the API accepts the string and the
      value is meaningless.
- [ ] Where the consuming application's expected unit is discoverable
      in the repo (a documented env contract, a parser in code that
      reads the variable as millicores/MiB), the rule cross-checks
      divisor against it and fires on mismatch with both units
      named. Where the contract is not discoverable, the manifest
      must carry it as a comment at the env entry; absence of a
      stated unit for a resourceFieldRef exposure is a warning.
- [ ] Container-scoped correctness: `resourceFieldRef` without a
      `containerName` reads the first container's resources — the
      rule fires (warning) on any multi-container Pod (including
      init containers) where the exposure lacks `containerName`,
      because the value then depends on container ordering.

## 4. Rule DA-FIELDREF-1 (companion): fieldRef paths are validated

- [ ] Every `fieldRef.fieldPath` in scope is one of the supported
      Downward API fields (`metadata.name`, `metadata.namespace`,
      `metadata.uid`, `metadata.labels['<key>']`,
      `metadata.annotations['<key>']`, `spec.nodeName`,
      `spec.serviceAccountName`, `status.hostIP`, `status.podIP`,
      `status.podIPs`) — anything else (a frequent typo class:
      `status.podIp`, `metadata.labels` without a key) is an error;
      the API rejects some of these only at runtime, after deploy.
- [ ] A label/annotation key referenced by fieldPath that no
      template in the repo ever sets is a warning: the env var will
      be empty in production exactly when it is needed.

## 5. Verdict recording

Each rule run records: manifest set + render command, rule ID,
firing location (file, object, JSON path), severity, suppression if
any. The rules are adopted when they run clean — or with every
firing suppressed per §2/§3 — over the full rendered manifest set;
each unsuppressed firing is a finding filed against the owning
manifest. Non-goals: runtime verification that values update (the
subPath rule exists precisely because that failure is silent), and
linting of non-Downward-API volumes beyond the projected-volume
case in §2.
