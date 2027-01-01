#!/usr/bin/env bash
# Oracle: the Nix module's literal service contract must package the
# credential wrapper and launcher from repository source, make that
# packaged wrapper the default ExecStart, and pass the launcher path into
# it. This guards against reverting to the historical ~/tools wrapper,
# which ran nightly-backup.sh from the shared mutable checkout (#6581).
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
module="${here}/laptop-backups.nix"
checks=(
  'builtins.readFile ../../pkgs/cold-store-reaper/scripts/nightly-from-main.sh'
  'builtins.readFile ./cold-store-nightly.sh'
  'default = "${coldStoreNightlyPkg}/bin/cold-store-nightly";'
  'COLD_STORE_LAUNCHER=${coldStoreNightlyLauncher}/bin/cold-store-nightly-launcher'
  'reuseUnchangedTurso = lib.mkOption {'
  'lib.optional cfg.coldStoreNightly.reuseUnchangedTurso "TURSO_BACKUP_REUSE_UNCHANGED=1"'
)
for expected in "${checks[@]}"; do
  if ! grep -Fq -- "${expected}" "${module}"; then
    echo "cold-store-nightly: module contract missing: ${expected}" >&2
    exit 1
  fi
done

echo 'cold-store-nightly: packaged origin/main launcher is the default scheduled route'
