#!/usr/bin/env bash
# Run the Roc library expect() tests (RocJson, Screen, Key) with the
# pinned Roc compiler (#813). Invoked as `bash scripts/roc-test.sh` by
# the roc-test just recipe: a just shebang recipe cannot execute in
# the Nix check sandbox, which has no /usr/bin/env (os error 2).
# Usage: roc-test.sh
#   Accepts no positional arguments.
set -euo pipefail

usage() {
  echo "Usage: roc-test.sh" >&2
}

if [[ $# -ne 0 ]]; then
  usage
  echo "Error: unaccounted argument(s): $*" >&2
  exit 1
fi

# Resolve symlinks before anchoring (#23921): dirname of the
# invocation path is the symlink's tree, not this script's tree, so a
# symlinked invocation would run/certify the wrong tree.
script_path="$(readlink -f "$0")" || script_path=""
if [[ -z $script_path ]]; then
  echo "error: cannot resolve script path: ${BASH_SOURCE[0]}" >&2
  exit 1
fi
cd "$(dirname "$script_path")/.."

if ! command -v roc >/dev/null 2>&1; then
  echo "roc-test: the pinned Roc compiler (nix/roc.nix) is not on PATH." >&2
  echo "roc-test: run inside 'nix develop' or the roc-test flake check — refusing to skip silently (#813)." >&2
  exit 1
fi
echo "roc-test: $(roc version)"
python3 scripts/check_roc_zero_dependencies.py
ROC_BIN="$(command -v roc)"
roc_test_jobs="${ROC_TEST_JOBS:-}"
if [[ -z $roc_test_jobs ]]; then
  roc_test_jobs="$(nproc 2>/dev/null || getconf _NPROCESSORS_ONLN 2>/dev/null || echo 1)"
fi
if [[ ! $roc_test_jobs =~ ^[1-9][0-9]*$ ]]; then
  echo "roc-test: ROC_TEST_JOBS must be a positive integer, got '$roc_test_jobs'" >&2
  exit 2
fi
roc_tmp="$(mktemp -d)" || roc_tmp=""
if [[ -z $roc_tmp || ! -d $roc_tmp ]]; then
  echo "roc-test: mktemp -d failed" >&2
  exit 1
fi
trap 'rm -rf "$roc_tmp"' EXIT
roc_queue_file="$roc_tmp/queue.nul"
: >"$roc_queue_file"
roc_total_passed=0
roc_total_failed=0
roc_batch_seq=0

roc() {
  if [[ $# -eq 2 && $1 == "test" ]]; then
    printf '%s\0' "$2" >>"$roc_queue_file"
    return 0
  fi
  "$ROC_BIN" "$@"
}

flush_roc_queue() {
  local -a targets=() active_pids=()
  local target idx log_dir job_tmp running=0 rc failed=0
  if [[ ! -s $roc_queue_file ]]; then
    return 0
  fi
  while IFS= read -r -d '' target; do
    targets+=("$target")
  done <"$roc_queue_file"
  : >"$roc_queue_file"
  if ((${#targets[@]} == 0)); then
    return 0
  fi
  roc_batch_seq=$((roc_batch_seq + 1))
  log_dir="$roc_tmp/batch-$roc_batch_seq"
  mkdir -p "$log_dir"
  echo "roc-test: running ${#targets[@]} roc test target(s) (batch $roc_batch_seq, jobs=$roc_test_jobs)"
  for idx in "${!targets[@]}"; do
    target="${targets[$idx]}"
    job_tmp="$log_dir/$idx.tmp"
    mkdir -p "$job_tmp"
    (
      set +e
      TMPDIR="$job_tmp" "$ROC_BIN" test "$target" >"$log_dir/$idx.log" 2>&1
      echo "$?" >"$log_dir/$idx.rc"
    ) &
    active_pids+=("$!")
    running=$((running + 1))
    if ((running >= roc_test_jobs)); then
      if ((BASH_VERSINFO[0] > 4 || (BASH_VERSINFO[0] == 4 && BASH_VERSINFO[1] >= 3))); then
        wait -n || true
      else
        wait "${active_pids[0]}" || true
        active_pids=("${active_pids[@]:1}")
      fi
      running=$((running - 1))
    fi
  done
  wait || true
  for idx in "${!targets[@]}"; do
    target="${targets[$idx]}"
    rc="$(cat "$log_dir/$idx.rc" 2>/dev/null || echo 1)"
    if [[ $rc -eq 0 ]]; then
      roc_total_passed=$((roc_total_passed + 1))
    else
      roc_total_failed=$((roc_total_failed + 1))
      failed=1
      echo "=== FAIL (exit $rc): roc test $target ===" >&2
      cat "$log_dir/$idx.log" >&2 || true
    fi
  done
  if ((failed != 0)); then
    echo "roc-test: batch $roc_batch_seq had failures (continuing remaining batches)" >&2
  fi
}

echo "=== Calendar: external recurrence model and consumers (#26120) ==="
roc test packages/id-calendar-recurrence/tests/package.roc
echo "=== Personal Calendar: external daily/yearly command oracle (#26120) ==="
roc test scripts/roc-fixtures/calendar-app/package.roc
echo "=== Battleship: external checkpoint and public commitment transcript (#26103) ==="
roc test scripts/roc-fixtures/battleship-transcript/package.roc

echo "=== Mind Map: external rooted-tree and edit-order witness (#23194) ==="
roc test scripts/roc-fixtures/mind-map-tree/package.roc

echo "=== Sketch: external checkpoint, undo and attributed redo (#23194) ==="
roc test scripts/roc-fixtures/sketch-app/package.roc
for module in RocJson RocList RocNum RocApart RocText RocGrid Ui Line Screen Key Term RocCap Viewer Pointer; do
  echo "=== roc test examples/roc-world/${module}.roc ==="
  roc test "examples/roc-world/${module}.roc"
done
echo "=== Layout: external split geometry consumer (#26133) ==="
roc test packages/id-layout/tests/package.roc
echo "=== viewer identity: exported package consumer and model-based identity matrix (#21985) ==="
roc test examples/roc-world/viewer-tests/package.roc
flush_roc_queue
echo "=== key-parity: kitty-disambiguate-v1 corpus vs the actual Roc decoder (#787 Slice D) ==="
bash scripts/key-parity-test.sh
echo "=== term-parity: paint-primary fixtures vs the actual Roc Term contract (#14861 slice 2) ==="
bash scripts/term-parity-test.sh
echo "=== roc-cap-demo: capability-dependent library + app, both negative tests (#5957) ==="
bash examples/roc-cap-demo/roc-cap-demo-test.sh
echo "=== QR: independent matrix and portable encoder consumer (#26130) ==="
roc test packages/id-qr/tests/package.roc
echo "=== Colony and Orbit: public game conservation and tick-order witnesses (#23193) ==="
roc test scripts/roc-fixtures/colony-ledger/package.roc
roc test scripts/roc-fixtures/orbit-tick/package.roc
echo "=== Burrow: blocked dig replay witness (#23124) ==="
roc test scripts/roc-fixtures/burrow-blocked-dig/package.roc
echo "=== Cells: sparse ECS checkpoint and next-generation witness (#23037) ==="
roc test scripts/roc-fixtures/cells-blinker/package.roc

echo "=== id-currency-quote: synthetic captured-rate importing fixture (#19948) ==="
roc test packages/id-currency-quote/tests/package.roc
echo "=== Portions: external fixed-point package consumer (#26133) ==="
roc test scripts/roc-fixtures/portions/package.roc
echo "=== Starter witness: cross-package consumer behaviors (#26133) ==="
roc test packages/id-starter-witness/package.roc
echo "=== id-journal: immutable typed append descriptor model (#21986) ==="
roc test packages/id-journal/tests/package.roc
echo "=== id-ui: typed embed-slot kinds and layout modes (#21988) ==="
roc test packages/id-ui/tests/package.roc
echo "=== RSS/Atom feed reader: portable parser consumer (#26127) ==="
roc test packages/id-feed-reader/tests/package.roc
echo "=== SemVer: portable precedence consumer (#26055) ==="
roc test packages/id-semver/tests/package.roc
echo "=== SemVer Range Calculator app (#26055) ==="
roc test apps/semver-range/core/main.roc
echo "=== Seeded RNG: legacy dice replay consumer (#26099) ==="
roc test packages/id-rng/tests/package.roc
echo "=== Midway kit: key tapes and completion records (#29525) ==="
roc test packages/id-midway-kit/tests/package.roc
echo "=== Playing cards: shared 52-card deck consumer (#26157) ==="
roc test packages/id-cards/tests/package.roc

echo "=== Hidden view: concealed-hand non-interference (#26103) ==="
roc test packages/id-hidden-view/tests/package.roc
echo "=== Base encodings: hex, base32, base58 and base64 vectors (#26058) ==="
roc test packages/id-encoding/package.roc
roc test packages/id-encoding/tests/package.roc
echo "=== Hashes: MD5, SHA-1, SHA-256, BLAKE3 and CRC-32 vectors (#26050) ==="
roc test packages/id-hash/package.roc
roc test packages/id-hash/tests/package.roc
echo "=== JSON text: format, members and string escapes (#26061) ==="
roc test packages/id-json/package.roc
roc test packages/id-json/tests/package.roc
echo "=== Shared pure kits: codec, color, text, ratios, circuits, finance and spatial ==="
roc test packages/id-codec/tests/package.roc
roc test packages/id-color/tests/package.roc
roc test packages/id-text-tools/tests/package.roc
roc test packages/id-ratio-recipe/tests/package.roc
roc test packages/id-circuits/tests/package.roc
roc test packages/id-finance/tests/package.roc
roc test packages/id-odds/tests/package.roc
roc test packages/id-schedule/tests/package.roc
roc test packages/id-audio-mml/tests/package.roc
roc test packages/id-archivists-conspiracy/tests/package.roc
roc test packages/id-spatial/tests/package.roc
roc test packages/id-pathfinding/tests/package.roc
echo "=== Graph, runtime and utility consumers (#34330) ==="
roc test packages/id-foundation/tests/package.roc
roc test packages/id-graph/tests/package.roc
roc test packages/id-live/tests/package.roc
roc test packages/id-runtime/tests/package.roc
roc test packages/id-social/tests/package.roc
roc test packages/id-sync/tests/package.roc
roc test packages/id-utility-kit/tests/package.roc
echo "=== App and simulation consumers (#34330) ==="
roc test packages/id-app-kit/tests/package.roc
roc test packages/id-directional-input/tests/package.roc
roc test packages/id-economy/tests/package.roc
roc test packages/id-replay-overlay/tests/package.roc
roc test packages/id-scene/tests/package.roc
roc test packages/id-sim-sdk/tests/package.roc
echo "=== Shared app primitives, transclusion, and domain API consumers ==="
roc test packages/id-app-primitives/tests/package.roc
roc test packages/id-transclude/tests/package.roc
roc test packages/id-qotd-api/tests/package.roc
roc test packages/id-vault-api/tests/package.roc
roc test packages/id-issue-board-api/tests/package.roc
roc test packages/id-workspace-pages-api/tests/package.roc
roc test packages/id-social-api/tests/package.roc
roc test packages/id-productivity-api/tests/package.roc
flush_roc_queue
echo "=== Portable Roc libraries, starter and relocated consumer imports ==="
python3 scripts/test_roc_kit.py
python3 scripts/test_roc_kit_catalog.py
python3 scripts/test_roc_package_conformance.py
echo "=== Roc package inventory and documented zero-dependency guard ==="
python3 scripts/test_roc_package_import_policy.py
python3 scripts/test_roc_shared_helper_guard.py
python3 scripts/roc_shared_helper_guard.py
python3 scripts/test_roc_package_modules.py
python3 scripts/roc_package_modules.py
python3 scripts/test_roc_app_host_shape.py
python3 scripts/roc_app_host_shape.py
python3 scripts/test_roc_changed_scope.py
python3 scripts/roc_package_import_policy.py --require-zero-dependency id-sim-sdk --require-zero-dependency id-codec --require-zero-dependency id-color --require-zero-dependency id-text-tools --require-zero-dependency id-ratio-recipe --require-zero-dependency id-circuits --require-zero-dependency id-spatial --require-zero-dependency id-odds --require-zero-dependency id-schedule --require-zero-dependency id-audio-mml --require-zero-dependency id-archivists-conspiracy --require-tier id-app-kit=platform --require-tier id-graph=platform --require-tier id-midway-kit=platform
echo "=== App packaging parity: declared platforms match entry points (#23089) ==="
python3 scripts/test_roc_app_packaging_parity.py
python3 scripts/roc_app_packaging_parity.py
echo "=== 5-host app compatibility matrix guard ==="
python3 -I scripts/roc-kit.py matrix --verify --json >/dev/null
echo "=== Generated Roc host ABI drift gate ==="
python3 scripts/test_roc_abi_check.py
echo "=== Shared WASM size budget (#26091) ==="
python3 scripts/test_wasm_size_budget.py
python3 scripts/test_compact_dependency_closure.py
python3 scripts/roc_abi_check.py
for app in awg-wire-drop base-encoding-inspect bill-split bookmarks compound-growth concrete-gravel-calc \
  cron-explain drive-time env-config-audit file-drop-share floor-pack focus-blocks gear-pulley-ratio hash-checksum \
  http-request-craft jwt-inspect loan-debt-amortizer log-trace-slicer lumber-boardfoot markdown-table-pivot \
  mortgage-refinance paint-plan password-entropy paste-vault power-cost print-fit reading-pace recipe-scaler regex-glob-test \
  sale-price savings-goal screen-dpi-aspect seed-germination-planner shift-hours stitch-row-counter trip-cost unit-price \
  ups-runtime url-codec wireguard-planner yarn-yardage-scaler; do
  echo "=== roc test apps/$app/core/main.roc ==="
  roc test "apps/$app/core/main.roc"
done
echo "=== Epoch & Duration Converter (#26067) ==="
roc test apps/epoch-time-convert/core/main.roc
echo "=== Subnet, CIDR & IPv6 Calculator (#26032) ==="
roc test apps/subnet-cidr/core/main.roc
echo "=== LoRa Link-Budget Calculator (#26020) ==="
roc test apps/lora-link-budget/core/main.roc
echo "=== Date Difference & Business Days (#26192) ==="
roc test apps/date-business-days/core/main.roc
echo "=== Twin-Stick Arena (#26060) ==="
roc test apps/twinstick-arena/game/main.roc
echo "=== Rogue FOV Dungeon (#26009) ==="
roc test apps/rogue-fov-dungeon/game/main.roc
echo "=== Sonar Hunt (#26106) ==="
roc test apps/sonar-hunt/game/main.roc
echo "=== Defender Scroll (#26047) ==="
roc test apps/defender-scroll/game/main.roc
echo "=== Tempest Tunnel (#26025) ==="
roc test apps/tempest-tunnel/game/main.roc
echo "=== Lunar Lander (#25997) ==="
roc test apps/lunar-lander/game/main.roc
echo "=== Snake Arena (#26001) ==="
roc test apps/snake-arena/game/main.roc
echo "=== Rhythm Lanes (#26012) ==="
roc test apps/rhythm-lanes/game/main.roc
echo "=== Ant Colony (#26072) ==="
roc test apps/ant-colony-sim/game/main.roc
echo "=== Dice Notation & Probability Lab (#26180) ==="
roc test apps/dice-notation-lab/core/main.roc
echo "=== Wallpaper Roll Estimator (#26119) ==="
roc test apps/wallpaper-rolls/core/main.roc
echo "=== Moving Load Estimator (#26194) ==="
roc test apps/moving-load-estimator/core/main.roc
echo "=== PWM, Duty Cycle & Frequency Calculator (#26082) ==="
roc test apps/pwm-frequency/core/main.roc
echo "=== Serial Baud & UART Timing (#26086) ==="
roc test apps/serial-baud-timing/core/main.roc
echo "=== HTTP Status & Header Reference (#26079) ==="
roc test apps/http-status-ref/core/main.roc
echo "=== Diff & Patch Hunk Viewer (#26070) ==="
roc test apps/diff-patch-view/core/main.roc
echo "=== word-search seeded state and adapter contract (#26190) ==="
roc test apps/word-search/program/main.roc
echo "=== Mirror Lasers deterministic optics core and replay (#26000) ==="
roc test apps/mirror-lasers/program/main.roc
echo "=== nonogram-picross deals, unique-solution check and moves (#26126) ==="
roc test apps/nonogram-picross/game/main.roc
echo "=== sudoku deals, unique-solution carving and moves (#26159) ==="
roc test apps/sudoku/game/main.roc
echo "=== hitori deals, shading rules and moves (#26231) ==="
roc test apps/hitori/game/main.roc
echo "=== lights-out deals, par, presses and moves (#26148) ==="
roc test apps/lights-out/game/main.roc
echo "=== mahjong-solitaire turtle layout, deals and moves (#26152) ==="
roc test apps/mahjong-solitaire/game/main.roc
echo "=== killer-sudoku cages, deals and moves (#26165) ==="
roc test apps/killer-sudoku/game/main.roc
echo "=== hex-minesweeper boards, safe first reveal, flood fill and moves (#26135) ==="
roc test apps/hex-minesweeper/game/main.roc
echo "=== slitherlink deals, unique-solution check and moves (#26150) ==="
roc test apps/slitherlink/game/main.roc
echo "=== sokoban episodes, pushes, undo and best scores (#26138) ==="
roc test apps/sokoban/game/main.roc
echo "=== peg-solitaire jumps, undo, finish tiers and restore (#26141) ==="
roc test apps/peg-solitaire/game/main.roc
echo "=== pair-paths deals, path rules, cuts and the win (#26238) ==="
roc test apps/pair-paths/game/main.roc
echo "=== oh-hell ladder, exact bids, trump, hidden hands and restore (#26262) ==="
roc test apps/oh-hell/core/main.roc
echo "=== Bridge legal actions, seat visibility and restored browser view (#36101) ==="
roc test apps/bridge/core/main.roc
echo "=== koi-koi month matching, yaku, koi-koi calls, hidden hands and restore (#26277) ==="
roc test apps/koi-koi/core/main.roc
echo "=== skat auction, skat exchange, contracts, scoring, hidden hands and restore (#26265) ==="
roc test apps/skat/core/main.roc
echo "=== pinochle auction, meld, tricks, counters, scoring and restore (#26247) ==="
roc test apps/pinochle/core/main.roc
echo "=== mexican-train deal, trains, markers, doubles, scoring and restore (#26255) ==="
roc test apps/mexican-train/core/main.roc
echo "=== masyu pearls, flips, single loop, hints and restore (#26227) ==="
roc test apps/masyu/core/main.roc
echo "=== kakuro shapes, sums, pencil marks, checks, hints and restore (#26129) ==="
roc test apps/kakuro/core/main.roc
echo "=== pentomino-tiling orientations, boards, placing, hints and restore (#26212) ==="
roc test apps/pentomino-tiling/core/main.roc
echo "=== fillomino deals, region check and moves (#26234) ==="
roc test apps/fillomino/game/main.roc
echo "=== traffic-jam lots, par solutions, slides and undo (#26206) ==="
roc test apps/traffic-jam/game/main.roc
echo "=== joust-flap physics, jousts, eggs, lava troll and a full win (#26051) ==="
roc test apps/joust-flap/game/main.roc
echo "=== horde-survival spawns, weapons, gems, level ups and a full run (#26111) ==="
roc test apps/horde-survival/game/main.roc
echo "=== gauntlet-crawl floors, heroes, shots, generators and a full run (#26063) ==="
roc test apps/gauntlet-crawl/game/main.roc
echo "=== missile-command waves, MIRV splits, chain bursts and a full run (#26022) ==="
roc test apps/missile-command/game/main.roc
echo "=== rummy-500 deal, digging, melds, lay-offs, scoring and restore (#26249) ==="
roc test apps/rummy-500/core/main.roc
echo "=== freecell numbered deals, supermoves and safe auto-play (#26271) ==="
roc test apps/freecell/core/main.roc
echo "=== spider-solitaire deals, runs, hidden cards and restore (#26273) ==="
roc test apps/spider-solitaire/core/main.roc
echo "=== futoshiki unique puzzles, signs, conflicts and restore (#26182) ==="
roc test apps/futoshiki/core/main.roc
echo "=== mastermind scoring, hidden code and restore (#26143) ==="
roc test apps/mastermind/core/main.roc
echo "=== fifteen-puzzle solvable deals, slides and restore (#26154) ==="
roc test apps/fifteen-puzzle/core/main.roc
echo "=== set-daily six-set deals, the set rule, hints and restore (#26202) ==="
roc test apps/set-daily/core/main.roc

echo "=== ohms-led-divider Ohm's law, LED resistor and divider fixtures (#26013) ==="
roc test apps/ohms-led-divider/core/main.roc

echo "=== dipole-antenna dipole, vertical and folded length fixtures (#26023) ==="
roc test apps/dipole-antenna/core/main.roc

echo "=== cribbage deal, pegging, the show, hidden hands and restore (#26240) ==="
roc test apps/cribbage/core/main.roc
echo "=== cube-drills bank, scoring and moves (#26258) ==="
roc test apps/cube-drills/game/main.roc
echo "=== Cryptogram deals, derangement key, hints and snapshots (#26199) ==="
roc test apps/cryptogram/game/main.roc
echo "=== Anagram Arena racks, word list, scoring and snapshots (#26187) ==="
roc test apps/anagram-arena/game/main.roc
echo "=== Wireworld Lab rules, presets, replay and snapshots (#26019) ==="
roc test apps/wireworld-lab/game/main.roc
echo "=== Boids Flock steering, predator, replay and snapshots (#26031) ==="
roc test apps/boids-flock/game/main.roc
echo "=== JSON, KDL & TOML formatter parsing, conversion and snapshots (#26043) ==="
roc test apps/data-schema-format/core/main.roc
echo "=== Stunt Bike Trials physics, runs, ghost and snapshots (#26115) ==="
roc test apps/stunt-bike-trials/game/main.roc
echo "=== KenKen generation, cages, moves and snapshots (#26184) ==="
roc test apps/kenken/game/main.roc
echo "=== Nurikabe generation, marks, win check and snapshots (#26168) ==="
roc test apps/nurikabe/game/main.roc
echo "=== Akari Light Up generation, unique answers, lighting and snapshots (#26224) ==="
roc test apps/akari-lightup/game/main.roc
echo "=== Letter Lattice dice, word search, scoring, clock and snapshots (#26193) ==="
roc test apps/letter-lattice/game/main.roc
echo "=== Canasta deal, pile, melds, going out, scoring and snapshots (#26253) ==="
roc test apps/canasta/game/main.roc
echo "=== Tangram exact geometry, silhouettes, moves, hints and snapshots (#26209) ==="
roc test apps/tangram/game/main.roc
echo "=== Guitar Chord & Scale Finder: chord and scale spelling with fingerings (#26177) ==="
roc test apps/chord-scale-finder/core/main.roc
echo "=== Snippet Share: BLAKE3 content addresses, leases and diffs (#26200) ==="
roc test apps/snippet-share/core/main.roc
echo "=== Paycheck & Withholding Estimator (#26104) ==="
roc test apps/paycheck-estimator/core/main.roc
echo "=== Skyscrapers (#26221) ==="
roc test apps/skyscrapers-puzzle/game/main.roc
echo "=== Kuromasu (#26173) ==="
roc test apps/kuromasu/game/main.roc
echo "=== Hashi Bridges (#26149) ==="
roc test apps/hashi-bridges/game/main.roc
echo "=== shogi rules, drops and checkmate (#26282) ==="
roc test apps/shogi/game/main.roc
echo "=== hnefatafl moves, custodial captures, king capture and escape (#26285) ==="
roc test apps/hnefatafl/game/main.roc
echo "=== quiet-march sealed plans, bridge bids and a full march ==="
roc test apps/quiet-march/game/main.roc
echo "=== falling sand elements, burning and replay (#26090) ==="
roc test apps/falling-sand-lab/game/main.roc
echo "=== traffic flow signals, cars and scoring (#26078) ==="
roc test apps/traffic-flow-sim/game/main.roc
echo "=== gravity slalom physics, gates and replay (#26102) ==="
roc test apps/gravity-slalom/game/main.roc
echo "=== tunnel digger digging, pumping, apples and bot wins (#26054) ==="
roc test apps/tunnel-digger/game/main.roc
echo "=== vector tank movement, shells, enemies and bot wins (#26066) ==="
roc test apps/vector-tank/game/main.roc
echo "=== pinball physics, ramp, lanes, multiball and replay (#26006) ==="
roc test apps/pinball-table/game/main.roc
echo "=== metronome tap tempo, beat times and accents (#26174) ==="
roc test apps/metronome-tap-tempo/core/main.roc
echo "=== room BTU heating load and equipment size (#26128) ==="
roc test apps/btu-sizing/core/main.roc
echo "=== hex tactics rules, shrine hold victory, bot and HistorySave (#26279) ==="
roc test apps/hex-tactics/game/main.roc
echo "=== cart runner replay, pickups, speed, tamper guard and id.backup/v2 (#26003) ==="
roc test apps/cart-runner/game/main.roc
echo "=== morris mill 7-turn win, algebraic moves, bot, undo and saves ==="
roc test apps/morris-mill/game/main.roc
echo "=== chmod-bitmask octal, symbolic, umask, special bits, delta and workspace ==="
roc test apps/chmod-bitmask/core/main.roc
echo "=== grade-gpa-calc needed, gpa, plus/minus, cumul, target and workspace ==="
roc test apps/grade-gpa-calc/core/main.roc
echo "=== PDF: external document and xref consumer (#26130) ==="
roc test packages/id-pdf/tests/package.roc
flush_roc_queue
echo "=== roc-import-policy: #5994 section 4 fixture matrix for the import gate (#10027) ==="
if command -v cargo >/dev/null 2>&1; then
  bash examples/roc-import-policy/roc-import-policy-test.sh
else
  echo "roc-test: cargo not on PATH - the roc-import-policy fixtures run in the cargo test suite (cargo test -p id-caps --test roc_import_policy); not skipped silently."
fi
if ((roc_total_failed != 0)); then
  echo "roc-test: ${roc_total_failed} of $((roc_total_passed + roc_total_failed)) roc test target(s) failed (jobs=$roc_test_jobs)" >&2
  exit 1
fi
echo "roc-test: ${roc_total_passed} roc test target(s) passed (jobs=$roc_test_jobs)"
echo "✓ Roc library expectations passed (RocJson, Screen, Key, Term, RocCap, Viewer; viewer package consumer; roc-cap-demo positive + negative tests; id-currency-quote, id-journal, id-ui package consumers)"
