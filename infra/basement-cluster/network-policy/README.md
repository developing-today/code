# Basement cluster NetworkPolicy invariants (`#24038`)

Narrow static checker (`check.py`) and manifest contract tests (`test_check.py`)
for Kubernetes `NetworkPolicy` manifests under `manifests/`.

## Checked Invariants

- Every DNS port `53` (`TCP`/`UDP`) egress rule must combine
  `namespaceSelector` (`kubernetes.io/metadata.name: kube-system`) and
  `podSelector` (`k8s-app: kube-dns`) inside a single `NetworkPolicyPeer`
  (Kubernetes ANDs selectors within one peer and ORs separate `to` entries).
- Any namespace labeled `network-policy: default-deny` must include both
  `default-deny-all` and `allow-coredns-egress` policies in the checked
  manifest set.

## Local Usage & Tests

Requires PyYAML (`pyyaml>=6,<7`):

```bash
python3 -m unittest discover -s infra/basement-cluster/network-policy -p 'test_*.py' -v
python3 infra/basement-cluster/network-policy/check.py infra/basement-cluster/network-policy/manifests/*.yaml
```

## CI & Schedule Status

- [`.github/workflows/workflow-lint.yml`](../../../.github/workflows/workflow-lint.yml) runs both commands above (`#24038`).
- Per [`.github/ci-policy.md`](../../../.github/ci-policy.md) (`#6188`), `.github/workflows/workflow-lint.yml`
  is `workflow_dispatch`-only (no `schedule`, `push`, or `pull_request`
  trigger) and is therefore not listed in [`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md)
  Surface 4.
