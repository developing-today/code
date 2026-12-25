# Checklist: DaemonSet image and mounts for the OpenTelemetry journaldreceiver (#27242)

Companion to the research supplement in this directory. Scope: the
collector DaemonSet spec that runs `journaldreceiver` on every node.
The receiver shells out to `journalctl`, so the image, the journal
mount, and the host systemd version are one compatibility unit --
review them together, never separately.

## Image

- [ ] Image is the contrib collector distribution (journaldreceiver
      is not in core), pinned by digest, not a floating tag.
- [ ] Image contains `journalctl` (the receiver execs it; a
      distroless image without it fails at start, not at config
      load). Verify in CI by running `journalctl --version` in the
      pinned image.
- [ ] The image's systemd version is recorded next to the pin.
      Journal files are forward-compatible within reason, but a
      journalctl far older than the host systemd can refuse newer
      journal features (e.g. sealed/compact formats) -- see version
      check below.
- [ ] Collector runs as a non-root user that can read the journal:
      either the host `systemd-journal` group GID via
      `supplementalGroups`, or root with a written justification.
      Prefer the group; root DaemonSets need their own review.

## Mounts

- [ ] `/var/log/journal` mounted read-only (`readOnly: true`,
      `hostPath` type `Directory`). The receiver never writes
      there; a writable mount is a finding.
- [ ] `/run/log/journal` also mounted read-only if volatile journals
      matter (hosts without persistent journal storage keep
      everything there; mounting only `/var/log/journal` on such a
      node collects nothing and looks healthy).
- [ ] `/etc/machine-id` mounted read-only: journalctl uses it to pick
      the local machine's journal subdirectory; without it, entries
      can be missed or misattributed after node replacement.
- [ ] No other host paths. In particular no `/run/systemd` socket:
      the receiver reads files, it does not talk to systemd.
- [ ] Checkpoint/state directory (receiver `storage` extension) is a
      node-local volume that survives pod restart but not node loss;
      losing it re-reads from `start_at`, so size the duplicate
      window deliberately (see Filters).

## Filters and volume

- [ ] `units` is an explicit allowlist, or empty with a recorded
      reason. Unfiltered journald on a busy node is a log-volume
      incident waiting for a retry loop.
- [ ] `priority` floor set (e.g. `info`); `debug` only per-incident,
      time-boxed, in a config overlay -- never the fleet default.
- [ ] `start_at: end` for steady state (only new entries);
      `beginning` replays the retained journal on every fresh node
      and must be a deliberate backfill choice with a rate limit
      downstream.
- [ ] Kernel messages: decide explicitly. If the platform already
      ships dmesg elsewhere, exclude to avoid double collection.

## Version compatibility in CI

- [ ] CI job runs the pinned image's `journalctl --version` and
      compares against the oldest and newest host systemd versions
      in the fleet inventory; fail if the image is older than the
      oldest host by more than one major systemd release.
- [ ] CI smoke test: fixture journal directory (committed, generated
      by a known systemd version) mounted into the collector config;
      assert the expected entries arrive at a debug exporter. This
      catches mount-path and unit-filter regressions without a node.
- [ ] Bumping the collector digest re-runs both checks; the PR
      states old and new journalctl versions.

## Rollout and failure modes

- [ ] `maxUnavailable: 1` (or a percentage that is 1 on small
      clusters): a bad config must not blind every node at once.
- [ ] Readiness probe reflects receiver health, not just process up;
      a collector that cannot exec journalctl must not report ready.
- [ ] Alert on zero journal entries per node over a window longer
      than the node's quiet period -- silent collection loss is the
      dominant failure mode (wrong mount, group GID drift, format
      refusal all present as "no data", not errors).
- [ ] Resource limits set from measured journalctl CPU during
      replay, not steady state; the restart-after-outage burst is
      the peak.

## Divergence check

No collector DaemonSet or journaldreceiver config exists in this
repo today (code search: only the two research supplements mention
`journaldreceiver`); this checklist binds the first implementation.
If one lands, update this file in the same PR.
