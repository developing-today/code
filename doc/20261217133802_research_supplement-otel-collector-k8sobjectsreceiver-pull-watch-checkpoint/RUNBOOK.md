# Runbook: k8sobjectsreceiver Pull vs Watch, RBAC, and HA Checkpointing

Follow-up to issue #27312, beside the k8sobjectsreceiver supplement
in this directory. Divergence check 2026-12-24: code search found
no Collector configuration using k8sobjectsreceiver in this repo
outside the supplement, so these rules bind the first deployment.

## 1. Choose pull or watch per object, on purpose

- watch mode holds a long-lived WATCH stream and emits change
  events in near real time. Use it for objects where latency
  matters (events, pod lifecycle) and where the event volume is
  bounded. Watch is the mode that needs checkpointing (section 3)
  and the mode that can flood a pipeline on a busy cluster.
- pull mode issues periodic LIST calls (interval default 1h,
  per-object override available). Use it for slow-moving inventory
  (deployments, nodes, CRDs) where an hourly snapshot is the actual
  requirement. Pull has no checkpoint state and no duplicate-event
  problem; its cost is LIST load on the API server, which is real
  at cluster scale.
- Stagger pull objects with initial_delay (must be less than the
  resolved interval) so a Collector restart does not fire every
  LIST in the same second. A restart-aligned thundering herd
  against the API server is a self-inflicted incident.
- Mixing modes for the same resource in one Collector is forbidden
  unless the duplication is the documented point; downstream
  consumers cannot tell a watch event from a pull snapshot row
  without extra labelling.

## 2. RBAC: list and watch are separate verbs

- watch mode needs both list and watch on each resource: the
  initial list establishes the resourceVersion, the watch streams
  from it. Granting watch without list (or the reverse) fails at
  startup or first reconnect, not at apply time, so the manifest
  review must check both verbs explicitly.
- pull mode needs list only. Do not grant watch to a pull-only
  Collector "for later"; unused watch permission on cluster-scoped
  resources is standing blast radius.
- Scope follows namespaces configuration. Cluster-wide collection
  (namespaces unset) requires a ClusterRole; a namespaced
  deployment should use a Role per namespace and say so. The RBAC
  scope and the receiver scope must be reviewed together: a
  ClusterRole behind a namespaced receiver config is over-grant,
  and a Role behind a cluster-wide config is a silent partial
  collection.
- Pin the API group where a resource name exists in more than one
  (events in core v1 vs events.k8s.io/v1 is the standing example).
  Unpinned, the receiver takes the first discovered group, which
  can change across cluster upgrades without any config diff.
- error_mode is an operations decision, not a default to inherit:
  propagate (default) surfaces collection failure as Collector
  failure; ignore logs and continues; silent continues without
  logging. silent is forbidden in production: a receiver that
  collects nothing and says nothing converts an outage into a
  dashboard that looks calm. ignore requires an alert on the log
  line it produces.

## 3. exclude_watch_type and event-volume control

- exclude_watch_type filters ADDED, MODIFIED, DELETED, BOOKMARK,
  and ERROR events. Excluding MODIFIED on high-churn objects is
  often the difference between a usable signal and a pipeline
  denial-of-service; decide per object and record the reason.
- Never exclude ERROR. It is how the watch reports its own failure
  (including resourceVersion-too-old, which triggers a relist);
  filtering it blinds exactly the failure mode section 4 exists
  to handle.
- BOOKMARK events advance the resourceVersion without payload;
  they are what let a quiet watch checkpoint progress. Excluding
  them means a restart replays from an older version. Leave them
  enabled unless volume measurements say otherwise.
- Selectors (label_selector, field_selector, namespaces,
  exclude_namespaces) are volume controls too. Note the trap:
  newly created namespaces matching an exclude regex require a
  Collector restart to take effect, so namespace exclusion is not
  a dynamic safety valve during an incident.

## 4. Leader election and checkpoint storage for HA

Running more than one Collector replica against the same watch
without coordination duplicates every event. The HA shape is:

- k8s_leader_elector extension: exactly one replica is leader and
  runs the watch; others stand by. Leader loss triggers election
  and the new leader resumes from the checkpointed resourceVersion.
- A storage extension persists the processed resourceVersion after
  each watch event, so restart or failover resumes without
  replaying duplicates and without a full relist. Pull-mode
  objects do not use the checkpoint and must not be cited as
  evidence it works.
- Checkpoint storage must survive the Pod and be reachable by the
  next leader, wherever it lands:
  - hostPath / local PV: forbidden for HA. It pins the checkpoint
    to one node; node loss or reschedule elsewhere makes it
    inaccessible and forces replay or relist.
  - ReadWriteOnce block volume: acceptable only for single-replica
    graceful-restart deployments. With multi-node leader election,
    detach/reattach after node failure can stall failover for
    30-90 seconds or more; that stall must be in the availability
    budget if this shape is chosen anyway.
  - Shared or replicated storage (RWX, or a remote storage
    extension): the default for HA. The checkpoint is small; the
    requirement is reachability and durability, not throughput.
- Checkpoint staleness bound: if the stored resourceVersion is
  older than the API server's watch cache retention, resume fails
  with resourceVersion-too-old and the receiver relists. That is
  correct behaviour, but the relist burst and duplicate window
  must be expected in the runbook, not discovered during failover.
- Failover drill is part of acceptance: kill the leader Pod under
  watch load, measure election time, duplicate count, and gap
  count. Zero duplicates and zero gaps is the claim; the drill is
  the evidence.

## 5. Acceptance checklist

- [ ] Per-object mode chosen with reason; pull intervals staggered.
- [ ] RBAC verbs match mode (list+watch vs list); scope matches
      namespaces config; API group pinned where ambiguous.
- [ ] error_mode set deliberately; silent not used.
- [ ] exclude_watch_type decided per object; ERROR never excluded.
- [ ] HA: leader elector on, checkpoint on shared/replicated
      storage, failover drill measured.

Author: Felix lane BZ, 2026-12-24. Refs #27312, #21513, #18437,
#20785.
