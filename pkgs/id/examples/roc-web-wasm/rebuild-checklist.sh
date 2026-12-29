#!/usr/bin/env bash
# Keep the original Checklist entry point and optional output directory.
# ABI reference: ./platform.roc, ./ABI.md, 14 web_* exports, linear memory,
# web_abi_version() -> 1. Does not build the roc-world plaza_* host.
set -euo pipefail
exec bash "$(dirname "${BASH_SOURCE[0]}")/rebuild-owned.sh" checklist "$@"
