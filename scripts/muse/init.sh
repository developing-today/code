#!/bin/bash
# ~/tools/init.sh — boot/init restore for the agent sandbox.
# Restores ephemeral state (system users, /nix symlink, wrappers, ...)
# after the sandbox is recycled. Idempotent: safe to run any time; skips work
# when the marker matches the current boot AND all restores are in place.
# Hardened 2026-10-25 (Drew: "fix init to not crash"): every step runs
# under a per-step timeout, critical service restores run before all
# heavy/telemetry work, and no single command may block the sequence —
# see run_step and the deferred-telemetry block below.
set -u
LOG_DIR=/home/hatch/logs
LOG=$LOG_DIR/init.log
STATUS=$LOG_DIR/init-status
MARKER=$LOG_DIR/.init-boot-id
mkdir -p "$LOG_DIR"

# --- Concurrency backstop: only one init at a time (Phase A, 2026-10-25) ---
exec 9>"$LOG_DIR/.init.lock"
if ! flock -n 9; then
  echo "[$(date '+%Y-%m-%d %H:%M:%S %Z')] init: another init already running, exiting" >>"$LOG"
  exit 0
fi

BOOT_ID=$(cat /proc/sys/kernel/random/boot_id 2>/dev/null || echo unknown)
BOOT_TIME=$(uptime -s 2>/dev/null || echo unknown)
START_DT=$(date '+%Y-%m-%d %H:%M:%S %Z')
START_EPOCH=$(date +%s)

# --- Previous boot info (before we overwrite STATUS) ---
PREV_BOOT_ID="none"
PREV_END="none"
if [ -f "$STATUS" ]; then
  PREV_BOOT_ID=$(grep '^boot_id=' "$STATUS" 2>/dev/null | cut -d= -f2 || echo "none")
  PREV_END=$(grep '^end_datetime=' "$STATUS" 2>/dev/null | cut -d= -f2- || echo "none")
fi

# --- System snapshot (cheap fields only) ---
# The cache.nixos.org latency probe is measured AFTER the restore steps
# (see "Deferred telemetry" below). The nix-persist size (du over the
# ~58G tree) is not measured by init at all: an unbounded du here stalled
# the 2026-10-25 16:07 boot for ~40 min before any step ran, and Drew
# ruled 2026-11-05 (code#5701) to drop even the detached replacement —
# disk usage is covered by the code#5925 telemetry rollup instead.
# Defaults are set now so the STATUS/JSONL keys always exist with
# truthful values.
KERNEL=$(uname -r 2>/dev/null || echo unknown)
OS_VER=$(grep PRETTY_NAME /etc/os-release 2>/dev/null | cut -d'"' -f2 || echo unknown)
CPU_COUNT=$(nproc 2>/dev/null || echo unknown)
MEM_TOTAL=$(free -m 2>/dev/null | awk '/^Mem:/{print $2"M"}' || echo unknown)
DISK_HOME=$(df -h /home/hatch 2>/dev/null | awk 'NR==2{print $4" free of "$2}' || echo unknown)
NIX_SIZE="unknown"
NET_OK="no"
NET_LAT="null"

nix_works() {
  # Use the /usr/local/bin wrapper (sets LD_PRELOAD for the symlink shim),
  # not the raw binary path which trips nix's symlink guard.
  # Bounded: a wedged store lock must not stall the fast-path check.
  [ -x /usr/local/bin/nix ] &&
    timeout 30 /usr/local/bin/nix eval --impure --expr '1 + 1' 2>/dev/null | grep -q '^2$'
}

# --- Personal-repo symlink guard (~/hatch-personal, private) ---
# The canonical personal paths under $HOME are symlinks into ~/hatch-personal.
# If anything ever replaces a link with a real file/dir, edits would silently
# stop reaching the private repo — detect and repair loudly. Runs on every
# poll (cheap: a dozen stats), not just on boot.
PERSONAL_REPO=/home/hatch/hatch-personal
PERSONAL_LINKS="MEMORY.md USER.md SOUL.md IDENTITY.md AGENTS.md HEARTBEAT.md PROACTIVE_PREFERENCES.md memory dreams logs workspace/goals workspace/user"
# NOTE: ~/user is intentionally NOT managed here — it is Meta platform runtime
# state (voice-call lifecycle), and a platform process recreates it as a real
# dir (observed 2026-09-30). A backup copy lives in the personal repo.
check_personal_links() {
  local rel link target stamp
  for rel in $PERSONAL_LINKS; do
    link="/home/hatch/$rel"
    target="$PERSONAL_REPO/$rel"
    if [ -L "$link" ]; then
      if [ "$(readlink "$link")" != "$target" ]; then
        echo "[$START_DT] init: personal-link '$rel' pointed at $(readlink "$link") — re-pointing" >>"$LOG"
        ln -sfn "$target" "$link"
      fi
      if [ ! -e "$target" ]; then
        echo "[$START_DT] init: personal-link '$rel' DANGLING — target $target missing from repo" >>"$LOG"
      fi
      continue
    fi
    if [ ! -e "$target" ]; then
      echo "[$START_DT] init: personal-link '$rel' BROKEN — repo target $target missing, cannot repair" >>"$LOG"
      continue
    fi
    if [ -e "$link" ]; then
      # Real file/dir where a symlink should be: keep the newer content, then re-link.
      stamp=$(date +%Y%m%d-%H%M%S)
      mkdir -p "$PERSONAL_REPO/.desync-backup"
      if [ -f "$link" ] && [ -f "$target" ] && [ "$link" -nt "$target" ]; then
        cp -p "$link" "$target"
        echo "[$START_DT] init: personal-link '$rel' was a real file NEWER than the repo copy — synced into repo first" >>"$LOG"
      fi
      mv "$link" "$PERSONAL_REPO/.desync-backup/$(printf '%s' "$rel" | tr '/' '_').$stamp"
      echo "[$START_DT] init: personal-link '$rel' was a real file/dir — moved aside to .desync-backup, re-linking" >>"$LOG"
    else
      echo "[$START_DT] init: personal-link '$rel' missing — re-creating" >>"$LOG"
    fi
    ln -s "$target" "$link"
  done
}
check_personal_links

# Workspace symlink layer (27 relocated trees + supabase private subsets +
# archer-slack state dir): repaired by tools/restore-workspace-links.sh,
# which is quiet when every link is correct and never clobbers a real
# path. Runs before the warm-boot exit, like the guard above; failures
# are logged, never fatal to init.
/home/hatch/tools/restore-workspace-links.sh >>"$LOG" 2>&1 || echo "[$START_DT] init: restore-workspace-links reported a problem (see above)" >>"$LOG"

if [ -f "$MARKER" ] && [ "$(cat "$MARKER")" = "$BOOT_ID" ] && nix_works; then
  echo "[$START_DT] init: already initialized for boot $BOOT_ID, nothing to do" >>"$LOG"
  exit 0
fi

# --- Log boot context ---
{
  echo "[$START_DT] init: START boot_id=$BOOT_ID boot_time='$BOOT_TIME'"
  echo "[$START_DT] init: prev_boot_id=$PREV_BOOT_ID prev_end='$PREV_END'"
  echo "[$START_DT] init: sys kernel=$KERNEL os='$OS_VER' cpus=$CPU_COUNT mem=$MEM_TOTAL"
  echo "[$START_DT] init: sys disk_home='$DISK_HOME' nix_persist=unmeasured net_cache_nixos_org=deferred"
} >>"$LOG"

FAILURES=0

# --- Sandbox backups + their watchdog: restore FIRST (hatch-personal#69) ---
# These three restores run before the heavy critical path below, not
# with the other unit families at the end of init. The backup timers
# are the one family whose absence is invisible (a missing timer
# errors nowhere; the only signal was absent restic snapshots — the
# silent state-backup gap of 2026-11-18 -> 11-22), and at the end of
# init they sat behind steps with 600-900s budgets, so a stalled boot
# could leave them unrestored indefinitely. The installers are
# idempotent and fast (cp + daemon-reload + enable). The watchdog
# (scripts/sandbox-backup-watchdog) re-verifies both backup timers
# every 15 minutes between boots and fails loudly when one cannot be
# repaired. FAILURES is already initialised above; $LOG/$START_DT are
# set at the top of the script.
SB_DIR=/home/hatch/hatch-personal/scripts/sandbox-state-backup
if [ -x "$SB_DIR/install-backup-units.sh" ]; then
  if ! systemctl is-active --quiet sandbox-state-backup.timer 2>/dev/null; then
    echo "[$START_DT] init: restoring sandbox-state-backup timer (early)" >>"$LOG"
    timeout 120 "$SB_DIR/install-backup-units.sh" >>"$LOG" 2>&1 || FAILURES=$((FAILURES + 1))
  fi
fi
SH_DIR=/home/hatch/hatch-personal/scripts/sandbox-home-backup
if [ -x "$SH_DIR/install-backup-units.sh" ]; then
  if ! systemctl is-active --quiet sandbox-home-backup.timer 2>/dev/null; then
    echo "[$START_DT] init: restoring sandbox-home-backup timer (early)" >>"$LOG"
    timeout 120 "$SH_DIR/install-backup-units.sh" >>"$LOG" 2>&1 || FAILURES=$((FAILURES + 1))
  fi
fi
BW_DIR=/home/hatch/hatch-personal/scripts/sandbox-backup-watchdog
if [ -x "$BW_DIR/install-watchdog-units.sh" ]; then
  if ! systemctl is-active --quiet sandbox-backup-watchdog.timer 2>/dev/null; then
    echo "[$START_DT] init: restoring sandbox-backup-watchdog timer (early)" >>"$LOG"
    timeout 120 "$BW_DIR/install-watchdog-units.sh" >>"$LOG" 2>&1 || FAILURES=$((FAILURES + 1))
  fi
fi

# run_step name budget-seconds command...
# Every step runs under `timeout`: a hung step is killed at its budget,
# logged as FAILED, and the sequence CONTINUES to the END marker. Before
# this, a single wedged step held init (and its flock) forever and no
# later restore ran — the failure shape behind the dark proxy ports on
# 2026-10-25. Budgets are ceilings, not targets: healthy steps take
# seconds; the large ones cover cold-cache network/store work under
# load. A timeout counts as a failure, so result= stays truthful and
# the boot marker is not written (the next poll retries).
run_step() {
  local name="$1" budget="$2"
  shift 2
  local step_start=$(date +%s)
  timeout --signal=TERM --kill-after=15 "$budget" "$@" >>"$LOG" 2>&1
  local code=$?
  local step_dur=$(($(date +%s) - step_start))
  local now=$(date '+%Y-%m-%d %H:%M:%S %Z')
  if [ "$code" -eq 0 ]; then
    echo "[$now] init: step '$name' OK (${step_dur}s)" >>"$LOG"
  elif [ "$code" -eq 124 ]; then
    echo "[$now] init: step '$name' FAILED (timeout after ${budget}s budget, ran ${step_dur}s) — see output above" >>"$LOG"
    FAILURES=$((FAILURES + 1))
  else
    echo "[$now] init: step '$name' FAILED (exit $code, ${step_dur}s) — see output above" >>"$LOG"
    FAILURES=$((FAILURES + 1))
  fi
}

# Critical path first: nix plumbing, then every service installer
# (units + opencode-serve + mcpx + proxies + supervisor), then shell
# plumbing. Heavy non-essentials are deferred below the services.
run_step "nix-ensure" 600 bash /home/hatch/tools/nix-ensure.sh
run_step "nix-wrapper" 120 bash /home/hatch/tools/install-nix-wrapper.sh
run_step "nix-profile-sync" 120 bash /home/hatch/tools/nix-profile-sync.sh
# DISABLED by Drew 2026-10-25: mcpx + opencode-serve autostart off on the
# sandbox (units left installed; manual start still works). Do not re-enable.
# run_step "mcpx-service" 180 bash /home/hatch/tools/install-mcpx-service.sh
# run_step "opencode-service" 300 bash /home/hatch/tools/install-opencode-service.sh
# DISABLED by Drew 2026-10-28: board-agent autostart off on the sandbox
# (General Board unused — no real posts since bring-up 2026-10-23; cleanup
# decision pending). Unit left installed; manual start still works.
# run_step "board-agent-service" 180 bash /home/hatch/tools/install-board-agent-service.sh
# DISABLED by Drew 2026-10-25 (20:52 follow-up): muse-proxy autostart off
# (also removed from proxy-supervisor config). Do not re-enable.
# run_step "muse-proxy-service" 180 bash /home/hatch/tools/install-muse-proxy-service.sh
# DISABLED by Drew 2026-10-25: agy-proxy autostart off (also removed from
# proxy-supervisor config). Do not re-enable.
# run_step "agy-proxy-service" 180 bash /home/hatch/tools/install-agy-proxy-service.sh
# DISABLED by Drew 2026-10-25 (20:52 follow-up): commandcode-proxy +
# claude-code-proxy autostart off (also removed from proxy-supervisor
# config). Do not re-enable.
# run_step "commandcode-proxy-service" 180 bash /home/hatch/tools/install-commandcode-proxy-service.sh
# run_step "claude-code-proxy-service" 180 bash /home/hatch/tools/install-claude-code-proxy-service.sh
# proxy-supervisor: removed from the boot machinery entirely (Drew
# 2026-11-05) — the dormant code stays in tools/proxy-supervisor/ as
# history; nothing at boot installs or checks it. See code#5974.
run_step "bash-wrapper" 120 bash /home/hatch/tools/install-bash-wrapper.sh
# Deferred heavy work: mcpx-servers performs unpinned network installs
# (npm/go/gh/Chrome downloads; 119s under load on 2026-10-25) and used
# to sit ahead of every service restore. mcpx-service above skips
# quietly if the daemon binary is absent, and services-verify (last)
# re-runs its installer, so a cold mcpx still converges within the run.
# DISABLED by Drew 2026-10-25: mcpx-servers gated with the mcpx service
# above (no daemon to serve them while mcpx autostart is off). Do not re-enable.
# run_step "mcpx-servers" 900 bash /home/hatch/tools/install-mcpx-servers.sh
run_step "go-check" 60 bash -c '[ -x /home/hatch/tools/go/bin/go ] && /home/hatch/tools/go/bin/go version'
run_step "rust-check" 60 bash -c 'export CARGO_HOME=/home/hatch/.cargo RUSTUP_HOME=/home/hatch/.rustup; [ -x /home/hatch/.cargo/bin/cargo ] && /home/hatch/.cargo/bin/cargo --version'
# (future restore steps go here as run_step lines)
run_step "services-verify" 900 bash /home/hatch/tools/verify-services.sh

# --- Deferred telemetry (measured only after every restore step) ---
# Every command bounded; the values land in STATUS/JSONL under the
# same keys as always (nix_persist_size, net_cache, quota, ...). See
# the snapshot comment near the top for why this no longer runs first.
# nix-persist size: NOT measured here anymore (Drew ruling 2026-11-05,
# code#5701). The detached cache-file measurement that replaced the
# in-init du was dropped entirely: the value read "unknown" 138 times,
# nothing consumed the cache file, and the code#5925 telemetry rollup
# covers disk usage via the cache-writer pattern. NIX_SIZE keeps its
# truthful "unknown" default from the snapshot block above, so the
# nix_persist_size key still lands in STATUS/JSONL.
if timeout 10 curl -sI https://cache.nixos.org/ 2>/dev/null | head -1 | grep -q "200"; then
  NET_OK="yes"
  # 3 latency samples in PARALLEL (was sequential: wall time was the SUM
  # of 3 round trips — with the logged per-sample average at 7.5s under
  # boot load that was ~22s of the 97s run on 2026-11-04; parallel wall
  # time is the MAX of the three, and the averaged value is unchanged).
  NET_LAT=$(
    LAT_TMP=$(mktemp -d) || LAT_TMP=""
    if [ -z "$LAT_TMP" ]; then
      # Empty LAT_TMP would write/remove /1 /2 /3 at the filesystem
      # root; degrade to null latency instead (#24218).
      echo "null"
    else
      for i in 1 2 3; do
        (curl -s -o /dev/null -w "%{time_total}\n" --max-time 10 https://cache.nixos.org/ 2>/dev/null || echo "0") >"$LAT_TMP/$i" &
      done
      wait
      cat "$LAT_TMP/1" "$LAT_TMP/2" "$LAT_TMP/3" 2>/dev/null | awk '$1>0{sum+=$1;n++} END{if(n>0)printf "%.3f", sum/n; else print "null"}'
      rm -f "$LAT_TMP/1" "$LAT_TMP/2" "$LAT_TMP/3"
      rmdir "$LAT_TMP" 2>/dev/null
    fi
  )
fi

# --- Post-init health snapshot ---
NIX_VERSION=$(timeout 15 nix --version 2>/dev/null || echo "nix_broken")
STORE_PATHS=$(timeout 30 ls /nix/store 2>/dev/null | wc -l || echo 0)
PROFILE_PKGS=$(timeout 30 ls /nix/var/nix/profiles/default/bin 2>/dev/null | wc -l || echo 0)

QUOTA=$(timeout 30 /opt/hatch/bin/subscription-status status 2>/dev/null | tr '\n' '; ' || echo "quota query failed")

END_DT=$(date '+%Y-%m-%d %H:%M:%S %Z')
END_EPOCH=$(date +%s)
INIT_SECS=$((END_EPOCH - START_EPOCH))

# --- Airthings monitor: reinstall systemd units if missing ---
# /etc/systemd/system does not survive sandbox recycles; the units live in
# the persistent repo and install.sh is idempotent.
ATM_DIR=/home/hatch/hatch-personal/scripts/airthings-monitor
if [ -x "$ATM_DIR/install.sh" ]; then
  if ! systemctl is-active --quiet airthings-monitor.timer 2>/dev/null; then
    echo "[$(date '+%Y-%m-%d %H:%M:%S %Z')] init: restoring airthings-monitor timer" >>"$LOG"
    timeout 120 "$ATM_DIR/install.sh" >>"$LOG" 2>&1 || FAILURES=$((FAILURES + 1))
  fi
fi

# --- Fleet units: reinstall systemd units if missing ---
# Same pattern as Airthings above; the units live in the persistent repo.
FU_DIR=/home/hatch/hatch-personal/scripts/fleet-units
if [ -x "$FU_DIR/install.sh" ]; then
  if ! systemctl is-active --quiet init-ensure.timer 2>/dev/null; then
    echo "[$(date '+%Y-%m-%d %H:%M:%S %Z')] init: restoring fleet units" >>"$LOG"
    timeout 120 "$FU_DIR/install.sh" >>"$LOG" 2>&1 || FAILURES=$((FAILURES + 1))
  fi
fi

# --- Charge-inputs fetcher: reinstall systemd units if missing ---
# Same pattern as above; the units + installer live in hatch-personal
# (scripts/charge-inputs-fetcher). Stages Plaid/Gmail CLI responses and
# pushes them to the laptop charge-candidates producer (code#4641).
CF_DIR=/home/hatch/hatch-personal/scripts/charge-inputs-fetcher
if [ -x "$CF_DIR/install.sh" ]; then
  if ! systemctl is-active --quiet charge-inputs-fetcher.timer 2>/dev/null; then
    echo "[$(date '+%Y-%m-%d %H:%M:%S %Z')] init: restoring charge-inputs-fetcher timer" >>"$LOG"
    timeout 120 "$CF_DIR/install.sh" >>"$LOG" 2>&1 || FAILURES=$((FAILURES + 1))
  fi
fi

# --- Fleet-feed collector: RETIRED on the sandbox (2026-11-01, code#3362) ---
# The collector moved to the laptop on 2026-10-31 (code#3363/#3368, pm-stack
# NixOS module). The sandbox timer kept running from the stale pm-feed clone
# and pushed an AA-absent feed (Supabase HTTP 403: its unit predated the
# muse-dev2 ref pin) over the laptop collector's feed every ~5 min. The
# sandbox units + installer are deleted in the repo; do NOT restore them
# here. If fleet-feed-collector units are ever found installed on this
# host again, that is the #3362 regression returning — remove them.

# --- Resource sampler: reinstall systemd unit if missing ---
# Same pattern as above; the unit + installer live in hatch-personal
# (scripts/resource-sampler). 1s load/mem/top-process log to
# ~/logs/resource so the minutes before any crash stay on disk.
RS_DIR=/home/hatch/hatch-personal/scripts/resource-sampler
if [ -x "$RS_DIR/install-sampler-units.sh" ]; then
  if ! systemctl is-active --quiet resource-sampler.service 2>/dev/null; then
    echo "[$(date '+%Y-%m-%d %H:%M:%S %Z')] init: restoring resource sampler" >>"$LOG"
    timeout 120 "$RS_DIR/install-sampler-units.sh" >>"$LOG" 2>&1 || FAILURES=$((FAILURES + 1))
  fi
fi

# --- sysstat collector: reinstall package + systemd units if missing ---
# Same pattern as above; the units + installer live in hatch-personal
# (scripts/sysstat): sysstat-collector (sadc) + pidstat-collector
# (per-PID layer of the telemetry rollup, code#6759 slice 1).
# sadc samples every 2 min to ~/logs/sysstat (the
# distro's own /var/log/sysstat does not survive recycles). Complements
# the resource sampler with CPU split, disk and network stats (Drew,
# 2026-11-04). The apt reinstall can take a few minutes, hence 600s.
SS_DIR=/home/hatch/hatch-personal/scripts/sysstat
if [ -x "$SS_DIR/install-sysstat-units.sh" ]; then
  if ! systemctl is-active --quiet sysstat-collector.service 2>/dev/null || ! systemctl is-active --quiet pidstat-collector.service 2>/dev/null; then
    echo "[$(date '+%Y-%m-%d %H:%M:%S %Z')] init: restoring sysstat collector" >>"$LOG"
    # Apt-lock contention is NOT an init failure (2026-11-04): the sandbox
    # platform's post-boot os-intent replay holds /var/lib/apt/lists/lock
    # for many minutes after every recycle, so this installer's apt-get
    # fails instantly on the lock in essentially every boot. Counting it
    # kept FAILURES>=1 forever -> boot marker never written -> init-ensure
    # re-spawned the full init (~65s, incl. a 60s nix-persist du) on every
    # agent prelude, all day, in every boot. A lock collision is now a
    # DEFER: logged, not counted, and a detached retry converges the
    # collector once the lock frees. Real installer failures still count.
    # Mirror stalls are NOT an init failure either (2026-11-05): the
    # platform-managed ubuntu.sources lists mirror.cogentco.com as a
    # second URI, and through this sandbox's egress that mirror
    # intermittently accepts connections and never answers, so
    # apt-get update can stall for many minutes per run — sometimes
    # past the 600s budget (timeout exit 124), sometimes crawling
    # through just under it (boot 139684af needed 5 runs / ~55 min to
    # converge; bda69755 needed 3 runs / ~28 min). A fetch stall is
    # the same weather as the apt lock: DEFER + detached retry, never
    # a counted failure — counting it kept FAILURES>=1 (and the boot
    # marker unwritten, so init-ensure re-spawned the full init on
    # every prelude) until the mirror happened to answer.
    SS_TMP=$(mktemp) || SS_TMP=""
    if [ -z "$SS_TMP" ]; then
      echo "[$(date '+%Y-%m-%d %H:%M:%S %Z')] init: sysstat restore FAILED (mktemp could not create log temp file)" >>"$LOG"
      FAILURES=$((FAILURES + 1))
    else
      timeout 600 "$SS_DIR/install-sysstat-units.sh" >>"$SS_TMP" 2>&1
      SS_EXIT=$?
      cat "$SS_TMP" >>"$LOG"
      if [ "$SS_EXIT" -ne 0 ]; then
        if grep -q "Could not get lock\|Unable to lock directory" "$SS_TMP"; then
          echo "[$(date '+%Y-%m-%d %H:%M:%S %Z')] init: sysstat restore DEFERRED (apt lock held by another process — not counted as a failure; detached retry queued)" >>"$LOG"
          setsid nohup bash -c 'for i in 1 2 3 4 5 6; do sleep 300; if systemctl is-active --quiet sysstat-collector.service && systemctl is-active --quiet pidstat-collector.service; then exit 0; fi; /home/hatch/hatch-personal/scripts/sysstat/install-sysstat-units.sh >> /home/hatch/logs/init.log 2>&1 && exit 0; done' </dev/null >/dev/null 2>&1 &
        elif [ "$SS_EXIT" -eq 124 ] || grep -q "Failed to fetch\|Some index files failed to download" "$SS_TMP"; then
          echo "[$(date '+%Y-%m-%d %H:%M:%S %Z')] init: sysstat restore DEFERRED (apt fetch stalled or failed — mirror/network weather, exit $SS_EXIT; not counted as a failure; detached retry queued)" >>"$LOG"
          setsid nohup bash -c 'for i in 1 2 3 4 5 6; do sleep 300; if systemctl is-active --quiet sysstat-collector.service && systemctl is-active --quiet pidstat-collector.service; then exit 0; fi; /home/hatch/hatch-personal/scripts/sysstat/install-sysstat-units.sh >> /home/hatch/logs/init.log 2>&1 && exit 0; done' </dev/null >/dev/null 2>&1 &
        else
          FAILURES=$((FAILURES + 1))
        fi
      fi
      rm -f "$SS_TMP"
    fi
  fi
fi

# --- tree-size cache writer: reinstall systemd unit if missing ---
# Same pattern as above; the unit + installer live in hatch-personal
# (scripts/tree-size). The telemetry rollup's directory-usage layer
# (code#5925 row 5, code#6759 tree-size slice): throttled detached du
# per watched tree -> value+timestamp cache files in ~/logs/tree-size,
# consumed via tree-size-read.sh with the age attached. No apt step
# (du is coreutils), so this restore is fast and failures count.
TS_DIR=/home/hatch/hatch-personal/scripts/tree-size
if [ -x "$TS_DIR/install-tree-size-units.sh" ]; then
  if ! systemctl is-active --quiet tree-size-writer.service 2>/dev/null; then
    echo "[$(date '+%Y-%m-%d %H:%M:%S %Z')] init: restoring tree-size cache writer" >>"$LOG"
    timeout 120 "$TS_DIR/install-tree-size-units.sh" >>"$LOG" 2>&1 || FAILURES=$((FAILURES + 1))
  fi
fi

# --- Hatch-personal autocommit: reinstall systemd units if missing ---
# Same pattern as above; the units + installer live in hatch-personal
# (scripts/hatch-autocommit). Commit+push of everything uncommitted in
# hatch-personal every 45 minutes (cadence raised from 5 min on
# 2026-11-15, Drew's ruling — churn-forensics option 6).
AC_DIR=/home/hatch/hatch-personal/scripts/hatch-autocommit
if [ -x "$AC_DIR/install-autocommit-units.sh" ]; then
  if ! systemctl is-active --quiet hatch-autocommit.timer 2>/dev/null; then
    echo "[$(date '+%Y-%m-%d %H:%M:%S %Z')] init: restoring hatch-autocommit timer" >>"$LOG"
    timeout 120 "$AC_DIR/install-autocommit-units.sh" >>"$LOG" 2>&1 || FAILURES=$((FAILURES + 1))
  fi
fi

# --- Sandbox state + home backups: restored EARLY in this script ---
# (immediately after FAILURES is initialised, before the heavy
# run_step critical path — hatch-personal#69), together with their
# watchdog (scripts/sandbox-backup-watchdog, which re-verifies both
# timers every 15 minutes). The units + installers live in
# hatch-personal (scripts/sandbox-state-backup: daily restic backup of
# ~/.config to R2, config never committed to git, Drew 2026-10-28;
# scripts/sandbox-home-backup: daily restic backup of ALL of
# /home/hatch to R2 — Drew's directive 2026-10-31 after the
# config-only backup's gap cost 8,261 ~/agents originals).

# --- Sandbox home mirror: reinstall systemd units if missing ---
# Same pattern as above; units + installer live in hatch-personal
# (scripts/sandbox-home-mirror). Daily rclone-crypt mirror push of
# /home/hatch to R2 staging; the laptop pulls it and runs the restic
# backup of record from there (hatch-personal#50, Drew 2026-11-14:
# backups run from the laptop).
SM_DIR=/home/hatch/hatch-personal/scripts/sandbox-home-mirror
if [ -x "$SM_DIR/install-mirror-units.sh" ]; then
  if ! systemctl is-active --quiet sandbox-home-mirror.timer 2>/dev/null; then
    echo "[$(date '+%Y-%m-%d %H:%M:%S %Z')] init: restoring sandbox-home-mirror timer" >>"$LOG"
    timeout 120 "$SM_DIR/install-mirror-units.sh" >>"$LOG" 2>&1 || FAILURES=$((FAILURES + 1))
  fi
fi

# --- Quota recorder: reinstall systemd units if missing ---
# Same pattern as above; the units + installer live in
# ~/tools/quota-recorder (code#6148). 5-minute Muse subscription
# quota snapshots, file-first with Supabase landing. Until this block
# existed, every recycle silently dropped the recorder — its absence
# produced no init failure signal at all — until a job noticed and
# hand-reinstalled the units. No apt/network dependency, so a genuine
# install failure counts toward FAILURES like the other families.
QR_DIR=/home/hatch/tools/quota-recorder
if [ -x "$QR_DIR/install.sh" ]; then
  if ! systemctl is-active --quiet quota-recorder.timer 2>/dev/null; then
    echo "[$(date '+%Y-%m-%d %H:%M:%S %Z')] init: restoring quota-recorder timer" >>"$LOG"
    timeout 120 "$QR_DIR/install.sh" >>"$LOG" 2>&1 || FAILURES=$((FAILURES + 1))
  fi
fi

# --- Quota recorder: spool freshness (code#8022) ---
# The block above proves the timer exists; this proves ticks are
# LANDING. The file-first spool can stop growing, or records can
# pile up unacked, while the timer stays active — the DB then goes
# quiet with no signal, the silent-gap class #6148 fixed for the
# units, one layer up. spool-freshness.py's thresholds respect the
# recorder's fail-soft contract: a recording gap (or records
# unacked beyond 20 min) is a genuine finding and counts toward
# FAILURES; a transient flush error a later tick self-heals does
# not. Only checked when the timer is active — a missing timer is
# the restore block's finding, not this one's. The verdict also
# lands in ~/logs/init-status as quota_spool=, next to the other
# boot findings. A checker error is logged but never counted: a
# tooling bug must not masquerade as a recorder outage.
QR_SPOOL="unknown"
if systemctl is-active --quiet quota-recorder.timer 2>/dev/null; then
  QR_SPOOL=$(timeout 60 python3 "$QR_DIR/spool-freshness.py" 2>&1) || true
  case "$QR_SPOOL" in
  "ok "*)
    ;;
  STALE:*)
    echo "[$(date '+%Y-%m-%d %H:%M:%S %Z')] init: quota-recorder spool stale — $QR_SPOOL" >>"$LOG"
    FAILURES=$((FAILURES + 1))
    ;;
  *)
    echo "[$(date '+%Y-%m-%d %H:%M:%S %Z')] init: quota-recorder spool freshness check errored — $QR_SPOOL" >>"$LOG"
    ;;
  esac
fi

if [ "$FAILURES" -eq 0 ]; then RESULT="SUCCESS"; else RESULT="FAILURES=$FAILURES"; fi
{
  echo "boot_datetime=$BOOT_TIME"
  echo "boot_id=$BOOT_ID"
  echo "start_datetime=$START_DT"
  echo "end_datetime=$END_DT"
  echo "init_seconds=$INIT_SECS"
  echo "result=$RESULT"
  echo "kernel=$KERNEL"
  echo "os=$OS_VER"
  echo "disk_home=$DISK_HOME"
  echo "nix_persist_size=$NIX_SIZE"
  echo "nix_version=$NIX_VERSION"
  echo "store_paths=$STORE_PATHS"
  echo "profile_bins=$PROFILE_PKGS"
  echo "net_cache=$NET_OK"
  echo "quota=$QUOTA"
  echo "quota_spool=$QR_SPOOL"
} >"$STATUS"
echo "[$END_DT] init: END result=$RESULT init_secs=$INIT_SECS nix=$NIX_VERSION store_paths=$STORE_PATHS profile_bins=$PROFILE_PKGS nix_persist=$NIX_SIZE net_cache=$NET_OK net_lat_s=$NET_LAT quota=[$QUOTA]" >>"$LOG"

# --- Compact JSON telemetry (one line per boot, machine-parseable) ---
JSONL=$LOG_DIR/init.jsonl
# Escape quotes for JSON
json_esc() { printf '%s' "$1" | sed 's/\\/\\\\/g; s/"/\\"/g'; }
{
  printf '{"ts":"%s","boot_id":"%s","boot_time":"%s","prev_boot_id":"%s","result":"%s","init_secs":%d,' \
    "$(json_esc "$END_DT")" "$(json_esc "$BOOT_ID")" "$(json_esc "$BOOT_TIME")" "$(json_esc "$PREV_BOOT_ID")" "$(json_esc "$RESULT")" "$INIT_SECS"
  printf '"kernel":"%s","os":"%s","cpus":"%s","mem":"%s","disk_home":"%s","nix_persist":"%s",' \
    "$(json_esc "$KERNEL")" "$(json_esc "$OS_VER")" "$(json_esc "$CPU_COUNT")" "$(json_esc "$MEM_TOTAL")" "$(json_esc "$DISK_HOME")" "$(json_esc "$NIX_SIZE")"
  printf '"net_ok":"%s","net_lat_s":%s,"nix_version":"%s","store_paths":%s,"profile_bins":%s}\n' \
    "$(json_esc "$NET_OK")" "$NET_LAT" "$(json_esc "$NIX_VERSION")" "$STORE_PATHS" "$PROFILE_PKGS"
} >>"$JSONL"

# --- Platform-shipped backup sync: detached launch, once per boot ---
# Platform deployments replace the /opt trees wholesale at recycle
# time, so the preservation sync (mirror /opt/muse/skills,
# /opt/hatch/connectors, ~/docs + the /opt/hatch/bin manifest into
# hatch-personal/platform-shipped-NOT-MINE) belongs here, at the end
# of init — after every restore has run and the platform trees are
# final for this boot — not in an agent-layer cron (Drew, 2026-11-08).
# The sync takes ~2 min (bin hashing dominates), so it launches
# DETACHED in the sysstat-retry setsid/nohup pattern and never blocks
# init's exit. Guarded per boot by a marker file (same convention as
# $MARKER): a retried init for the same boot does not relaunch it.
# The script itself no-ops when nothing changed.
# Output: ~/logs/platform-shipped-sync.log
SYNC_MARKER=$LOG_DIR/.platform-sync-boot-id
SYNC_LOG=$LOG_DIR/platform-shipped-sync.log
SYNC_SCRIPT=/home/hatch/hatch-personal/scripts/sync-platform-shipped.sh
if [ -x "$SYNC_SCRIPT" ]; then
  if [ -f "$SYNC_MARKER" ] && [ "$(cat "$SYNC_MARKER" 2>/dev/null || echo none)" = "$BOOT_ID" ]; then
    echo "[$(date '+%Y-%m-%d %H:%M:%S %Z')] init: platform-shipped sync already launched for boot $BOOT_ID, skipping" >>"$LOG"
  else
    echo "$BOOT_ID" >"$SYNC_MARKER"
    echo "[$(date '+%Y-%m-%d %H:%M:%S %Z')] init: launching platform-shipped sync detached (log: $SYNC_LOG)" >>"$LOG"
    echo "[$(date '+%Y-%m-%d %H:%M:%S %Z')] platform-sync: launched by init for boot $BOOT_ID" >>"$SYNC_LOG"
    # 9>&- : the detached child must not inherit (and hold) init's flock fd.
    setsid nohup bash "$SYNC_SCRIPT" >>"$SYNC_LOG" 2>&1 </dev/null 9>&- &
  fi
fi

if [ "$FAILURES" -eq 0 ]; then
  echo "$BOOT_ID" >"$MARKER" # only mark clean boots; failures retry next poll
  exit 0
else
  exit 1
fi
