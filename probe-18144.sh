#!/usr/bin/env bash
# Probe for #18144: which of the 14 files in run 46580916413's shfmt batch
# makes shfmt 3.14.1 exit 1? Run each file individually and report.
set -u
FILES="
.github/scripts/check-ci-policy-agreement.sh
.github/scripts/check-rust-module-reach.sh
.github/scripts/check-rust-module-reach.test.sh
.github/scripts/run-keyring-auto-unlock-test.sh
bin/openchamber-start.sh
nixos/home/laptop-repo-keeper.sh
nixos/home/laptop-repo-keeper.test.sh
nixos/home/oc-password-sync.test.sh
nixos/home/pm-dashboard-backup-copy.test.sh
nixos/home/pm-dashboard-backup-manifest.test.sh
nixos/services/lab-tunnel/tunnel-units.test.sh
pm-stack/queue-bindings-export/install-laptop.sh
scripts/muse/init-ensure.sh
verify-17749.sh
"
for f in $FILES; do
  err="$(nix --extra-experimental-features "nix-command flakes" run nixpkgs#shfmt -- -i 2 -s "$f" 2>&1 >/dev/null)"
  rc=$?
  if [ $rc -ne 0 ]; then
    echo "PROBE_FAIL rc=$rc file=$f"
    echo "PROBE_ERR $f :: $err"
  else
    echo "PROBE_OK file=$f"
  fi
done
echo "PROBE_DONE"
