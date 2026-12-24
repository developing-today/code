#!/usr/bin/env bash
# Retirement gate for local proxies and model providers (#5610).
#
# When retiring a provider door, systemd unit, or proxy component,
# this gate verifies that no active references to that provider ID
# remain in OpenCode configuration files (repo tracked config,
# user deployed config, and runtime state configs).
#
# "Active" means a configuration value: JSONC comments (// line and
# /* */ block) are stripped before searching, so retirement history
# recorded in comments does not block a retirement whose real
# references are gone (PR #7679 Codex finding 4506184819).
#
# Matching is by provider identity, not arbitrary substring: a
# reference is a quoted provider key ("<id>": ...) or a model
# reference ("<id>/<model>"). An ID that is merely a substring of an
# unrelated provider, package, or model name (retiring "opencode"
# while "opencode-route/workhorse" exists) does not block
# (PR #7679 Codex finding 4506371633).
#
# Entries in a "disabled_providers" array are tombstones, not active
# references: the tracked config REQUIRES that already-retired
# providers stay listed there, because removing an entry reactivates
# the provider through the catalog. Those entries are blanked before
# searching (PR #7679 Codex finding 4506484591).
#
# Usage:
#   scripts/check-provider-retirement-gate.sh [options] <provider-id> [provider-id...]
#   scripts/check-provider-retirement-gate.sh --check-config-drift [drift-options]
#
# Argument contract (#3352): every flag, value option, and positional
# is declared and strictly parsed before reading any config or file;
# unknown flags, stray positionals, `--opt=value`, empty/missing option
# values, and `--help` combined with any other argument exit 2.
#
# Options:
#   --config <path>        Explicit config file to check (may be repeated).
#   --allow-empty          Succeed even if no config files exist on disk.
#   --check-config-drift   Audit config/gatherer drift instead of checking
#                          named providers: fail (exit 1) if any entry in
#                          top-level "disabled_providers" is unconditionally
#                          polled in gather-quota.ts EXPLICIT_ASK_PROVIDERS
#                          without an EXPLICIT_ASK_DISABLE_GATES env gate
#                          (verified set to =1 in quota-gatherer.service when
#                          present) or a `// retirement-gate: override <id>`
#                          comment; warn (exit 1 with --strict-warnings) if a
#                          Do-NOT-re-enable / ToS-ban comment references a
#                          provider absent from "disabled_providers".
#   --gatherer <path>      Override gather-quota.ts path (drift mode only).
#   --systemd-unit <path>  Override quota-gatherer.service path (drift mode only).
#   --strict-warnings      Treat drift-mode warnings as failures (exit 1).
#   -h, --help             Show this help message.
#
# Exit codes:
#   0: No references found / no drift errors (safe)
#   1: Active references exist or drift errors found (BLOCKED)
#   2: Usage error / missing files / a config that could not be searched
#      (fail closed: an unreadable config is never "no references")
set -euo pipefail

usage() {
  cat <<'EOF'
Usage:
  scripts/check-provider-retirement-gate.sh [options] <provider-id> [provider-id...]
  scripts/check-provider-retirement-gate.sh --check-config-drift [drift-options]

Check that no configuration references remain for a provider before retiring its
service unit, proxy script, or network port (#5610), or audit config/gatherer
drift across disabled_providers and EXPLICIT_ASK_PROVIDERS.

Options:
  --config <path>        Explicit config file to check (can be specified multiple times).
  --allow-empty          Exit 0 if no config files exist on disk.
  --check-config-drift   Audit disabled_providers vs gather-quota.ts and ToS comments.
  --gatherer <path>      Path to gather-quota.ts (default: pm-stack/aggregator/scripts/gather-quota.ts).
  --systemd-unit <path>  Path to quota-gatherer.service (default: pm-stack/aggregator/systemd/quota-gatherer.service).
  --strict-warnings      Fail (exit 1) on drift-mode warnings as well as errors.
  -h, --help             Show this help message.

Exit codes:
  0: Safe to retire / no drift errors.
  1: Retirement BLOCKED / config drift error found.
  2: Configuration error or invalid usage (including a config file that
     could not be read/searched — the gate fails closed).
EOF
}

# Strip JSONC comments from a config file, writing the result to stdout.
# Comment characters are replaced with spaces (newlines preserved) so
# line numbers in the output still match the source file. String
# literals are passed through untouched, including // and /* sequences
# inside them. Returns non-zero when the file cannot be read, or when a
# block comment is still open at end of input: an unterminated comment
# would blank the rest of the file and hide any references in it, so
# the strip fails and the caller fails closed (PR #7679 CodeRabbit
# finding 4506377624).
strip_jsonc_comments() {
  awk '
    BEGIN { in_str = 0; in_block = 0; esc = 0 }
    {
      out = ""
      n = length($0)
      for (i = 1; i <= n; i++) {
        c = substr($0, i, 1); d = substr($0, i + 1, 1)
        if (in_block) {
          if (c == "*" && d == "/") { in_block = 0; out = out "  "; i++ }
          else { out = out " " }
          continue
        }
        if (in_str) {
          out = out c
          if (esc) { esc = 0 }
          else if (c == "\\") { esc = 1 }
          else if (c == "\"") { in_str = 0 }
          continue
        }
        if (c == "\"") { in_str = 1; out = out c; continue }
        if (c == "/" && d == "/") {
          for (j = i; j <= n; j++) out = out " "
          i = n
          break
        }
        if (c == "/" && d == "*") { in_block = 1; out = out "  "; i++; continue }
        out = out c
      }
      print out
    }
    END { if (in_block) exit 1 }' "$1"
}

# Blank the entries of the top-level "disabled_providers" array in a
# comment-stripped config, preserving line numbers: a tombstone entry
# suppresses a retired provider, it does not use it.
strip_disabled_providers() {
  awk '
    BEGIN { in_str = 0; esc = 0; awaiting_colon = 0; awaiting_bracket = 0; in_disabled = 0; depth = 0; objdepth = 0; str = "" }
    {
      out = ""
      n = length($0)
      for (i = 1; i <= n; i++) {
        c = substr($0, i, 1)
        if (in_disabled) {
          out = out " "
          if (in_str) {
            if (esc) { esc = 0 }
            else if (c == "\\") { esc = 1 }
            else if (c == "\"") { in_str = 0 }
            continue
          }
          if (c == "\"") { in_str = 1; esc = 0; continue }
          if (c == "[") { depth++; continue }
          if (c == "]") { depth--; if (depth == 0) { in_disabled = 0 } continue }
          continue
        }
        if (awaiting_colon) {
          if (c == " " || c == "\t") { out = out c; continue }
          if (c == ":") { awaiting_colon = 0; awaiting_bracket = 1; out = out c; continue }
          awaiting_colon = 0
        }
        if (awaiting_bracket) {
          if (c == " " || c == "\t") { out = out c; continue }
          if (c == "[") { awaiting_bracket = 0; in_disabled = 1; depth = 1; out = out " "; continue }
          awaiting_bracket = 0
        }
        if (in_str) {
          out = out c
          if (esc) { esc = 0 }
          else if (c == "\\") { esc = 1 }
          else if (c == "\"") { in_str = 0; if (str == "disabled_providers" && objdepth == 1) { awaiting_colon = 1 } str = "" }
          else { str = str c }
          continue
        }
        if (c == "\"") { in_str = 1; esc = 0; str = ""; out = out c; continue }
        if (c == "{") { objdepth++ }
        if (c == "}") { objdepth-- }
        out = out c
      }
      print out
    }' "$1"
}

# Extract entries (one per line) from the top-level "disabled_providers"
# array of a comment-stripped JSONC config.
extract_disabled_providers() {
  awk '
    BEGIN { in_str = 0; esc = 0; awaiting_colon = 0; awaiting_bracket = 0; in_disabled = 0; depth = 0; objdepth = 0; str = "" }
    {
      n = length($0)
      for (i = 1; i <= n; i++) {
        c = substr($0, i, 1)
        if (in_disabled) {
          if (in_str) {
            if (esc) { str = str c; esc = 0 }
            else if (c == "\\") { esc = 1 }
            else if (c == "\"") { in_str = 0; if (depth == 1 && str != "") print str; str = "" }
            else { str = str c }
            continue
          }
          if (c == "\"") { in_str = 1; esc = 0; str = ""; continue }
          if (c == "[") { depth++; continue }
          if (c == "]") { depth--; if (depth == 0) { in_disabled = 0 } continue }
          continue
        }
        if (awaiting_colon) {
          if (c == " " || c == "\t") continue
          if (c == ":") { awaiting_colon = 0; awaiting_bracket = 1; continue }
          awaiting_colon = 0
        }
        if (awaiting_bracket) {
          if (c == " " || c == "\t") continue
          if (c == "[") { awaiting_bracket = 0; in_disabled = 1; depth = 1; continue }
          awaiting_bracket = 0
        }
        if (in_str) {
          if (esc) { esc = 0 }
          else if (c == "\\") { esc = 1 }
          else if (c == "\"") { in_str = 0; if (str == "disabled_providers" && objdepth == 1) { awaiting_colon = 1 } str = "" }
          else { str = str c }
          continue
        }
        if (c == "\"") { in_str = 1; esc = 0; str = ""; continue }
        if (c == "{") { objdepth++ }
        if (c == "}") { objdepth-- }
      }
    }' "$1"
}

# Extract string entries from `const EXPLICIT_ASK_PROVIDERS = [ ... ]` in
# a comment-stripped gather-quota.ts file. Fails non-zero if the array
# declaration is missing or unterminated (fail closed).
extract_explicit_ask_providers() {
  awk '
    { buf = buf $0 "\n" }
    END {
      if (!match(buf, /const[ \t]+EXPLICIT_ASK_PROVIDERS([^=]*)=[ \t]*\[/)) exit 1
      rest = substr(buf, RSTART + RLENGTH)
      close_idx = index(rest, "]")
      if (close_idx == 0) exit 1
      body = substr(rest, 1, close_idx - 1)
      while (match(body, /"[^"]+"/)) {
        item = substr(body, RSTART + 1, RLENGTH - 2)
        if (item != "") print item
        body = substr(body, RSTART + RLENGTH)
      }
    }' "$1"
}

# Extract `provider<TAB>ENV_VAR` pairs from
# `const EXPLICIT_ASK_DISABLE_GATES ... = { ... }` in a comment-stripped
# gather-quota.ts file. Prints nothing if the map is absent.
extract_explicit_ask_gates() {
  awk '
    { buf = buf $0 "\n" }
    END {
      if (!match(buf, /const[ \t]+EXPLICIT_ASK_DISABLE_GATES[^=]*=[ \t]*\{/)) exit 0
      rest = substr(buf, RSTART + RLENGTH)
      close_idx = index(rest, "}")
      if (close_idx == 0) exit 1
      body = substr(rest, 1, close_idx - 1)
      while (match(body, /("[^"]+"|[A-Za-z0-9_.-]+)[ \t]*:[ \t]*"[A-Za-z_][A-Za-z0-9_]*"/)) {
        pair = substr(body, RSTART, RLENGTH)
        body = substr(body, RSTART + RLENGTH)
        colon = index(pair, ":")
        key = substr(pair, 1, colon - 1)
        val = substr(pair, colon + 1)
        gsub(/^[ \t"]+|[ \t"]+$/, "", key)
        gsub(/^[ \t"]+|[ \t"]+$/, "", val)
        if (key != "" && val != "") print key "\t" val
      }
    }' "$1"
}

# Extract explicit override annotations of the form:
#   // retirement-gate: override <provider-id>
extract_explicit_ask_overrides() {
  awk '
    match($0, /\/\/[ \t]*retirement-gate:[ \t]*override[ \t]+[A-Za-z0-9_.:-]+/) {
      s = substr($0, RSTART, RLENGTH)
      sub(/^.*override[ \t]+/, "", s)
      print s
    }' "$1"
}

# Extract ENV variable names set to `1` via active `Environment=VAR=1`
# lines in a systemd unit file.
extract_systemd_env_ones() {
  awk '
    /^[ \t]*[#;]/ { next }
    /^[ \t]*Environment[ \t]*=/ {
      line = $0
      sub(/^[ \t]*Environment[ \t]*=[ \t]*/, "", line)
      while (match(line, /"?[A-Za-z_][A-Za-z0-9_]*=1"?([ \t]|$)/)) {
        tok = substr(line, RSTART, RLENGTH)
        line = substr(line, RSTART + RLENGTH)
        gsub(/^[ \t"]+|[ \t"]+$/, "", tok)
        sub(/=1$/, "", tok)
        print tok
      }
    }' "$1"
}

# Scan comment paragraphs in a raw JSONC config for permanent /
# Do-NOT-re-enable / Terms-of-Service ban warnings whose subject provider
# is absent from disabled_providers. Emits `<start>-<end>\t<provider>\t<hit>`.
find_tos_warnings() {
  local raw_cfg="$1"
  local disabled_file="$2"
  awk -v disabled_file="$disabled_file" '
    function load_disabled(    line) {
      while ((getline line < disabled_file) > 0) {
        if (line != "") disabled[line] = 1
      }
      close(disabled_file)
    }
    function is_warning_text(t) {
      return (t ~ /do not re-enable/ || t ~ /terms of service/ || t ~ /banned account/ || t ~ /disable is permanent/ || t ~ /permanently disabled/)
    }
    function emit(pid, sline, eline, reason) {
      if (pid == "" || (pid in disabled) || (pid in seen)) return
      seen[pid] = 1
      print sline "-" eline "\t" pid "\t" reason
    }
    function flush_para(    low, head_low, s, rest, pid) {
      if (!in_para) return
      low = tolower(para_text)
      head_low = tolower(para_head)
      if (is_warning_text(low)) {
        # Only attribute the paragraph to quoted provider IDs on its
        # opening line when that header is not a removal ("LEAVES the list").
        if (head_low !~ /(^|[^a-z0-9_-])(leave|leaves|left|removed|re-enabled|restored)([^a-z0-9_-]|$)/) {
          rest = para_head
          while (match(rest, /"[A-Za-z0-9_.-]+"/)) {
            pid = substr(rest, RSTART + 1, RLENGTH - 2)
            rest = substr(rest, RSTART + RLENGTH)
            if (pid != "" && pid != "disabled_providers") {
              emit(pid, para_start, para_end, "comment paragraph carries Do-NOT-re-enable/ToS warning")
            }
          }
        }
        # Also catch explicit inline clauses like `_antigravity stays: banned account`
        rest = low
        while (match(rest, /(_[a-z0-9][a-z0-9._-]*|[a-z0-9][a-z0-9._-]*)[ \t]+stays:[ \t]+banned account/)) {
          pid = substr(rest, RSTART, RLENGTH)
          rest = substr(rest, RSTART + RLENGTH)
          sub(/[ \t]+stays:.*$/, "", pid)
          emit(pid, para_start, para_end, "inline banned-account note")
        }
      }
      in_para = 0; para_head = ""; para_text = ""; para_start = 0; para_end = 0
    }
    BEGIN { load_disabled(); in_para = 0; para_head = ""; para_text = ""; para_start = 0; para_end = 0 }
    {
      if ($0 ~ /^[ \t]*\/\//) {
        c = $0
        sub(/^[ \t]*\/\/[ \t]?/, "", c)
        # Split paragraphs on date-stamped comment headers (e.g. `2026-11-14 ...`)
        if (in_para && c ~ /^[0-9]{4}-[0-9]{2}-[0-9]{2}([^0-9]|$)/) {
          flush_para()
        }
        if (!in_para) {
          in_para = 1
          para_start = NR
          para_head = c
          para_text = c
        } else {
          para_text = para_text " " c
        }
        para_end = NR
      } else {
        flush_para()
      }
    }
    END { flush_para() }' "$raw_cfg"
}

# Resolve symlinks before anchoring (#23949): dirname of the
# invocation path is the symlink's tree, not this script's tree, so a
# symlinked invocation would use the wrong tree.
script_path="$(readlink -f "${BASH_SOURCE[0]}")" || script_path=""
if [[ -z $script_path ]]; then
  echo "::error::check-provider-retirement-gate: cannot resolve script path: ${BASH_SOURCE[0]}" >&2
  exit 2
fi
repo_root="$(cd "$(dirname "$script_path")/.." && pwd)"

configs=()
providers=()
allow_empty=0
check_config_drift=0
strict_warnings=0
gatherer_path=""
gatherer_explicit=0
systemd_unit_path=""
systemd_unit_explicit=0

while [[ $# -gt 0 ]]; do
  case "$1" in
  --config)
    if [[ $# -lt 2 || -z $2 ]]; then
      echo "::error::--config requires a non-empty file path." >&2
      exit 2
    fi
    configs+=("$2")
    shift 2
    ;;
  --allow-empty)
    allow_empty=1
    shift
    ;;
  --check-config-drift)
    check_config_drift=1
    shift
    ;;
  --gatherer)
    if [[ $# -lt 2 || -z $2 ]]; then
      echo "::error::--gatherer requires a non-empty file path." >&2
      exit 2
    fi
    if [[ $gatherer_explicit -eq 1 ]]; then
      echo "::error::--gatherer may only be specified once." >&2
      exit 2
    fi
    gatherer_path="$2"
    gatherer_explicit=1
    shift 2
    ;;
  --systemd-unit)
    if [[ $# -lt 2 || -z $2 ]]; then
      echo "::error::--systemd-unit requires a non-empty file path." >&2
      exit 2
    fi
    if [[ $systemd_unit_explicit -eq 1 ]]; then
      echo "::error::--systemd-unit may only be specified once." >&2
      exit 2
    fi
    systemd_unit_path="$2"
    systemd_unit_explicit=1
    shift 2
    ;;
  --strict-warnings)
    strict_warnings=1
    shift
    ;;
  -h | --help)
    # Help must be the whole command line (#23808, #23807): remaining
    # $# alone misses `provider --help`, where help is last.
    if [[ $# -ne 1 || ${#providers[@]} -ne 0 || ${#configs[@]} -ne 0 || $allow_empty -ne 0 || $check_config_drift -ne 0 || $strict_warnings -ne 0 || $gatherer_explicit -ne 0 || $systemd_unit_explicit -ne 0 ]]; then
      echo "::error::--help takes no other arguments." >&2
      usage >&2
      exit 2
    fi
    usage
    exit 0
    ;;
  -*)
    echo "::error::Unknown option: $1" >&2
    usage >&2
    exit 2
    ;;
  *)
    providers+=("$1")
    shift
    ;;
  esac
done

if [[ $check_config_drift -eq 1 ]]; then
  if [[ ${#providers[@]} -ne 0 ]]; then
    echo "::error::--check-config-drift does not accept positional provider IDs: ${providers[*]}" >&2
    usage >&2
    exit 2
  fi
else
  if [[ $gatherer_explicit -eq 1 || $systemd_unit_explicit -eq 1 || $strict_warnings -eq 1 ]]; then
    echo "::error::--gatherer, --systemd-unit, and --strict-warnings require --check-config-drift." >&2
    usage >&2
    exit 2
  fi
  if [[ ${#providers[@]} -eq 0 ]]; then
    echo "::error::At least one provider ID must be specified." >&2
    usage >&2
    exit 2
  fi
  for provider in "${providers[@]}"; do
    if [[ -z $provider ]]; then
      echo "::error::Provider IDs must not be empty." >&2
      usage >&2
      exit 2
    fi
  done
fi

# Resolve candidate configs if none explicitly specified
resolved_configs=()
if [[ ${#configs[@]} -gt 0 ]]; then
  for cfg in "${configs[@]}"; do
    if [[ ! -f $cfg ]]; then
      echo "::error::Specified config file does not exist: $cfg" >&2
      exit 2
    fi
    # Dedup explicit configs (#23808): searching the same file twice
    # inflates the violation count.
    already=0
    for existing in "${resolved_configs[@]}"; do
      if [[ $existing == "$cfg" ]]; then
        already=1
        break
      fi
    done
    if [[ $already -eq 0 ]]; then
      resolved_configs+=("$cfg")
    fi
  done
else
  # Explicitly-empty XDG/HOME must fail closed, not silently default
  # via ${VAR:-...} and steer the gate away from the named location
  # (#23808).
  for var in XDG_CONFIG_HOME XDG_DATA_HOME XDG_STATE_HOME HOME; do
    if [[ -v $var && -z ${!var} ]]; then
      echo "::error::$var is explicitly empty; refusing to default the config search path." >&2
      exit 2
    fi
  done
  if [[ -z ${HOME:-} ]]; then
    echo "::error::HOME is unset; cannot resolve default config paths." >&2
    exit 2
  fi
  # Default paths checked for OpenCode configurations
  default_candidates=(
    "$repo_root/.opencode/opencode.jsonc"
    "${XDG_CONFIG_HOME:-$HOME/.config}/opencode/opencode.jsonc"
    "${XDG_DATA_HOME:-$HOME/.local/share}/opencode/opencode.jsonc"
    "${XDG_STATE_HOME:-$HOME/.local/state}/opencode/opencode-runtime.jsonc"
    # The deployed standing server's runtime overlay lives at a FIXED
    # location (home/common/default.nix sets OPENCODE_CONFIG to
    # %h/.local/state/opencode/opencode-runtime.jsonc) regardless of
    # XDG_STATE_HOME, so always check that exact file too — an XDG
    # override must not steer the gate away from the deployed overlay
    # (PR #7679 Codex finding 4506371638).
    "$HOME/.local/state/opencode/opencode-runtime.jsonc"
  )
  for candidate in "${default_candidates[@]}"; do
    # A candidate that exists but is not a regular file (FIFO,
    # directory, dangling symlink) is an unchecked config, never a
    # silent skip (#23807).
    if [[ (-e $candidate || -L $candidate) && ! -f $candidate ]]; then
      echo "::error::Default config candidate exists but is not a regular file: $candidate" >&2
      exit 2
    fi
    if [[ -f $candidate ]]; then
      already=0
      for existing in "${resolved_configs[@]}"; do
        if [[ $existing == "$candidate" ]]; then
          already=1
          break
        fi
      done
      if [[ $already -eq 0 ]]; then
        resolved_configs+=("$candidate")
      fi
    fi
  done
fi

if [[ ${#resolved_configs[@]} -eq 0 ]]; then
  if [[ $allow_empty -eq 1 ]]; then
    echo "Retirement gate OK: no configuration files found to check (--allow-empty)."
    exit 0
  fi
  echo "::error::No OpenCode configuration files found to check." >&2
  exit 2
fi

if [[ $check_config_drift -eq 1 ]]; then
  if [[ $gatherer_explicit -eq 0 ]]; then
    gatherer_path="$repo_root/pm-stack/aggregator/scripts/gather-quota.ts"
  fi
  if [[ ! -f $gatherer_path ]]; then
    echo "::error::Gatherer script does not exist or is not a regular file: $gatherer_path" >&2
    exit 2
  fi

  check_systemd_unit=0
  if [[ $systemd_unit_explicit -eq 1 ]]; then
    if [[ ! -f $systemd_unit_path ]]; then
      echo "::error::Specified systemd unit does not exist or is not a regular file: $systemd_unit_path" >&2
      exit 2
    fi
    check_systemd_unit=1
  else
    default_unit="$repo_root/pm-stack/aggregator/systemd/quota-gatherer.service"
    if [[ (-e $default_unit || -L $default_unit) && ! -f $default_unit ]]; then
      echo "::error::Default systemd unit exists but is not a regular file: $default_unit" >&2
      exit 2
    fi
    if [[ -f $default_unit ]]; then
      systemd_unit_path="$default_unit"
      check_systemd_unit=1
    fi
  fi

  drift_tmp="$(mktemp -d)"
  if [[ -z $drift_tmp || ! -d $drift_tmp ]]; then
    echo "::error::mktemp -d failed creating drift audit workspace; failing closed (exit 2)." >&2
    exit 2
  fi
  trap 'rm -rf "$drift_tmp"' EXIT

  gatherer_stripped="$drift_tmp/gatherer.stripped"
  if ! strip_jsonc_comments "$gatherer_path" >"$gatherer_stripped"; then
    echo "::error::Gatherer file '$gatherer_path' could not be stripped/read; failing closed (exit 2)." >&2
    exit 2
  fi

  ask_list_file="$drift_tmp/ask_providers"
  if ! extract_explicit_ask_providers "$gatherer_stripped" >"$ask_list_file"; then
    echo "::error::Could not parse EXPLICIT_ASK_PROVIDERS in '$gatherer_path'; failing closed (exit 2)." >&2
    exit 2
  fi

  gates_file="$drift_tmp/gates"
  if ! extract_explicit_ask_gates "$gatherer_stripped" >"$gates_file"; then
    echo "::error::Could not parse EXPLICIT_ASK_DISABLE_GATES in '$gatherer_path'; failing closed (exit 2)." >&2
    exit 2
  fi

  overrides_file="$drift_tmp/overrides"
  if ! extract_explicit_ask_overrides "$gatherer_path" >"$overrides_file"; then
    echo "::error::Could not scan override annotations in '$gatherer_path'; failing closed (exit 2)." >&2
    exit 2
  fi

  env_ones_file="$drift_tmp/env_ones"
  : >"$env_ones_file"
  if [[ $check_systemd_unit -eq 1 ]]; then
    if ! extract_systemd_env_ones "$systemd_unit_path" >"$env_ones_file"; then
      echo "::error::Could not read systemd unit '$systemd_unit_path'; failing closed (exit 2)." >&2
      exit 2
    fi
  fi

  drift_errors=0
  drift_warnings=0

  for cfg in "${resolved_configs[@]}"; do
    cfg_stripped="$drift_tmp/cfg.stripped"
    cfg_disabled="$drift_tmp/cfg.disabled"
    if ! strip_jsonc_comments "$cfg" >"$cfg_stripped"; then
      echo "::error::Config file '$cfg' could not be read/searched; failing closed (exit 2)." >&2
      exit 2
    fi
    if ! extract_disabled_providers "$cfg_stripped" >"$cfg_disabled"; then
      echo "::error::Could not parse disabled_providers in '$cfg'; failing closed (exit 2)." >&2
      exit 2
    fi

    # Rule 1: disabled_providers entries must not be unconditionally polled
    # in EXPLICIT_ASK_PROVIDERS unless gated by EXPLICIT_ASK_DISABLE_GATES
    # (and set to =1 in quota-gatherer.service when checked) or explicitly
    # annotated with `// retirement-gate: override <provider>`.
    while IFS= read -r disabled_pid; do
      [[ -n $disabled_pid ]] || continue
      if grep -qxF -- "$disabled_pid" "$ask_list_file"; then
        if grep -qxF -- "$disabled_pid" "$overrides_file"; then
          echo "Config drift OK (override): disabled provider '$disabled_pid' has explicit override annotation in $gatherer_path."
          continue
        fi
        gate_var="$(awk -F'\t' -v p="$disabled_pid" '$1 == p { print $2; exit }' "$gates_file")"
        if [[ -n $gate_var ]]; then
          if [[ $check_systemd_unit -eq 1 ]] && ! grep -qxF -- "$gate_var" "$env_ones_file"; then
            echo "::error::Config drift: disabled provider '$disabled_pid' ($cfg) is gated by '$gate_var' in $gatherer_path, but 'Environment=${gate_var}=1' is not set in $systemd_unit_path." >&2
            drift_errors=$((drift_errors + 1))
          else
            if [[ $check_systemd_unit -eq 1 ]]; then
              echo "Config drift OK (gated): disabled provider '$disabled_pid' is gated by ${gate_var}=1 in $systemd_unit_path."
            else
              echo "Config drift OK (gated): disabled provider '$disabled_pid' is gated by $gate_var in $gatherer_path."
            fi
          fi
        else
          echo "::error::Config drift: provider '$disabled_pid' is in disabled_providers ($cfg) but unconditionally polled in EXPLICIT_ASK_PROVIDERS ($gatherer_path) with no EXPLICIT_ASK_DISABLE_GATES entry or '// retirement-gate: override $disabled_pid' annotation." >&2
          drift_errors=$((drift_errors + 1))
        fi
      fi
    done <"$cfg_disabled"

    # Informational summary: explicit-ask providers that are NOT disabled.
    active_asks=()
    while IFS= read -r ask_pid; do
      [[ -n $ask_pid ]] || continue
      if ! grep -qxF -- "$ask_pid" "$cfg_disabled"; then
        active_asks+=("$ask_pid")
      fi
    done <"$ask_list_file"
    if [[ ${#active_asks[@]} -gt 0 ]]; then
      echo "Config drift INFO: non-disabled EXPLICIT_ASK_PROVIDERS in $gatherer_path (${cfg}): ${active_asks[*]}"
    fi

    # Rule 2: warn if a Do-NOT-re-enable / ToS-ban comment names a provider
    # that is absent from disabled_providers.
    tos_hits="$drift_tmp/tos_hits"
    if ! find_tos_warnings "$cfg" "$cfg_disabled" >"$tos_hits"; then
      echo "::error::Failed scanning ToS/Do-NOT-re-enable comments in '$cfg'; failing closed (exit 2)." >&2
      exit 2
    fi
    while IFS=$'\t' read -r line_range warn_pid warn_reason; do
      [[ -n $warn_pid ]] || continue
      echo "::warning::Config drift: '$cfg' lines ${line_range} carry a Do-NOT-re-enable / ToS-ban warning for '$warn_pid' (${warn_reason}), but '$warn_pid' is ABSENT from disabled_providers." >&2
      drift_warnings=$((drift_warnings + 1))
    done <"$tos_hits"
  done

  if [[ $drift_errors -gt 0 ]]; then
    echo "::error::Config drift check FAILED: $drift_errors error(s), $drift_warnings warning(s)." >&2
    exit 1
  fi
  if [[ $strict_warnings -eq 1 && $drift_warnings -gt 0 ]]; then
    echo "::error::Config drift check FAILED (--strict-warnings): 0 error(s), $drift_warnings warning(s)." >&2
    exit 1
  fi
  echo "Config drift check OK: 0 error(s), $drift_warnings warning(s) across ${#resolved_configs[@]} config file(s)."
  exit 0
fi

total_violations=0

for provider in "${providers[@]}"; do
  provider_matches=0
  for cfg in "${resolved_configs[@]}"; do
    stripped_file="$(mktemp)"
    if [[ -z $stripped_file || ! -f $stripped_file ]]; then
      echo "::error::mktemp failed creating the stripped-config temp file for '$cfg'; failing closed (exit 2)." >&2
      exit 2
    fi
    if ! strip_jsonc_comments "$cfg" >"$stripped_file"; then
      echo "::error::Config file '$cfg' could not be read/searched; failing closed (exit 2)." >&2
      rm -f "$stripped_file"
      exit 2
    fi
    filtered_file="$(mktemp)"
    if [[ -z $filtered_file || ! -f $filtered_file ]]; then
      echo "::error::mktemp failed creating the filtered-config temp file for '$cfg'; failing closed (exit 2)." >&2
      rm -f "$stripped_file"
      exit 2
    fi
    if ! strip_disabled_providers "$stripped_file" >"$filtered_file"; then
      echo "::error::Config file '$cfg' could not be read/searched; failing closed (exit 2)." >&2
      rm -f "$stripped_file" "$filtered_file"
      exit 2
    fi
    rm -f "$stripped_file"
    grep_status=0
    matches="$(grep -nF -e "\"$provider\"" -e "\"$provider/" "$filtered_file")" || grep_status=$?
    rm -f "$filtered_file"
    if [[ $grep_status -eq 2 ]]; then
      echo "::error::Config file '$cfg' could not be searched (grep error); failing closed (exit 2)." >&2
      exit 2
    fi
    if [[ $grep_status -ne 0 && $grep_status -ne 1 ]]; then
      echo "::error::Searching config file '$cfg' failed with unexpected status $grep_status; failing closed (exit 2)." >&2
      exit 2
    fi
    if [[ $grep_status -eq 0 ]]; then
      count="$(printf '%s\n' "$matches" | wc -l)"
      echo "::error::Config file '$cfg' contains $count reference(s) to provider '$provider':" >&2
      while IFS= read -r line; do
        echo "  $line" >&2
      done <<<"$matches"
      provider_matches=$((provider_matches + count))
    fi
  done

  if [[ $provider_matches -gt 0 ]]; then
    echo "::error::Provider '$provider' has $provider_matches active reference(s) across configuration files. Retirement BLOCKED (#5610)." >&2
    total_violations=$((total_violations + provider_matches))
  else
    echo "Retirement gate OK: no references to provider '$provider' found across ${#resolved_configs[@]} config file(s)."
  fi
done

if [[ $total_violations -gt 0 ]]; then
  exit 1
fi

exit 0
