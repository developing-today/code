#!/usr/bin/env bash
# Source-only helper. No operator entry point or command-line arguments.
# Sourced by the native Roc platform builds. Zig records its random
# scratch directory in each generated archive member. Rebuild the same
# ordered object sequence with basename-only, deterministic headers.
roc_native_archive() (
  set -euo pipefail
  local archive=${PWD}/$1 tool=${ZIG:?missing Zig} tmp entry name i
  if [[ ${tool} == */* && ${tool} != /* ]]; then tool=${PWD}/${tool}; fi
  tmp=$(mktemp -d)
  tmp=$(cd "${tmp}" && pwd)
  trap 'rm -rf "${tmp}"' EXIT
  cd "${tmp}"
  "${tool}" ar t "${archive}" >members
  [[ -s members ]] || {
    echo "No objects in ${archive}" >&2
    exit 1
  }
  local -a entries=() files=()
  local -A counts=()
  while IFS= read -r entry; do
    name=${entry##*/}
    [[ ${name} =~ ^[A-Za-z0-9_][A-Za-z0-9_.+-]*\.o$ ]] || {
      echo "Expected a native object in ${archive}" >&2
      exit 1
    }
    entries+=("${entry}")
    counts[${name}]=$((${counts[${name}]:-0} + 1))
  done <members
  "${tool}" ar x "${archive}"
  for i in "${!entries[@]}"; do
    entry=${entries[i]}
    name=${entry##*/}
    if [[ ${counts[${name}]} -gt 1 ]]; then
      # musl has two different clone.o objects. Re-read each by full path
      # and preserve both objects in the same order.
      mkdir "${i}"
      "${tool}" ar pP "${archive}" "${entry}" >"${i}/${name}"
      [[ -s ${i}/${name} ]]
      files+=("${i}/${name}")
    else
      [[ -s ${name} ]]
      files+=("${name}")
    fi
  done
  "${tool}" ar qcDs stable.a "${files[@]}"
  mv stable.a "${archive}"
)
