# OpenTelemetry Collector `hostmetricsreceiver`: Modular Host System Scraping

- **Track / Cells**: Track G (`G265`, `G266`, `G267`)
- **Batch**: `21513-b202` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Modular Scraper Architecture and Cadence Separation

The OpenTelemetry Collector Contrib **Host Metrics Receiver** (`hostmetricsreceiver`) runs in agent deployments to scrape host-level OS telemetry across independently configurable `scrapers` (`cpu`, `memory`, `disk`, `filesystem`, `network`, `load`, `paging`, `processes`, `process`, and Linux `hardware` via sysfs `hwmon`):

- **Per-metric toggles**: Individual metrics within each scraper can be enabled or disabled under `scrapers.<name>.metrics.<metric>.enabled` to control cardinality (for example, `process` scraper enables only 4 core metrics by default and leaves `process.cpu.utilization` / `process.memory.utilization` opt-in).
- **Split collection intervals**: Operators can declare multiple receiver instances (e.g., `host_metrics` and `host_metrics/disk`) so slower or blocking scrapers like `filesystem` do not delay fast `cpu`/`memory` collection cycles.
- **Entity events**: Can also emit periodic host `EntityState` log events (every 5 minutes by default, tuned via `metadata_collection_interval`).

## 2. Containerized Host Scraping and Operational Pitfalls

- **Bind-mount + `root_path` (Linux)**: When running the Collector inside a container, bind-mount the host filesystem (e.g., `-v /:/hostfs` or `/proc` and `/sys`) and set `root_path: /hostfs`. All `host_metrics` receiver instances in the same Collector must share the same `root_path`. For `hwmon` temperature scraping, mount `/sys` (not just `/sys/class/hwmon`) because `hwmon` entries use relative symlinks into `/sys/devices`.
- **Mount discovery & `autofs` hazard**: Filesystem mounts are discovered first (respecting `include_virtual_filesystems`), then filtered. Because an `autofs` placeholder is treated as a filesystem, scraping it triggers an automount and causes duplicate reporting unless `autofs` is excluded via `exclude_fs_types`.
- **Process permission errors**: Granular flags (`mute_process_name_error`, `mute_process_io_error`, `mute_process_cgroup_error`, `mute_process_exe_error`, `mute_process_user_error`, or `mute_process_all_errors`) suppress expected permission denials when scraping processes owned by other UIDs or container namespaces.

## 3. Primary Sources

- OpenTelemetry Collector Contrib -- `hostmetricsreceiver` README: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/hostmetricsreceiver/README.md
