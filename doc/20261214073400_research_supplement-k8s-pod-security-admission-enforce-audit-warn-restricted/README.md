# Research Supplement: Kubernetes Pod Security Admission (`enforce`, `audit`, `warn`, `restricted`)

- **Batch**: `21513-b148` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F193`-`F195`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement documents Kubernetes built-in [Pod Security Admission](https://kubernetes.io/docs/concepts/security/pod-security-admission/) (GA since v1.25, replacing the removed `PodSecurityPolicy` API) and the three [Pod Security Standards](https://kubernetes.io/docs/concepts/security/pod-security-standards/) (`privileged`, `baseline`, `restricted`), focusing on namespace label semantics, version pinning, dry-run rollouts, and cluster-level exemptions.

## 2. Admission Modes and Namespace Labels (`F193`)

Pod Security Admission evaluates Pods at creation time (and namespace label mutations against existing pods during dry-run/warn) using three independent modes configured via namespace labels:

| Mode      | Namespace Level Label                | Namespace Version Label                      | Effect on Violation                                       |
| --------- | ------------------------------------ | -------------------------------------------- | --------------------------------------------------------- |
| `enforce` | `pod-security.kubernetes.io/enforce` | `pod-security.kubernetes.io/enforce-version` | Rejects pod admission request.                            |
| `audit`   | `pod-security.kubernetes.io/audit`   | `pod-security.kubernetes.io/audit-version`   | Allows pod; adds audit annotation to the API audit event. |
| `warn`    | `pod-security.kubernetes.io/warn`    | `pod-security.kubernetes.io/warn-version`    | Allows pod; returns user-facing HTTP Warning header.      |

- **Independent composition**: A namespace can enforce `baseline` while auditing and warning on `restricted` (`enforce=baseline`, `audit=restricted`, `warn=restricted`), enabling phased hardening without breaking live workloads.
- **Version pinning**: Omitting `*-version` defaults to `latest`. In production clusters, pinning `enforce-version: v1.xx` avoids sudden admission failures during control-plane minor upgrades when new controls are added to `baseline` or `restricted`, while keeping `warn-version: latest` to surface upcoming requirements early.
- **Server-side dry-run**: `kubectl label --dry-run=server --overwrite ns <ns> pod-security.kubernetes.io/enforce=restricted` evaluates existing pods in the namespace and emits warnings listing specific violations before applying the label.

## 3. Profile Progression and OS-Specific Controls (`F194`)

- **Privileged**: Unrestricted policy intended for system and infrastructure workloads (CNI, CSI, monitoring agents).
- **Baseline**: Minimally restrictive policy preventing known privilege escalations (disallows `hostNetwork`, `hostPID`, `hostIPC`, `hostPath`, privileged containers, unsafe `capabilities`, `hostPort`, unsafe sysctls, and non-default `procMount`).
- **Restricted**: Hardened defense-in-depth policy layered on top of `baseline`. Requires:
  - `allowPrivilegeEscalation: false`
  - `capabilities.drop: ["ALL"]` (only `NET_BIND_SERVICE` may be added back)
  - `runAsNonRoot: true` (and `runAsUser` must not be explicitly `0`)
  - `seccompProfile.type` set to `RuntimeDefault` or `Localhost`
  - Restricted volume types only (`configMap`, `csi`, `downwardAPI`, `emptyDir`, `ephemeral`, `persistentVolumeClaim`, `projected`, `secret`).
- **OS-specific relaxation (v1.25+)**: When `pod.spec.os.name` is explicitly set to `windows`, Linux-only `restricted` checks (privilege escalation, seccomp, Linux capabilities) are relaxed automatically.

## 4. Cluster-Level Defaults and Exemptions (`F195`)

Cluster operators configure cluster-wide defaults and exemptions in the API server's `AdmissionConfiguration` (`pod-security.admission.config.k8s.io/v1` `PodSecurityConfiguration`, see [Cluster-Level PSS Tutorial](https://kubernetes.io/docs/tutorials/security/cluster-level-pss/)):

- **Defaults**: Set cluster-wide default `enforce`, `audit`, and `warn` levels and versions for namespaces without explicit labels.
- **Exemptions**: Narrowly scoped by `usernames`, `runtimeClasses`, and `namespaces` (commonly `kube-system`). Workload controllers (e.g., `Deployment`, `DaemonSet`) are evaluated on the pods they create, not just on controller updates; exempting a controller username without auditing pod templates can silently bypass namespace enforcement.

## 5. Actionable Engineering & Lint Takeaways

1. **Require explicit PSA labels on workload namespaces**: Flag namespaces lacking `pod-security.kubernetes.io/enforce` or defaulting to `privileged` outside an explicit system-namespace allowlist.
2. **Enforce version pinning for `enforce`**: Warn when `pod-security.kubernetes.io/enforce` is set without `enforce-version` (implicit `latest`) in clusters undergoing automated minor-version upgrades.
3. **Pair `enforce=baseline` with `warn=restricted` and `audit=restricted`**: Surface `runAsNonRoot`, `capabilities.drop: ["ALL"]`, and `seccompProfile` gaps before tightening enforcement.

## 6. References

- [Kubernetes Documentation: Pod Security Admission](https://kubernetes.io/docs/concepts/security/pod-security-admission/)
- [Kubernetes Documentation: Pod Security Standards](https://kubernetes.io/docs/concepts/security/pod-security-standards/)
- [Kubernetes Documentation: Apply Pod Security Standards at the Cluster Level](https://kubernetes.io/docs/tutorials/security/cluster-level-pss/)
  | Mode | Namespace Level Label | Namespace Version Label | Effect on Violation |
  | --- | --- | --- | --- |
  | `enforce` | `pod-security.kubernetes.io/enforce` | `pod-security.kubernetes.io/enforce-version` | Rejects pod admission request. |
  | `audit` | `pod-security.kubernetes.io/audit` | `pod-security.kubernetes.io/audit-version` | Allows pod; adds audit annotation to the API audit event. |
  | `warn` | `pod-security.kubernetes.io/warn` | `pod-security.kubernetes.io/warn-version` | Allows pod; returns user-facing HTTP Warning header. |
