# Checklist — OpenTelemetry Collector `hostmetricsreceiver` as a DaemonSet

- **Issue:** developing-today/code#25939 (source: research batch #21513
  follow-up suggestion 2; refs #18437, #20785).
- **Lane:** Felix 0856-A, 2026-12-15. Claim:
  https://github.com/developing-today/code/issues/25939#issuecomment-7739618189
- **Companion file:** [`example-daemonset.yaml`](./example-daemonset.yaml) —
  a conforming DaemonSet + collector config, validated against every item
  below (see "Validation" at the end).

Run every item before merging any manifest that runs the OpenTelemetry
Collector with the `hostmetrics` receiver as a Kubernetes DaemonSet.

## Checklist

- [ ] **C1 — Exclude `autofs` from the filesystem scraper.**
      Every `hostmetrics` receiver instance that enables the `filesystem`
      scraper sets:

  ```yaml
  scrapers:
    filesystem:
      exclude_fs_types:
        - autofs
  ```

  _Why:_ an autofs mount can block the scrape or trigger automounts on every
  node when the collector walks it; the failure repeats fleet-wide on the
  collection interval and looks like a collector hang, not a config error.

- [ ] **C2 — One consistent `root_path` across all hostmetrics instances.**
      When a config defines more than one hostmetrics instance (`hostmetrics`,
      `hostmetrics/2`, …), every instance sets the _same_ `root_path`, and it
      points at the host root mount — conventionally:

  ```yaml
  root_path: /hostfs
  ```

  with the host `/` mounted at that path in the DaemonSet pod.
  _Why:_ scrapers resolve host paths (`/proc`, `/sys`, mount tables) relative
  to `root_path`. Instances that disagree — or one that silently defaults to
  the container's own `/` — report different hosts' worth of data under the
  same node identity, and the discrepancy only shows up as wrong numbers.

- [ ] **C3 — Mount `/sys` whole when temperature scraping is on.**
      If any scraper reads hardware temperatures (e.g. the `system` scraper's
      `system.cpu.temperature` metric, or any hwmon-derived metric), the
      DaemonSet mounts the host's **`/sys`** (at `<root_path>/sys`), not only
      `/sys/class/hwmon`:

  ```yaml
  volumes:
    - name: host-sys
      hostPath:
        path: /sys
  ```

  _Why:_ hwmon device entries are symlinks into the wider `/sys` device
  tree; mounting only `/sys/class/hwmon` leaves the links dangling inside
  the container, so temperature series silently disappear while the rest of
  host metrics keep flowing.

- [ ] **C4 — Host mounts are read-only.** The host root and `/sys` volumes
      are mounted `readOnly: true` in the collector container; the collector
      never needs to write to them, and a writable host-root mount is a
      node-escape surface.

- [ ] **C5 — The receiver's view matches the mounts.** Each path a scraper
      needs (`/proc`, `/sys`, the mount table) is reachable under `root_path`;
      if a needed path is not under the mounted host root, it is mounted
      explicitly and C2/C3 are re-checked for that path.

## Validation

- **Example manifest:** `example-daemonset.yaml` in this directory was
  checked mechanically against C1–C3 (both `hostmetrics` instances carry
  `root_path: /hostfs`; the `filesystem` scraper carries
  `exclude_fs_types: [autofs]`; the DaemonSet mounts host `/sys` whole and
  the example enables `system.cpu.temperature`). The verification command
  and its output are recorded on #25939.
- **In-repo manifests:** a repo-wide search on 2026-12-15 found **no**
  existing DaemonSet or collector manifest using `hostmetricsreceiver` /
  `host_metrics` in this repo, so there is no in-repo manifest to fix and no
  follow-up to file; the first manifest added later is validated against
  this checklist at review time.
