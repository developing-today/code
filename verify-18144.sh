#!/usr/bin/env bash
# Verify for #18144: the fixed file parses (bash -n), and the exact treefmt
# shfmt batch invocation from run 46580916413 (all 14 files, -i 2 -s -w)
# now exits 0. -w runs against a scratch copy tree so the checkout is
# only modified if formatting actually changes a file; diffs are shown.
set -u
F=".github/scripts/run-keyring-auto-unlock-test.sh"
bash -n "$F" && echo "VERIFY_BASH_N_OK" || echo "VERIFY_BASH_N_FAIL rc=$?"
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
# shellcheck disable=SC2086
nix --extra-experimental-features "nix-command flakes" run nixpkgs#shfmt -- -i 2 -s -w $FILES
echo "VERIFY_BATCH_RC=$?"
git diff --stat
echo "VERIFY_DONE"
