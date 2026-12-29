# Research Supplement: Kubernetes KEP-3104 -- `kuberc` User Preferences

- Batch: `21513-b557` (Track F, items `F739-F741`)
- Tracking: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Sources:
  - Kubernetes Enhancement Proposal 3104 (SIG CLI): `https://www.kubernetes.dev/resources/keps/3104/`
  - Kubernetes v1.38 Release Announcement (Dec 16, 2026): `https://kubernetes.io/blog/2026/12/16/kubernetes-v1-38-release/`
  - Kubernetes Enhancements Issue #3104: `https://github.com/kubernetes/enhancements/issues/3104`

## 1. Motivation and Graduation Lifecycle

Historically, `kubeconfig` mixed cluster endpoints and credentials with an underutilized `preferences` field. Because operators frequently switch across multiple `--kubeconfig` files or `$KUBECONFIG` paths (and newly provisioned clusters overwrite or emit fresh kubeconfigs), storing personal CLI defaults inside `kubeconfig` proved brittle. At the same time, `kubectl` maintains strict backwards compatibility so CI scripts are never broken by interactive defaults.

KEP-3104 introduces an optional, versioned **`~/.kube/kuberc`** file dedicated exclusively to per-client user preferences, cleanly decoupled from cluster credentials:

- **Alpha**: Kubernetes v1.33 (`v1alpha1`)
- **Beta**: Kubernetes v1.34 (`v1beta1`, enabled by default; `kubeconfig` `preferences` deprecated)
- **Stable (GA)**: Kubernetes v1.38 (`kubectl.config.k8s.io/v1`; `v1alpha1` and `v1beta1` remain readable as deprecated versions)

## 2. Core Capabilities

1. **Command Aliases**: Users can define custom `kubectl` command aliases in `kuberc` that apply consistently regardless of which `--kubeconfig` or `$KUBECONFIG` is active.
2. **Default Flag Values**: Users can set default flags per command (such as interactive delete confirmation, server-side apply, or output format). Flags typed explicitly on the command line always take precedence over `kuberc` defaults.
3. **Credential Plugin Allowlist Policy**: `kuberc` lets users restrict which `client-go` exec credential plugin binaries `kubectl` is permitted to execute, mitigating malicious or untrusted `kubeconfig` exec hooks. In Stable `v1`, allowlist entries use `command` (the deprecated `name` alias from v1.36 was removed).
4. **Management Subcommand and Opt-Out**: `kubectl kuberc` views and edits the file directly. CI pipelines or scripts can explicitly disable `kuberc` loading via `KUBECTL_KUBERC=false` or `KUBERC=off`.

## 3. Security and Automation Impact

- **Untrusted `kubeconfig` Hardening**: Enforcing a credential-plugin allowlist in `kuberc` prevents a tampered cluster `kubeconfig` from executing arbitrary local binaries during `kubectl` authentication.
- **Deterministic CI/CD Hygiene**: Because `kuberc` is opt-in and can be disabled via `KUBERC=off`, human operators can adopt safer interactive defaults locally without introducing prompt hangs or flag drift into automated cluster pipelines.

## 4. Engineering Relevance for `developing-today/code`

- **Fleet Operator Workstations**: Developers operating multiple `fleet` clusters can standardize a `kubectl.config.k8s.io/v1` `kuberc` profile with credential-plugin allowlists (`command` entries) and safe defaults while passing `KUBERC=off` in repo automation wrappers.
