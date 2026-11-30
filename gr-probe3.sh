#!/usr/bin/env bash
set -u
cd "$(dirname "$0")"
command -v zstd >/dev/null 2>&1 || sudo -n apt-get install -y -qq zstd || echo "PROBE3 no zstd"
id
runuser -u vscode -- env HOME=/home/vscode timeout 300 bash nixos/home/pm-dashboard-backup-copy.test.sh 2>&1 | tail -6
echo "PROBE3 rc=${PIPESTATUS[0]}"
