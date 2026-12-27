Unless otherwise noted, all the files in this directory and subdirectories are licensed: `UPL-1.0`
Symbolically linked files and directories obey the license of the original file or directory.

https://raytracing.github.io/

## Scheduled CI Verification

Platform templates under [`pkgs/roc/platforms/rust-basic-cli-template`](platforms/rust-basic-cli-template/README.md) are
exercised nightly by [`.github/workflows/id-roc-game.yml`](../../.github/workflows/id-roc-game.yml) (`id roc game`,
cron `17 7 * * *` — daily at 07:17 UTC, plus `workflow_dispatch`), catalogued
in [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md).
