#!/usr/bin/env bash
set -u
cd "$(dirname "$0")"
command -v zstd >/dev/null 2>&1 || sudo -n apt-get install -y -qq zstd || echo "PROBE3 no zstd"
id
cp nixos/home/pm-dashboard-backup-copy.test.sh /tmp/gr-copy.test.sh
cp nixos/home/pm-dashboard-backup.sh /tmp/pm-dashboard-backup.sh 2>/dev/null || true
ls nixos/home/ | grep -i dashboard
runuser -u vscode -- env HOME=/home/vscode bash -c 'cd /tmp && timeout 300 bash /tmp/gr-copy.test.sh' 2>&1 | tail -6
echo "PROBE3 rc=${PIPESTATUS[0]}"
