#!/usr/bin/env bash
# Contract test for check-runtimeclass-admission.sh (#24689):
# sandboxed RuntimeClasses (runsc / kata-*) must carry
# scheduling.nodeSelector and overhead.podFixed cpu+memory.
set -euo pipefail
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY \
  GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_COMMON_DIR
source_script="$(cd "$(dirname "$0")" && pwd)/check-runtimeclass-admission.sh"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/manifests"
git -C "$tmp" init -q -b main

valid() {
  cat >"$tmp/manifests/rc.yaml" <<'YAML'
apiVersion: node.k8s.io/v1
kind: RuntimeClass
metadata:
  name: gvisor
handler: runsc
scheduling:
  nodeSelector:
    sandbox: gvisor
overhead:
  podFixed:
    memory: "120Mi"
    cpu: "250m"
YAML
}

# Valid sandboxed class passes; a non-sandboxed class is out of scope.
valid
cat >>"$tmp/manifests/rc.yaml" <<'YAML'
---
apiVersion: node.k8s.io/v1
kind: RuntimeClass
metadata:
  name: runc
handler: runc
YAML
(cd "$tmp" && bash "$source_script" >/dev/null)

# Missing nodeSelector must fail.
valid
sed -i '/nodeSelector:/,+1d' "$tmp/manifests/rc.yaml"
if (cd "$tmp" && bash "$source_script" >/dev/null 2>&1); then
  echo "unexpected success: RuntimeClass without nodeSelector" >&2
  exit 1
fi

# Missing podFixed memory must fail.
valid
sed -i '/memory:/d' "$tmp/manifests/rc.yaml"
if (cd "$tmp" && bash "$source_script" >/dev/null 2>&1); then
  echo "unexpected success: RuntimeClass without podFixed.memory" >&2
  exit 1
fi

# Kata handler without any overhead must fail.
cat >"$tmp/manifests/rc.yaml" <<'YAML'
apiVersion: node.k8s.io/v1
kind: RuntimeClass
metadata:
  name: kata
handler: kata-qemu
scheduling:
  nodeSelector:
    sandbox: kata
YAML
if (cd "$tmp" && bash "$source_script" >/dev/null 2>&1); then
  echo "unexpected success: kata RuntimeClass without overhead" >&2
  exit 1
fi

# Extra argument is a usage error (exit 2).
if bash "$source_script" extra >/dev/null 2>&1; then
  echo "unexpected success: extra argument" >&2
  exit 1
fi
echo "PASS: check-runtimeclass-admission contract test"
