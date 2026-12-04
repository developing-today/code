#!/usr/bin/env bash
# Export one class-A or class-B Turso database for
# turso-mesh-restic-runner.py. The default is class A. Command line:
# [--class a|b] --db NAME --dump PATH --sqlite PATH. Parse the full
# command before path checks, secrets, subprocesses, network or writes.
set -euo pipefail

usage_error() {
  printf 'turso-mesh-export-one: %s\n' "$1" >&2
  printf 'usage: turso-mesh-export-one.sh [--class a|b] --db NAME --dump PATH --sqlite PATH\n' >&2
  exit 2
}

mesh_class="a"
seen_class=0
db=""
dump=""
sqlite=""
seen_db=0
seen_dump=0
seen_sqlite=0
while (($#)); do
  case "$1" in
  --class)
    ((seen_class == 0)) || usage_error '--class may be supplied only once'
    (($# >= 2)) || usage_error '--class requires a value (a or b)'
    [[ -n $2 && $2 != --* ]] || usage_error '--class requires a value (a or b)'
    mesh_class="$2"
    seen_class=1
    shift 2
    ;;
  --db)
    ((seen_db == 0)) || usage_error '--db may be supplied only once'
    (($# >= 2)) || usage_error '--db requires a value'
    [[ -n $2 && $2 != --* ]] || usage_error '--db requires a value'
    db="$2"
    seen_db=1
    shift 2
    ;;
  --dump)
    ((seen_dump == 0)) || usage_error '--dump may be supplied only once'
    (($# >= 2)) || usage_error '--dump requires a path'
    [[ -n $2 && $2 != --* ]] || usage_error '--dump requires a path'
    dump="$2"
    seen_dump=1
    shift 2
    ;;
  --sqlite)
    ((seen_sqlite == 0)) || usage_error '--sqlite may be supplied only once'
    (($# >= 2)) || usage_error '--sqlite requires a path'
    [[ -n $2 && $2 != --* ]] || usage_error '--sqlite requires a path'
    sqlite="$2"
    seen_sqlite=1
    shift 2
    ;;
  *) usage_error "unexpected argument: $1" ;;
  esac
done

((seen_db == 1)) || usage_error '--db is required'
((seen_dump == 1)) || usage_error '--dump is required'
((seen_sqlite == 1)) || usage_error '--sqlite is required'
case "$mesh_class" in
a)
  case "$db" in
  atlas | fleet-platform | fleet-queue) ;;
  *) usage_error "unsupported class-A database: $db" ;;
  esac
  ;;
b)
  case "$db" in
  atlas | fleet-platform | fleet-queue)
    usage_error "class-B mode cannot export class-A database: $db"
    ;;
  esac
  [[ $db =~ ^[A-Za-z0-9._-]+$ && $db != "." && $db != ".." ]] ||
    usage_error "invalid class-B database name: $db"
  ;;
*) usage_error "--class must be a or b (got $mesh_class)" ;;
esac
[[ $dump != "$sqlite" ]] || usage_error '--dump and --sqlite paths must differ'
for path in "$dump" "$sqlite"; do
  [[ $path == /* && ${path%/*} != "$path" && -d ${path%/*} ]] ||
    usage_error 'output paths must be absolute and their parent directories must exist'
  [[ ! -e $path && ! -L $path ]] || usage_error 'refusing to overwrite an existing output path'
done

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
export TURSO_EXPORT_ONLY="$db"
export TURSO_EXPORT_SQL_OUT="$dump"
export TURSO_EXPORT_SQLITE_OUT="$sqlite"
export TURSO_EXPORT_CLASS="$mesh_class"
# Mesh exports fall back to the paged pipeline read when the
# server keeps cutting /dump (#19455); an explicit 0 turns it off.
export TURSO_PAGED_FALLBACK="${TURSO_PAGED_FALLBACK:-1}"
exec bash "${script_dir}/export-turso.sh"
