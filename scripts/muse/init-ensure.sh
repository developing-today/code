#!/bin/bash
# ~/tools/init-ensure.sh — dumb bootstrap prelude (Phase A, 2026-10-25).
# Ensures sandbox init is done/running for this boot WITHOUT watching it.
# Warm path is a few stats (<0.5s) and never invokes init.sh.
# Exit contract: 0 = fine or already handled; 2 = a previous init failure
# is being reported (exactly once, via watermark); 1 = init failed to start.
set -u
LOG_DIR=/home/hatch/logs
LOG=$LOG_DIR/init.log
STATUS=$LOG_DIR/init-status
MARKER=$LOG_DIR/.init-boot-id
REPORTED=$LOG_DIR/.init-reported
ENSURE_LOCK=$LOG_DIR/.init-ensure.lock
TIMER_UNIT=/etc/systemd/system/init-ensure.timer
INIT=/home/hatch/tools/init.sh
mkdir -p "$LOG_DIR"

# --- Previous-failure surfacing: report a failed init exactly once ---
if [ -f "$STATUS" ]; then
  END_DT=$(grep '^end_datetime=' "$STATUS" 2>/dev/null | cut -d= -f2- || echo "")
  RESULT=$(grep '^result=' "$STATUS" 2>/dev/null | cut -d= -f2- || echo "")
  LAST_REPORTED=""
  [ -f "$REPORTED" ] && LAST_REPORTED=$(cat "$REPORTED" 2>/dev/null || echo "")
  if [ -n "$RESULT" ] && [ "$RESULT" != "SUCCESS" ] && [ -n "$END_DT" ] &&
    [ "$END_DT" != "$LAST_REPORTED" ]; then
    printf '%s\n' "$END_DT" >"$REPORTED"
    echo "init: previous init run FAILED ($END_DT): result=$RESULT (see $LOG)"
    exit 2
  fi
fi

# --- Broker + gh ensures with fallbacks (2026-11-22, Drew directive) ---
# gh and the secret brokers come up on init with the same tiered
# shape as the queue/session broker: local daemon first, the laptop
# second, in-process resolution last. Three facts of this sandbox
# drive the details: (1) ~/tools/fleet can be a Nix dynamically
# linked binary whose interpreter is absent here — it lists as
# executable but every exec returns ENOENT — so a fleet binary is
# only trusted after a test exec; (2) the host session proxy
# (hatch-egress-proxy:3130) closes CONNECTs since the 2026-11-22
# runtime restart, so the laptop channel runs through the local
# tailscaled relay that laptop-channel-heal.sh maintains; (3) the
# secrets broker needs its API token file (canonical copy: BWS
# secret `secrets-broker.token`, provisioned from the laptop
# 2026-11-22) and `bws` on its PATH to refresh. Best-effort
# throughout: never prints, never changes the exit contract.
FLEET_BIN_OK=""
for cand in /home/hatch/tools/fleet /home/hatch/.local/share/hatch-recovery/bin/fleet; do
  if [ -x "$cand" ] && timeout 10 "$cand" --version >/dev/null 2>&1; then
    FLEET_BIN_OK="$cand"
    break
  fi
done

# Run the laptop-channel heal in the proxy environment of a healthy
# secrets broker. The heal compares the caller's proxy variables with
# the serving broker; inheriting a changed timer environment used to
# make it restart a healthy broker and discard its warmed cache. When
# no healthy broker exists, keep the caller's environment so normal
# heal and dead-broker recovery still run.
run_laptop_channel_heal() {
  local heal_script="$1"
  local healthy_sb_pid="${2:-}"
  local entry
  local -a broker_proxy_env=()

  if [ -n "$healthy_sb_pid" ]; then
    local environ="/proc/$healthy_sb_pid/environ"
    [ -r "$environ" ] || return 2
    while IFS= read -r -d '' entry; do
      case "$entry" in
      HTTPS_PROXY=* | https_proxy=* | HTTP_PROXY=* | http_proxy=* | ALL_PROXY=* | all_proxy=* | NO_PROXY=* | no_proxy=*)
        broker_proxy_env+=("$entry")
        ;;
      esac
    done <"$environ" || return 2
    env \
      -u HTTPS_PROXY -u https_proxy -u HTTP_PROXY -u http_proxy \
      -u ALL_PROXY -u all_proxy -u NO_PROXY -u no_proxy \
      "${broker_proxy_env[@]}" timeout 90 bash "$heal_script"
  else
    timeout 90 bash "$heal_script"
  fi
}

{
  # The heal script owns tailscaled + the 3130 relay + the session
  # broker (started with the relay as its HTTPS_PROXY). Probe the
  # secrets broker before healing so a healthy process can lend its
  # proxy environment to the helper and avoid an env-drift restart.
  SB_SOCK=/home/hatch/.config/secrets-broker/broker.sock
  SB_PID=$(pgrep -f 'fleet serve secrets-broker' 2>/dev/null | sort -n | head -1)
  SB_HEALTHY_PID=""
  if [ -n "$SB_PID" ] && [ -S "$SB_SOCK" ] &&
    curl -fsS -m 3 --unix-socket "$SB_SOCK" http://broker/health 2>/dev/null | grep -q '"serving":true'; then
    SB_HEALTHY_PID="$SB_PID"
  fi
  LAPTOP_CHANNEL_HEAL=/home/hatch/.local/share/hatch-recovery/bin/laptop-channel-heal.sh
  if [ -x "$LAPTOP_CHANNEL_HEAL" ] &&
    ! run_laptop_channel_heal "$LAPTOP_CHANNEL_HEAL" "$SB_HEALTHY_PID" >/dev/null 2>&1; then
    if [ -n "$SB_HEALTHY_PID" ]; then
      echo "init-ensure: skipped laptop-channel heal because the serving secrets-broker proxy environment could not be read" >>"$LOG"
    fi
  fi
  # Secrets-broker token: fetch the canonical BWS copy when missing.
  SB_TOKEN=/home/hatch/.config/secrets-broker/token
  if [ ! -s "$SB_TOKEN" ] && [ -s /home/hatch/.config/bitwarden/access-token ]; then
    BWS_BIN=""
    for bcand in /home/hatch/.local/share/hatch-recovery/bin/bws /home/hatch/tools/bin/bws bws; do
      if command -v "$bcand" >/dev/null 2>&1; then
        BWS_BIN="$bcand"
        break
      fi
    done
    if [ -n "$BWS_BIN" ]; then
      mkdir -p /home/hatch/.config/secrets-broker
      SB_SID=$(BWS_ACCESS_TOKEN="$(cat /home/hatch/.config/bitwarden/access-token)" timeout 30 "$BWS_BIN" secret list 2>/dev/null |
        python3 -c 'import json,sys
try:
    [print(s["id"]) for s in json.load(sys.stdin) if s.get("key")=="secrets-broker.token"]
except Exception:
    pass' 2>/dev/null | head -1)
      if [ -n "$SB_SID" ]; then
        (
          umask 077
          BWS_ACCESS_TOKEN="$(cat /home/hatch/.config/bitwarden/access-token)" timeout 30 "$BWS_BIN" secret get "$SB_SID" 2>/dev/null |
            python3 -c 'import json,sys; print(json.load(sys.stdin)["value"], end="")' >"$SB_TOKEN.tmp" 2>/dev/null &&
            mv "$SB_TOKEN.tmp" "$SB_TOKEN"
        ) || rm -f "$SB_TOKEN.tmp"
        chmod 600 "$SB_TOKEN" 2>/dev/null || true
      fi
    fi
  fi
} 2>/dev/null || true

# --- Session proxy (laptop-agent broker) autostart (2026-11-04, #5343) ---
# Every prelude keeps the sandbox session proxy running: it is the single
# entry point to the laptop (laptop-agent, secrets broker, queue broker).
# No-op when a broker is already running — the pgrep gate skips the spawn,
# and the broker itself probes its socket and exits quietly if a live one
# owns it. Best-effort: never prints, never changes the exit contract.
# Since step 3 (code#5431) the broker is `fleet proxy serve`; the Python
# broker remains the fallback when no fleet binary is installed, and the
# gate accepts either process as "running".
{
  BROKER_SOCK=/home/hatch/.cache/laptop-agent/broker.sock
  BROKER_LOG=/home/hatch/.cache/laptop-agent/broker.log
  if [ ! -S "$BROKER_SOCK" ] || { ! pgrep -f 'laptop-agent-broker\.py' >/dev/null 2>&1 && ! pgrep -f 'fleet proxy serve' >/dev/null 2>&1; }; then
    mkdir -p /home/hatch/.cache/laptop-agent
    exec 9>"/home/hatch/.cache/laptop-agent/.broker-ensure.lock"
    if flock -n 9; then
      # When the local tailscaled relay is listening, the broker's
      # upstream is the relay (the host session proxy drops CONNECTs;
      # see the 2026-11-22 block above). Otherwise ambient env.
      BROKER_PROXY_ENV=""
      if timeout 2 bash -c 'exec 3<>/dev/tcp/127.0.0.1/3130' 2>/dev/null; then
        BROKER_PROXY_ENV="HTTPS_PROXY=http://broker:broker@127.0.0.1:3130"
      fi
      if [ -n "$FLEET_BIN_OK" ]; then
        # LAPTOP_AGENT_POOL=50: the proxy pool sized for the fleet's
        # work (code#5412 concurrency benchmark — the default of 12
        # cliffs at ~12 concurrent consumers). The compiled default
        # becomes 50 with the fleet-proxy pool fix; this env is the
        # explicit override at the broker's owning launch surface.
        setsid nohup env $BROKER_PROXY_ENV LAPTOP_AGENT_POOL=50 "$FLEET_BIN_OK" proxy serve \
          >>"$BROKER_LOG" 2>&1 </dev/null &
      else
        setsid nohup env $BROKER_PROXY_ENV python3 /home/hatch/tools/laptop-agent-broker.py \
          >>"$BROKER_LOG" 2>&1 </dev/null &
      fi
    fi
    exec 9>&-
  fi
} 2>/dev/null || true

# --- Location-aware fleet init (2026-11-11, code#6770 / task 14633) ---
# The sandbox carries a [host] manifest in ~/.config/fleet/fleet.toml
# (location "sandbox", init_mode "spawn", role proxy). This is the
# pinned call site from the #6770 deploy sequence: FLEET_LOCATION
# makes the caller's assumption explicit, belt-and-braces alongside
# the manifest. In spawn mode `fleet init` is the strict no-op proxy
# ensure when the broker above is already running, and spawns it
# when it is not. Best-effort: output silenced, never changes the
# exit contract.
{
  if [ -n "$FLEET_BIN_OK" ]; then
    # PATH carries the recovery bin so the secrets broker fleet init
    # spawns can find `bws` for its refresh (2026-11-22).
    PATH="/home/hatch/.local/share/hatch-recovery/bin:$PATH" \
      FLEET_LOCATION=sandbox "$FLEET_BIN_OK" init >/dev/null 2>&1 || true
  fi
} 2>/dev/null || true

# --- Sandbox-local secrets broker (2026-11-15, code#10578) ---
# The sandbox dual-hosts the secrets broker with the laptop so
# sandbox secret reads survive a laptop broker/tunnel outage.
# Spawn-mode `fleet init` reports this role but does not manage
# it, so this prelude keeps it alive exactly like the session
# proxy above. Loopback only: SECRETS_BROKER_BIND pins the TCP
# leg to 127.0.0.1 (the broker's compiled default is the laptop's
# tailnet IP - never use it here) and the UDS is pinned to the
# fleet-config default path. The broker's API token is
# ~/.config/secrets-broker/token; its Bitwarden machine token
# resolves from ~/.config/bitwarden/access-token. Best-effort:
# never prints, never changes the exit contract.
{
  SB_SOCK=/home/hatch/.config/secrets-broker/broker.sock
  SB_LOG=/home/hatch/.cache/secrets-broker/broker.log
  SB_PID=$(pgrep -f 'fleet serve secrets-broker' 2>/dev/null | sort -n | head -1)
  SB_RESTART_BLOCKED=0
  # Empty/failed ps output is UNKNOWN, not proof of exit. A zombie
  # cannot serve; otherwise require kill -0 to report the PID gone.
  sb_process_exited() {
    local state
    if ! kill -0 "$1" 2>/dev/null; then return 0; fi
    if state=$(ps -o stat= -p "$1" 2>/dev/null); then
      state=${state//[[:space:]]/}
      [[ $state == Z* ]] && return 0
    fi
    return 1
  }
  sb_brokers_absent() {
    local pids rc pid
    pids=$(pgrep -f 'fleet serve secrets-broker' 2>/dev/null)
    rc=$?
    [ "$rc" = 1 ] && return 0
    [ "$rc" = 0 ] || return 1
    [ -n "$pids" ] || return 1
    for pid in $pids; do
      sb_process_exited "$pid" || return 1
    done
  }
  if [ -n "$SB_PID" ]; then
    # Health is tri-state: only a successful response with explicit
    # serving:false and refreshing:false permits restarting a live broker.
    # A failed/empty response is UNKNOWN and must leave it alone.
    SB_HEALTH_KNOWN=0
    SB_REFRESHING=0
    SB_SERVING=0
    for SB_HEALTH_URL in uds tcp; do
      if [ "$SB_HEALTH_URL" = uds ]; then
        SB_HEALTH=$(curl -fsS -m 3 --unix-socket "$SB_SOCK" http://broker/health 2>/dev/null) || SB_HEALTH=""
      else
        SB_HEALTH=$(curl -fsS -m 3 http://127.0.0.1:4800/health 2>/dev/null) || SB_HEALTH=""
      fi
      # Parse the complete successful response, never partial curl output
      # or substring matches. Missing/non-boolean flags are UNKNOWN.
      SB_FLAGS=$(printf '%s' "$SB_HEALTH" | python3 -c 'import json,sys
try:
    h = json.load(sys.stdin)
    if type(h.get("serving")) is bool and type(h.get("refreshing")) is bool:
        print(int(h["serving"]), int(h["refreshing"]))
except (ValueError, AttributeError):
    pass' 2>/dev/null)
      case "$SB_FLAGS" in
      "0 0" | "0 1" | "1 0" | "1 1")
        SB_HEALTH_KNOWN=1
        # Both flags are sticky: any leg that answers positively wins.
        [[ $SB_FLAGS == 1* ]] && SB_SERVING=1
        [[ $SB_FLAGS == *1 ]] && SB_REFRESHING=1
        ;;
      esac
    done
    SB_AGE=$(ps -o etimes= -p "$SB_PID" 2>/dev/null | tr -d ' ')
    # A broker mid-refresh is alive, not dead: a cold refresh shells
    # out to bws per secret (242 fetches) and takes ~4 min, longer
    # under load. Only an old broker with no live bws children and
    # known health explicitly reporting refreshing:false and not
    # serving is restartable (code#21948).
    if [ "${SB_AGE:-0}" -ge 900 ] && [ "$SB_HEALTH_KNOWN" = 1 ] &&
      [ "$SB_REFRESHING" = 0 ] && [ "$SB_SERVING" = 0 ] &&
      ! pgrep -P "$SB_PID" -f 'bws secret' >/dev/null 2>&1; then
      kill "$SB_PID" 2>/dev/null || true
      SB_EXITED=0
      for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15; do
        if sb_process_exited "$SB_PID"; then
          SB_EXITED=1
          break
        fi
        sleep 1
      done
      if [ "$SB_EXITED" = 0 ]; then
        kill -9 "$SB_PID" 2>/dev/null || true
        for _ in 1 2 3 4 5; do
          if sb_process_exited "$SB_PID"; then
            SB_EXITED=1
            break
          fi
          sleep 1
        done
      fi
      if [ "$SB_EXITED" = 1 ] && sb_brokers_absent; then
        rm -f "$SB_SOCK"
      else
        echo "init-ensure: secrets broker exit not verified for all PIDs; keeping socket and skipping respawn" >>"$SB_LOG"
        SB_RESTART_BLOCKED=1
      fi
    fi
  fi
  # A missing socket never permits spawning over a live broker. Check
  # every matching PID, including again under the spawn lock.
  if [ "$SB_RESTART_BLOCKED" = 0 ] && sb_brokers_absent; then
    mkdir -p /home/hatch/.cache/secrets-broker /home/hatch/.config/secrets-broker
    exec 9>"/home/hatch/.cache/secrets-broker/.broker-ensure.lock"
    if flock -n 9 && sb_brokers_absent; then
      if [ -n "$FLEET_BIN_OK" ] && [ -s /home/hatch/.config/secrets-broker/token ]; then
        # PATH must include a `bws`: the broker shells out to it for
        # every vault refresh (2026-11-22).
        setsid nohup env PATH="/home/hatch/.local/share/hatch-recovery/bin:/home/hatch/tools/bin:/home/hatch/tools:$PATH" \
          SECRETS_BROKER_BIND=127.0.0.1:4800 \
          SECRETS_BROKER_SOCKET="$SB_SOCK" \
          "$FLEET_BIN_OK" serve secrets-broker \
          >>"$SB_LOG" 2>&1 </dev/null &
      fi
    fi
    exec 9>&-
  fi
} 2>/dev/null || true

# --- gh credential-cache daemon (2026-11-24, code#14099) ---
# `fleet gh` resolves its tokens through a local cache daemon on
# 127.0.0.1:4802 when one answers; with none, every call resolves
# in-process (~120s when the secrets broker is cold). The design
# doc (doc/agents/gh-cache-daemon.md, code#10742) always claimed
# this prelude kept the daemon running in the same pattern as the
# session proxy and the secrets broker — but no such leg existed,
# so a dead daemon stayed dead until a human restarted it by hand
# (twice on 2026-11-23). Same ensure shape as the session proxy
# above: pgrep/port gate, flock, setsid nohup spawn from the
# test-exec'd fleet binary (FLEET_BIN_OK), best-effort: never
# prints, never changes the exit contract. The daemon mints
# through the secrets chain, so this leg runs after the
# secrets-broker leg.
{
  GH_CACHE_LOG=/home/hatch/logs/gh-cache-daemon.log
  # code#16826 supervision fix: gate on the protocol probe, not the
  # TCP port. A wedged daemon (alive, port accepting, upstream mint
  # hung with no timeout) passes a port check forever while every
  # `fleet gh` call convoys behind its stuck mint; only an actual
  # cache-status answer proves the daemon serves. The local line
  # must read UP.
  #
  # #26144: UP is the status plane only. A daemon spawned under a
  # rotated-out egress-proxy credential answers status forever while
  # every upstream mint fails, so the line also carries the mint
  # path's health (`mint=<word>`), and `mint=dead` (three or more
  # mints failed in a row, none succeeded in the last five minutes)
  # counts as down: the daemon is killed below and respawned on this
  # session's env. A line without the field (an older daemon) keeps
  # the UP-only gate.
  _gc_up=0
  _gc_line=""
  if [ -n "$FLEET_BIN_OK" ]; then
    _gc_line=$(timeout 10 "$FLEET_BIN_OK" gh cache-status 2>/dev/null |
      grep -E '^127\.0\.0\.1:4802[[:space:]]+UP' | head -n 1)
  fi
  if [ -n "$_gc_line" ]; then
    case "$_gc_line" in
    *" mint=dead"*) ;;
    *) _gc_up=1 ;;
    esac
  fi
  if [ "$_gc_up" != 1 ]; then
    mkdir -p /home/hatch/logs /home/hatch/.cache/gh-cache
    exec 9>"/home/hatch/.cache/gh-cache/.daemon-ensure.lock"
    if flock -n 9; then
      # Stop any incumbent that is alive but not serving (wedged or
      # STOPped): exe-verified SIGKILL. SIGTERM cannot move a
      # stopped process, and a wedged daemon parks its threads in
      # futex waits behind the stuck mint; the kill is verified
      # against /proc/<pid>/cmdline argv0 so an unrelated process
      # whose command line merely contains the pattern is never
      # touched.
      for _pid in $(pgrep -f 'fleet gh cache-serve' 2>/dev/null); do
        _cmd0=$(tr '\0' ' ' <"/proc/$_pid/cmdline" 2>/dev/null | awk '{print $1}')
        if [ -n "$FLEET_BIN_OK" ] && [ "$_cmd0" = "$FLEET_BIN_OK" ]; then
          kill -9 "$_pid" 2>/dev/null
        fi
      done
      if [ -n "$FLEET_BIN_OK" ]; then
        # 9>&- on the spawn itself: the daemon must not inherit the
        # ensure-lock fd. A daemon holding fd 9 makes every later
        # flock -n fail, so this leg could never act again while
        # that daemon lives (code#16826, observed firsthand).
        setsid nohup "$FLEET_BIN_OK" gh cache-serve \
          >>"$GH_CACHE_LOG" 2>&1 </dev/null 9>&- &
      fi
    fi
    exec 9>&-
  fi
} 2>/dev/null || true

# --- fleet binary links (2026-11-04, code#5343) ---
# ~/tools/bin/fleet is the PATH entry point for the fleet multicall
# binary, and repo-queue is its argv0 alias. Recreate either link if it
# has gone missing or dangling; a present, resolvable link is left
# untouched. Best-effort: never prints, never changes the exit contract.
{
  for link in fleet repo-queue; do
    if [ ! -e "/home/hatch/tools/bin/$link" ] && [ -x /home/hatch/tools/fleet ]; then
      ln -sfn /home/hatch/tools/fleet "/home/hatch/tools/bin/$link"
    fi
  done
} 2>/dev/null || true

# --- gh -> fleet gh shim (2026-11-14, Drew directive) ---
# /usr/local/bin is overlay state: a recycle rebuilds it with gh
# pointing at the nix profile again. Repoint it at the shim in
# ~/tools (which survives) whenever it does not already resolve
# there; the shim pins FLEET_GH_BIN to the real gh so fleet's own
# gh calls cannot recurse, and gh-orig keeps the pristine binary
# one name away. Best-effort: never prints, never changes the
# exit contract.
{
  SHIM=/home/hatch/tools/gh-shim.sh
  # The shim resolves the real gh from ~/.nix-profile/bin/gh, then
  # ~/tools/bin/gh-orig. The nix profile does not exist in this
  # sandbox, so keep gh-orig pointed at the first gh that actually
  # executes (2026-11-22: without this the shim fails with "cannot
  # locate the real gh binary" and every gh consumer breaks).
  REAL_GH_OK=""
  for gcand in /usr/bin/gh /home/hatch/.local/share/hatch-recovery/bin/gh /home/hatch/.nix-profile/bin/gh; do
    if [ -x "$gcand" ] && timeout 10 "$gcand" --version >/dev/null 2>&1; then
      REAL_GH_OK="$gcand"
      break
    fi
  done
  if [ -n "$REAL_GH_OK" ]; then
    mkdir -p /home/hatch/tools/bin
    if ! timeout 5 /home/hatch/tools/bin/gh-orig --version >/dev/null 2>&1; then
      ln -sfn "$REAL_GH_OK" /home/hatch/tools/bin/gh-orig
    fi
  fi
  if [ -x "$SHIM" ] && [ -w /usr/local/bin ]; then
    if [ "$(readlink -f /usr/local/bin/gh 2>/dev/null || echo none)" != "$SHIM" ]; then
      ln -sfn "$SHIM" /usr/local/bin/gh
    fi
    if [ -n "$REAL_GH_OK" ] && ! timeout 5 /usr/local/bin/gh-orig --version >/dev/null 2>&1; then
      ln -sfn "$REAL_GH_OK" /usr/local/bin/gh-orig
    fi
  fi
} 2>/dev/null || true

# --- 1Password provisioning + reachability (2026-11-24 ENV-HARDEN item 5;
# seat-local provisioning added for #17140 item 2) ---
# The secrets-broker leg loads the Bitwarden side; the 1Password side
# was only ever reached on demand (sync jobs fetch the broker-held
# service-account token when they run), so a cold start never proved
# OP answers — Drew's order is that init ends with BOTH stores
# loaded/reachable. A seat is not fully provisioned until the 1Password
# route also answers WITHOUT the broker it is meant to back up, so this
# leg provisions the seat's own service-account token file first:
# when ~/.config/op/service-account-token is missing or empty, the
# token is fetched BY NAME (onepassword.service-account-token) through
# the working chain and written there with mode 0600 (temp file in the
# same directory + rename, so a partial write never leaves a truncated
# token behind). The value is never printed and never logged. The
# per-boot reachability proof then reads the token from that seat-local
# file only — no broker involvement — and `op vault list` must answer
# with it. If the proof fails against a pre-existing file (a rotated
# token), the file is re-provisioned by name once and the proof retried
# once. Boot-stamped under ~/.cache/op-ensure/<boot_id> so repeat
# preludes cost one stat. The outcome is one line in the init log; a
# failure warns there and is retried on the next prelude (no stamp on
# failure). Best-effort: never prints, never changes the exit contract.
{
  OP_STAMP_DIR=/home/hatch/.cache/op-ensure
  OP_BOOT=$(cat /proc/sys/kernel/random/boot_id 2>/dev/null || echo unknown)
  if [ ! -f "$OP_STAMP_DIR/$OP_BOOT" ]; then
    OP_FLEET="${FLEET_BIN_OK:-/home/hatch/tools/fleet}"
    OP_TOKEN_FILE=/home/hatch/.config/op/service-account-token
    op_provision_token_file() {
      OP_FETCHED=$(timeout 30 "$OP_FLEET" secrets get onepassword.service-account-token 2>/dev/null || true)
      if [ -n "$OP_FETCHED" ]; then
        mkdir -p "$(dirname "$OP_TOKEN_FILE")"
        OP_TMP=$(mktemp "$(dirname "$OP_TOKEN_FILE")/.service-account-token.XXXXXX" 2>/dev/null || true)
        if [ -n "$OP_TMP" ]; then
          chmod 600 "$OP_TMP" 2>/dev/null || true
          printf '%s\n' "$OP_FETCHED" >"$OP_TMP" &&
            mv -f "$OP_TMP" "$OP_TOKEN_FILE" &&
            chmod 600 "$OP_TOKEN_FILE" 2>/dev/null
        fi
      fi
      OP_FETCHED=""
    }
    op_proof_from_token_file() {
      [ -s "$OP_TOKEN_FILE" ] || return 1
      OP_LOCAL_TOKEN=$(cat "$OP_TOKEN_FILE" 2>/dev/null || true)
      [ -n "$OP_LOCAL_TOKEN" ] || return 1
      OP_SERVICE_ACCOUNT_TOKEN="$OP_LOCAL_TOKEN" timeout 30 /home/hatch/tools/bin/op vault list >/dev/null 2>&1
      OP_RC=$?
      OP_LOCAL_TOKEN=""
      return $OP_RC
    }
    OP_PREEXISTING=0
    [ -s "$OP_TOKEN_FILE" ] && OP_PREEXISTING=1
    [ "$OP_PREEXISTING" = 0 ] && op_provision_token_file
    if op_proof_from_token_file; then
      OP_PROOF_OK=1
    elif [ "$OP_PREEXISTING" = 1 ]; then
      # A pre-existing file that no longer answers may hold a rotated
      # token: re-provision by name once and retry the proof once.
      op_provision_token_file
      op_proof_from_token_file && OP_PROOF_OK=1 || OP_PROOF_OK=0
    else
      OP_PROOF_OK=0
    fi
    if [ "${OP_PROOF_OK:-0}" = 1 ]; then
      mkdir -p "$OP_STAMP_DIR"
      : >"$OP_STAMP_DIR/$OP_BOOT"
      echo "[$(date '+%Y-%m-%d %H:%M:%S %Z')] init-ensure: 1Password provisioned + reachable (seat-local service-account token file; op vault list OK)" >>"$LOG"
    else
      echo "[$(date '+%Y-%m-%d %H:%M:%S %Z')] init-ensure: WARNING 1Password reachability check failed (op vault list via seat-local service-account token file)" >>"$LOG"
    fi
  fi
} 2>/dev/null || true

# --- User gitconfig: symlink + autostash keys (2026-11-26, Drew directive) ---
# The canonical user gitconfig lives in hatch-personal (configs/gitconfig)
# and ~/.gitconfig is a symlink to it. This leg restores the symlink when
# it is missing, dangling, or points elsewhere; a REGULAR file at
# ~/.gitconfig is never clobbered (a diverged one is Drew's to reconcile).
# Seat quirk: the platform git wrapper reads global scope from
# /var/lib/hatch/git/config instead of ~/.gitconfig (by its design, HOME
# here is a workspace). So this leg also ensures the behavior keys from
# the canonical file — merge/rebase autoStash, merge-only pulls — exist
# in that bridge file when it is present, whatever else the platform
# provisions into it. Best-effort: never prints, never changes the
# exit contract.
{
  GC_TARGET=/home/hatch/hatch-personal/configs/gitconfig
  if [ -f "$GC_TARGET" ]; then
    if [ -L /home/hatch/.gitconfig ]; then
      [ "$(readlink /home/hatch/.gitconfig)" != "$GC_TARGET" ] &&
        ln -sfn "$GC_TARGET" /home/hatch/.gitconfig
    elif [ ! -e /home/hatch/.gitconfig ]; then
      ln -s "$GC_TARGET" /home/hatch/.gitconfig
    fi
    GC_BRIDGE=/var/lib/hatch/git/config
    if [ -f "$GC_BRIDGE" ]; then
      for kv in "merge.autoStash true" "rebase.autoStash true" "pull.rebase false"; do
        set -- $kv
        [ "$(git config --file "$GC_BRIDGE" --get "$1" 2>/dev/null || echo none)" = "$2" ] ||
          git config --file "$GC_BRIDGE" "$1" "$2" 2>/dev/null || true
      done
      # Credential helper (Drew, 2026-11-28): github.com answers via
      # the fleet-first helper — fleet git-credential when the binary
      # carries it, gh's own helper as fallback — with useHttpPath so
      # the repo-visibility skip gets the path. The canonical script
      # lives in the repo; install/refresh the ~/tools copy here, and
      # ensure the bridge file (this seat's effective global config)
      # carries the same helper the canonical gitconfig declares.
      GC_WRAPPER_SRC=/home/hatch/hatch-personal/scripts/git-credential/git-credential-fleet-first.sh
      GC_WRAPPER=/home/hatch/tools/git-credential-fleet-first.sh
      if [ -f "$GC_WRAPPER_SRC" ]; then
        cmp -s "$GC_WRAPPER_SRC" "$GC_WRAPPER" 2>/dev/null ||
          install -m 0755 "$GC_WRAPPER_SRC" "$GC_WRAPPER" 2>/dev/null || true
      fi
      GC_CUR=$(git config --file "$GC_BRIDGE" --get-all credential.https://github.com.helper 2>/dev/null | paste -sd'|' -)
      if [ "$GC_CUR" != "|!/home/hatch/tools/git-credential-fleet-first.sh" ]; then
        git config --file "$GC_BRIDGE" --unset-all credential.https://github.com.helper 2>/dev/null || true
        git config --file "$GC_BRIDGE" --add credential.https://github.com.helper "" 2>/dev/null || true
        git config --file "$GC_BRIDGE" --add credential.https://github.com.helper "!/home/hatch/tools/git-credential-fleet-first.sh" 2>/dev/null || true
      fi
      [ "$(git config --file "$GC_BRIDGE" --get credential.https://github.com.useHttpPath 2>/dev/null || echo none)" = "true" ] ||
        git config --file "$GC_BRIDGE" credential.https://github.com.useHttpPath true 2>/dev/null || true
    fi
  fi
} 2>/dev/null || true

# --- Agent-dir install preconditions (2026-11-27, Drew directive) ---
# The install system (hatch-personal docs/install/) fails fast when a
# file it needs is missing; this leg is the boot-time half of that
# rule for THIS seat's agent dir: the overrides Metadata must already
# exist (installs error without it), and the install/update log must
# exist so every change can be recorded in it (the standing rule:
# always log every install/update change). A missing Metadata is a
# WARNING in the init log — generating it is the install playbook's
# job, not the prelude's. Best-effort: never prints, never changes
# the exit contract.
{
  AGENT_DIR=/home/hatch/hatch-personal/workspace/agents/muse/archer
  if [ -d "$AGENT_DIR" ]; then
    if [ ! -f "$AGENT_DIR/overrides/Metadata.md" ]; then
      echo "[$(date '+%Y-%m-%d %H:%M:%S %Z')] init-ensure: WARNING agent overrides Metadata.md missing at $AGENT_DIR/overrides/ — installs fail fast until it is generated per the playbook" >>"$LOG"
    fi
    mkdir -p "$AGENT_DIR/logs"
    [ -f "$AGENT_DIR/logs/install-update.md" ] || : >"$AGENT_DIR/logs/install-update.md"
  fi
} 2>/dev/null || true

# --- Nix assertions (#12752): never hidden behind the warm boot marker ---
# Install nix-keeper-check.py beside this script. Missing checker is loud,
# not a false healthy result. A separate lock serializes watermark updates;
# fd 8 belongs only to this subshell and cannot strand later ensure runs.
(
  NIX_KEEPER=/home/hatch/tools/nix-keeper-check.py
  if [ ! -f "$NIX_KEEPER" ]; then
    echo 'nix-keeper-FAILED(missing-checker)'
  else
    exec 8>"$LOG_DIR/.nix-keeper.lock"
    if flock -n 8; then
      timeout --kill-after=5 270 python3 -I "$NIX_KEEPER" || echo 'nix-keeper-FAILED(execution)'
    fi
  fi
) || echo 'nix-keeper-FAILED(lock)'

# --- Warm check: marker matches this boot AND backstop timer installed ---
BOOT_ID=$(cat /proc/sys/kernel/random/boot_id 2>/dev/null || echo unknown)
if [ -f "$MARKER" ] && [ "$(cat "$MARKER" 2>/dev/null || echo none)" = "$BOOT_ID" ] &&
  [ -f "$TIMER_UNIT" ]; then
  exit 0
fi

# --- Stale-init detector (report only; never kills, never spawns) ---
# Every init step is timeout-bounded, so an init still holding the lock
# past STALE_INIT_SECS is stuck on something outside the step model.
# Without this, ensure would exit 0 silently on every poll forever and
# no failure would ever surface (STATUS is only written at END).
STALE_INIT_SECS=5400
exec 7>"$LOG_DIR/.init.lock"
if ! flock -n 7; then
  INIT_PID=$(pgrep -f 'tools/init\.sh' 2>/dev/null | sort -n | head -1)
  if [ -n "${INIT_PID:-}" ]; then
    INIT_AGE=$(ps -o etimes= -p "$INIT_PID" 2>/dev/null | tr -d ' ')
    if [ -n "${INIT_AGE:-}" ] && [ "$INIT_AGE" -gt "$STALE_INIT_SECS" ] 2>/dev/null; then
      echo "init: WARNING init.sh (pid $INIT_PID) has held the init lock for ${INIT_AGE}s (> ${STALE_INIT_SECS}s) — it appears stuck; see $LOG"
      echo "[$(date '+%Y-%m-%d %H:%M:%S %Z')] init-ensure: stale init detected pid=$INIT_PID age=${INIT_AGE}s" >>"$LOG"
    fi
  fi
fi
exec 7>&-

# --- Cold path: spawn init detached, exactly once, return immediately ---
if [ ! -x "$INIT" ]; then
  echo "init: FAILED TO START: $INIT missing or not executable"
  exit 1
fi
exec 8>"$ENSURE_LOCK"
if ! flock -n 8; then
  exit 0 # another ensure already spawned init; nothing more to do
fi
setsid nohup bash "$INIT" >>"$LOG" 2>&1 </dev/null &
exit 0
