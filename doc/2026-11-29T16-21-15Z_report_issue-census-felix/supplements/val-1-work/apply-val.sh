#!/usr/bin/env bash
# VAL-1 apply: label swaps + dual resolutions + effort adds + validation comments.
# All GitHub via fleet gh (REST). Logs each step; safe to inspect mid-run.
cd ~ || exit 1
LOG=~/workspace/goals/code-repo-issue-resolution/hidden_files/census-2026-11-29/val-1-work/apply-val.log
: > "$LOG"

add_label() { # $1 issue, $2 label
  fleet gh api "repos/developing-today/code/issues/$1/labels" -X POST -f "labels[]=$2" >>"$LOG" 2>&1 \
    && echo "ADD-OK #$1 $2" >>"$LOG" || echo "ADD-FAIL #$1 $2" >>"$LOG"
}
del_label() { # $1 issue, $2 url-encoded label
  fleet gh api "repos/developing-today/code/issues/$1/labels/$2" -X DELETE >>"$LOG" 2>&1 \
    && echo "DEL-OK #$1 $2" >>"$LOG" || echo "DEL-FAIL #$1 $2" >>"$LOG"
}
comment() { # $1 issue, $2 body
  fleet gh api "repos/developing-today/code/issues/$1/comments" -X POST -f "body=$2" >>"$LOG" 2>&1 \
    && echo "COMMENT-OK #$1" >>"$LOG" || echo "COMMENT-FAIL #$1" >>"$LOG"
}
swap() { # $1 issue, $2 old-encoded, $3 new label
  del_label "$1" "$2"
  add_label "$1" "$3"
}

P="Priority validation 2026-11-29 (Felix):"

# --- band changes (swap + comment) ---
swap 15577 "priority%2Fhigh" "priority/normal"
comment 15577 "$P priority/high → priority/normal — scheduler implementation merged (PR #15797, evidence PR #15916); sole remainder is parked quiet-host benchmark repetitions — no longer time-sensitive"

swap 15112 "priority%2Fhigh" "priority/normal"
comment 15112 "$P priority/high → priority/normal — final demonstration slice of the #14862 games programme; nothing else blocked on it and no time pressure — remaining gate is a live three-machine run"

swap 15056 "priority%2Fhigh" "priority/normal"
comment 15056 "$P priority/high → priority/normal — the fix landed (PR #15073, tier-sized hub knob on main) and the serve-default recommendation is recorded; the sole remainder is a parked 10x benchmark re-run awaiting a host class — no production impact, nothing blocked on it, not time-sensitive"

swap 14987 "priority%2Fcritical" "priority/high"
comment 14987 "$P priority/critical → priority/high — planned supervised cutover, not an outage: the Turso plane still serves and nothing is broken; critical is reserved for main/production broken, security exposure, or repo-wide outage"

swap 14942 "priority%2Fcritical" "priority/high"
comment 14942 "$P priority/critical → priority/high — planned queue-plane migration under the Cloudflare programme; production still runs on the Turso plane — important and time-sensitive (high), not a drop-everything outage (critical)"

swap 14862 "priority%2Fhigh" "priority/normal"
comment 14862 "$P priority/high → priority/normal — both games with weak AI and both id-network multiplayer topologies are merged; the only remainder is the three-machine demonstration child #15112 (priority/normal) — the programme is no longer time-sensitive"

swap 14061 "priority%2Fhigh" "priority/normal"
comment 14061 "$P priority/high → priority/normal — the fix is merged on main (PR #14574 stamps sent_at, the reader repairs legacy rows, the page alarms on full exclusion); the sole remainder is a live backfill confirmation — no longer time-sensitive"

# --- legacy normalization: band already removed, add normal + comment ---
add_label 14433 "priority/normal"
comment 14433 "$P priority/medium → priority/normal — legacy priority/medium is not in the ratified four-band set and had already been removed, leaving no band; on its merits this PM-app visual-consistency sweep is ordinary product work (normal), not time-sensitive"

# --- dual resolutions (remove the losing band + comment) ---
del_label 14166 "priority%2Fnormal"
comment 14166 "$P priority/high + priority/normal → priority/high — dual band resolved: this is Drew's ordered estate-wide open-PR clearance programme (2026-11-24, 'be aggressive and decisive') — important and time-sensitive; normal understates it"

del_label 14084 "priority%2Fhigh"
comment 14084 "$P priority/high + priority/normal → priority/normal — dual band resolved: the unification design has landed and its slices proceed as ordinary programme work; the live push-delivery outage is tracked separately as #14048 (priority/high)"

del_label 13984 "priority%2Fmedium"
comment 13984 "$P priority/normal + priority/medium → priority/normal — dual band resolved and legacy band normalized: priority/medium is not in the ratified four-band set, and this OpenClaw channel-verification remainder is ordinary work"

del_label 13975 "priority%2Fhigh"
comment 13975 "$P priority/high + priority/normal → priority/normal — dual band resolved: an SSO account-merge workstream proceeding slice by slice behind #13972; no time pressure in the record"

del_label 13974 "priority%2Fhigh"
comment 13974 "$P priority/high + priority/normal → priority/normal — dual band resolved: a dependency-gated two-factor workstream (a blocked issue keeps its intrinsic band); ordinary feature work, nothing time-sensitive in the record"

# --- effort adds (silent) ---
add_label 16809 "effort/m"
add_label 16808 "effort/m"
add_label 14170 "effort/l"

echo "APPLY-DONE" >>"$LOG"
