# Guardrails: Kubernetes Service traffic policies vs node-local blackholing (#27245)

Companion to the research supplement in this directory. Scope:
manifest review checks for `internalTrafficPolicy` and
`externalTrafficPolicy`. Both default to `Cluster`; `Local` is an
opt-in with failure modes that look like random packet loss, so
every `Local` in a manifest carries a justification the reviewer
can check.

## The two policies, precisely

- `spec.internalTrafficPolicy: Local` -- in-cluster traffic to the
  Service is routed only to endpoints on the same node as the client
  pod. If no ready endpoint exists on that node, traffic is dropped
  (blackholed), not forwarded elsewhere.
- `spec.externalTrafficPolicy: Local` -- external traffic arriving
  at a node (NodePort / LoadBalancer) goes only to endpoints on that
  node; the client source IP is preserved (no SNAT), at the cost of
  uneven load distribution and drops on nodes with no ready
  endpoint.
- They are independent fields; setting one says nothing about the
  other. Review each on its own merits.

## internalTrafficPolicy: Local -- allowed shape

- [ ] Backing workload is a DaemonSet (one endpoint per node by
      construction), OR the Service is explicitly node-scoped by
      design (node-local cache, agent, CSI/node plugin) with the
      justification in the manifest PR.
- [ ] Not used with a Deployment/ReplicaSet whose replicas can be
      absent from some nodes: clients on those nodes blackhole while
      the Service looks healthy cluster-wide. This is the canonical
      misuse and a blocking review finding.
- [ ] Clients tolerate the not-ready window during DaemonSet
      rollout: a node whose agent pod is restarting drops internal
      traffic to the Service. If clients cannot tolerate that, they
      need retries with backoff, or the policy stays `Cluster`.
- [ ] `sessionAffinity` is not combined with it without a stated
      reason; affinity plus node-local routing makes endpoint
      selection nearly impossible to reason about during incidents.

## externalTrafficPolicy: Local -- allowed shape

- [ ] The reason is recorded: source-IP preservation, or avoiding an
      extra hop. "Performance" alone is not a reason; measure first.
- [ ] Load balancer health checks target the Service's health-check
      NodePort (`healthCheckNodePort`, explicitly set) so nodes with
      no ready endpoint are removed from rotation instead of
      blackholing their share of traffic. Verify the cloud LB is
      actually configured to use it -- the field existing is not the
      check passing.
- [ ] Replica count and topology spread keep ready endpoints on most
      nodes, or the LB health check above demonstrably drains empty
      nodes. With few replicas, expect skewed load: nodes with two
      endpoints get the same traffic as nodes with one.
- [ ] Readiness probes are strict and fast: with `Local`, a pod that
      is running but not ready still attracts node traffic
      decisions. Probe period/failure threshold are reviewed
      numbers, not defaults copied from another service.
- [ ] Graceful termination: `terminationGracePeriodSeconds` covers
      EndpointSlice propagation plus LB deregistration delay, and
      the app drains in-flight connections on SIGTERM (preStop sleep
      only as a measured stopgap). EndpointSlice updates are not
      instant; terminating pods must keep serving until slices and
      the LB agree they are gone.
- [ ] `externalTrafficPolicy: Local` with `type: ClusterIP` is
      meaningless; flag it as a copy-paste error.

## Review mechanics

- [ ] Manifest lint (CI) flags any `trafficPolicy: Local` field and
      requires the PR to link the justification; new
      DaemonSet-backed internal-Local services pass with the
      workload kind as evidence.
- [ ] Changes to either policy on an existing Service are treated as
      traffic-affecting deploys: rollout during a watched window,
      with per-node endpoint counts checked before and after
      (`kubectl get endpointslices -l kubernetes.io/service-name=...`).
- [ ] Incident runbooks note which Services are `Local`: "works from
      some pods/nodes, drops from others" is the signature, and the
      first check is endpoint presence on the affected node.

## Divergence check

No Kubernetes Service manifests with traffic policies exist in this
repo today, but a policy lint does: `pkgs/idp-provider/src/
etp_local_lint.rs` (#25450) already enforces explicit policy,
topology-spread-or-DaemonSet, and explicit `healthCheckNodePort`
for LoadBalancer `externalTrafficPolicy: Local` -- consistent with
the external-policy section above; the internal-policy and
termination checks here are not yet in that lint. Note
`spec.trafficDistribution` (#24776) is a different field (endpoint
preference hints) and is not covered here. If manifests land,
update this file in the same PR.
