# OpenTelemetry Collector `hostmetricsreceiver`: Scrapers, `root_path`, and Container Deployment

- **Batch**: `21513-b292` (`Track G`, cells `G385`-`G387`)
- **References**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Source**:
  - https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/hostmetricsreceiver/README.md

## 1. Architecture and Multi-Frequency Splitting

The `hostmetricsreceiver` (deployed when the OpenTelemetry Collector runs as a host agent) scrapes OS-level host metrics across modular scrapers (such as `cpu`, `memory`, `disk`, `filesystem`, `load`, `network`, `paging`, `processes`, `process`, and Linux `hwmon` temperature hardware scraping) and can also emit experimental periodic host `EntityState` events as log records (default `metadata_collection_interval: 5m`).

Because different host subsystems have different scrape costs and failure modes, operators can declare multiple named instances (for example `host_metrics` at `30s` for `cpu`/`memory` and `host_metrics/disk` at `1m` for `disk`/`filesystem`) and wire both into `service.pipelines.metrics.receivers`. Isolating `filesystem` in a separate instance prevents slow or hung mount scrapes from stalling CPU and memory reporting.

## 2. Linux Container Deployment and `root_path`

When running the Collector inside a Linux container, scraping default paths reads the container's namespaces rather than the host. Collecting host metrics requires:

1. **Bind-Mounting the Host Filesystem**: Mount `/` at `/hostfs` (e.g., `-v /:/hostfs`) or mount the required subtrees (`/proc`, `/sys`, `/dev`, `/etc`, `/run`, `/var`). For Linux `hwmon` temperature sensors discovered under `/sys/class/hwmon`, mount the full `/sys` tree rather than only `/sys/class/hwmon`, because `hwmon` entries frequently use relative symlinks into `/sys/devices`.
2. **Configuring `root_path`**: Set `root_path: /hostfs` so `hostmetricsreceiver` reads `proc`, `sys`, `dev`, `etc`, `run`, and `var` under `/hostfs`. If multiple `host_metrics` receiver instances are configured in the same Collector, **all instances MUST share the same `root_path`**.
3. **Granular `gopsutil` Environment Overrides**: Individual paths can be overridden via `HOST_PROC`, `HOST_SYS`, `HOST_DEV`, `HOST_ETC`, `HOST_RUN`, and `HOST_VAR` (each replaces `<root_path>/<dir>` independently and also works without `root_path`).
4. **`HOST_PROC_MOUNTINFO` Caveat**: Used exclusively by the `filesystem` scraper to override the mount table. When set to a non-empty path (such as `/proc/self/mountinfo`), the scraper uses mountpoints verbatim **without** prepending `root_path`; do NOT point `HOST_PROC_MOUNTINFO` at `<root_path>/proc/1/mountinfo`, because leaving it unset already reads the host mount table with `root_path` applied.

## 3. Operational Pitfalls and Filtering

- **`autofs` Mount Triggers**: `autofs` placeholders are treated as filesystems; scraping them can trigger automounts and cause duplicate mountpoint reporting (issue `#53432`). Exclude `autofs` via `exclude_fs_types` on the `filesystem` scraper.
- **Process Scrape Errors**: Set `mute_process_all_errors: true` on the `process` scraper when unprivileged or transient short-lived processes generate noisy permission/missing-PID read errors.
- **Linux `hwmon` Zero Readings & Non-glibc Builds**: Some `hwmon` drivers expose `tempN_input` files containing `0` that are never populated (indistinguishable from 0 C, whereas `ENXIO` sensors are skipped). Additionally, non-glibc Linux builds (`CGO_ENABLED=0`) have known adverse behaviors documented in the receiver README and should be validated per target distro.
- **Metric Filtering**: Pair `hostmetricsreceiver` with `filterprocessor` when only a subset of scraped metrics or attributes is needed downstream.
