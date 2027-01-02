#!/usr/bin/env python3
# check_declarations.py — validate cartridge machine declarations under
# pkgs/id/platforms/fantasy-console/ against the format-version-1 schema
# (IDEA-0524, #32083), enforce the #21467 promotion gate before any entry
# may claim ID/Roc app execution platform status, audit the chip8 app's
# scanned footprint against chip8.toml (IDEA-0491, issue #18846), and
# check minimal-profile.toml (IDEA-0453, issue #23024).
#
# Discovers and validates every *.toml declaration in this directory
# (excluding minimal-profile.toml, which is validated as a profile),
# covering all 18 machine declarations for the 20 Epic #31813 systems.
#
# Command-line contract (#3352): this script takes NO arguments.
# Anything on the command line is a usage error (exit 2) decided
# before any file is read. Exit 0 prints CHECK_OK; exit 1 prints
# one FAIL line per violated check.

import re
import sys
import tomllib
import unicodedata
from pathlib import Path

HERE = Path(__file__).resolve().parent
ID_ROOT = HERE.parents[1]

PROFILE_FILENAME = "minimal-profile.toml"
PROFILE_CAPS = ["display.framebuffer", "input.gamepad", "audio.tone", "storage.disk"]
EXPECTED_CHIP8_IMPORTS = ["lib.RocJson", "lib.RocText", "lib.Screen", "rng.Rng"]
ALLOWED_DECLARATION_KINDS = ("cartridge-machine", "fixture-subset", "roc-app-platform")
ALLOWED_COMPATIBILITY_TIERS = (
    "cartridge-runtime",
    "clean-room-subset",
    "homebrew-subset",
    "fixture-preview",
    "id-roc-catalog",
)
CONFORMANCE_GATE_NAME = "id-platform-conformance"
CONFORMANCE_GATE_ISSUE = 21467
PLACEHOLDER_EVIDENCE_TOKEN_RE = re.compile(
    r"(?:^|[^a-z])(?:none|todo|tbd|n/a|pending|unknown|placeholder)(?:$|[^a-z])",
    re.IGNORECASE,
)
NON_FIXED_BYTECODE_MACHINES = (
    ("pyxel", "Python engine, not a fixed bytecode VM"),
    ("liko12", "DiskOS Lua subset interpreter, not a fixed bytecode VM"),
    ("lowres-nx", "structured BASIC subset interpreter, not a fixed bytecode VM"),
)
FORBIDDEN_PREFIXES = (
    "fs.",
    "net.",
    "http.",
    "ws.",
    "time.",
    "random.",
    "clipboard.",
    "exec.",
)
DISALLOWED_IMPORT_PREFIXES = ("io.", "net.", "fs.", "time.", "os.", "http.", "env.")

failures = []


def check(cond, message):
    if not cond:
        failures.append(message)


def is_int(value):
    return isinstance(value, int) and not isinstance(value, bool)


def is_non_empty_str(value):
    return isinstance(value, str) and bool(value.strip())


def has_control_or_format_char(value):
    return any(unicodedata.category(ch) in ("Cc", "Cf") for ch in value)


def load_path(path):
    with open(path, "rb") as fh:
        return tomllib.load(fh)


def load(name):
    return load_path(HERE / name)


def discover_declaration_files(directory=HERE):
    """Return sorted *.toml declaration paths, excluding minimal-profile.toml."""
    return sorted(
        path for path in Path(directory).glob("*.toml") if path.name != PROFILE_FILENAME
    )


# Backward-compatible alias for existing callers.
discover_platform_files = discover_declaration_files


def extract_roc_imports(game_src):
    """Return sorted unique module paths from Roc import statements outside triple-quoted strings."""
    imports = set()
    in_triple = False
    for line in game_src.splitlines():
        stripped = line.lstrip()
        if not in_triple and not stripped.startswith("#"):
            m = re.match(r"^\s*import\s+([\w.-]+)", line)
            if m:
                imports.add(m.group(1))
        i = 0
        in_string = False
        n = len(line)
        while i < n:
            if in_triple:
                if line.startswith('"""', i):
                    in_triple = False
                    i += 3
                    continue
                i += 1
            elif in_string:
                if line[i] == "\\":
                    i += 2
                    continue
                if line[i] == '"':
                    in_string = False
                i += 1
            else:
                if line[i] == "#":
                    break
                if line.startswith('"""', i):
                    in_triple = True
                    i += 3
                    continue
                if line[i] == '"':
                    in_string = True
                    i += 1
                    continue
                i += 1
    return sorted(imports)


def check_compatibility(decl, label, claims_roc_platform=None):
    compat = decl.get("compatibility")
    if not isinstance(compat, dict):
        check(False, f"{label}: [compatibility] table is required (#32083)")
        return
    check(
        is_non_empty_str(compat.get("upstream_name")),
        f"{label}: compatibility.upstream_name must be a non-empty string",
    )
    tier = compat.get("tier")
    tier_ok = isinstance(tier, str) and tier in ALLOWED_COMPATIBILITY_TIERS
    check(
        tier_ok,
        f"{label}: compatibility.tier must be one of {list(ALLOWED_COMPATIBILITY_TIERS)}",
    )
    if tier_ok:
        if claims_roc_platform is None:
            claims_roc_platform = (
                decl.get("kind") == "roc-app-platform"
                or decl.get("roc_app_platform") is True
            )
        if claims_roc_platform:
            check(
                tier == "id-roc-catalog",
                f"{label}: roc-app-platform requires compatibility.tier = 'id-roc-catalog' (#32083)",
            )
        else:
            check(
                tier != "id-roc-catalog",
                f"{label}: non-platform declaration must not use compatibility.tier = 'id-roc-catalog' (#32083)",
            )
    check(
        is_non_empty_str(compat.get("guest_format")),
        f"{label}: compatibility.guest_format must be a non-empty string",
    )
    check(
        is_non_empty_str(compat.get("scope")),
        f"{label}: compatibility.scope must be a non-empty string",
    )


def check_conformance_gate(decl, label):
    """Enforce the #21467 promotion gate before allowing ID/Roc platform status."""
    conf = decl.get("conformance")
    if not isinstance(conf, dict):
        check(
            False,
            f"{label}: claiming roc-app-platform requires a [conformance] table "
            f"referencing #{CONFORMANCE_GATE_ISSUE} ({CONFORMANCE_GATE_NAME})",
        )
        return
    check(
        conf.get("gate") == CONFORMANCE_GATE_NAME,
        f"{label}: conformance.gate must be '{CONFORMANCE_GATE_NAME}' (#{CONFORMANCE_GATE_ISSUE})",
    )
    issue = conf.get("issue")
    check(
        is_int(issue) and issue == CONFORMANCE_GATE_ISSUE,
        f"{label}: conformance.issue must be integer {CONFORMANCE_GATE_ISSUE}",
    )
    check(
        is_non_empty_str(conf.get("catalog")),
        f"{label}: conformance.catalog must be a non-empty string",
    )
    eligible = conf.get("eligible_count")
    runnable = conf.get("runnable_count")
    eligible_ok = is_int(eligible) and eligible >= 1
    check(eligible_ok, f"{label}: conformance.eligible_count must be an integer >= 1")
    runnable_ok = is_int(runnable) and eligible_ok and 0 <= runnable <= eligible
    check(
        runnable_ok,
        f"{label}: conformance.runnable_count must be an integer in 0..eligible_count",
    )
    if eligible_ok and runnable_ok:
        check(
            runnable * 2 > eligible,
            f"{label}: conformance requires a strict catalog majority "
            f"(runnable_count * 2 > eligible_count; got {runnable}/{eligible})",
        )
    exclusions = conf.get("exclusions")
    if not isinstance(exclusions, list):
        check(False, f"{label}: conformance.exclusions must be a list of exclusion entries")
    else:
        total_excluded = 0
        exclusions_valid = True
        for idx, item in enumerate(exclusions):
            if not isinstance(item, dict):
                check(
                    False,
                    f"{label}: conformance.exclusions[{idx}] must be a table with reason and count",
                )
                exclusions_valid = False
                continue
            if not is_non_empty_str(item.get("reason")):
                check(
                    False,
                    f"{label}: conformance.exclusions[{idx}].reason must be a non-empty string",
                )
                exclusions_valid = False
            cnt = item.get("count")
            if not (is_int(cnt) and cnt >= 1):
                check(
                    False,
                    f"{label}: conformance.exclusions[{idx}].count must be an integer >= 1",
                )
                exclusions_valid = False
            else:
                total_excluded += cnt
        if eligible_ok and runnable_ok and exclusions_valid:
            expected_excluded = eligible - runnable
            check(
                total_excluded == expected_excluded,
                f"{label}: conformance.exclusions count sum ({total_excluded}) must equal "
                f"eligible_count - runnable_count ({expected_excluded})",
            )
    evidence_ref = conf.get("evidence_ref")
    evidence_lower = evidence_ref.strip().lower() if isinstance(evidence_ref, str) else ""
    check(
        is_non_empty_str(evidence_ref)
        and not has_control_or_format_char(evidence_ref)
        and not PLACEHOLDER_EVIDENCE_TOKEN_RE.search(evidence_lower)
        and (
            bool(re.search(rf"(?:^|[^0-9]){CONFORMANCE_GATE_ISSUE}(?:$|[^0-9])", evidence_lower))
            or CONFORMANCE_GATE_NAME in evidence_lower
            or "platform_conformance" in evidence_lower
        ),
        f"{label}: conformance.evidence_ref must be a non-empty string referencing "
        f"#{CONFORMANCE_GATE_ISSUE} conformance evidence",
    )


def check_format(decl, label):
    fmt = decl.get("format_version")
    check(is_int(fmt) and fmt == 1, f"{label}: format_version must be 1")

    kind = decl.get("kind")
    if kind == "platform":
        check(
            False,
            f"{label}: legacy kind 'platform' is rejected (#32083); use one of "
            f"{list(ALLOWED_DECLARATION_KINDS)}",
        )
    else:
        check(
            isinstance(kind, str) and kind in ALLOWED_DECLARATION_KINDS,
            f"{label}: kind must be one of {list(ALLOWED_DECLARATION_KINDS)}",
        )

    roc_app_platform = decl.get("roc_app_platform")
    check(
        isinstance(roc_app_platform, bool),
        f"{label}: roc_app_platform must be an explicit boolean (#32083)",
    )
    if isinstance(kind, str) and kind in ALLOWED_DECLARATION_KINDS and isinstance(
        roc_app_platform, bool
    ):
        if kind == "roc-app-platform":
            check(
                roc_app_platform is True,
                f"{label}: kind 'roc-app-platform' requires roc_app_platform = true",
            )
        else:
            check(
                roc_app_platform is False,
                f"{label}: kind '{kind}' requires roc_app_platform = false",
            )
            check(
                "conformance" not in decl,
                f"{label}: kind '{kind}' must not carry a [conformance] promotion claim",
            )
    claims_roc_platform = kind == "roc-app-platform" or roc_app_platform is True
    if claims_roc_platform:
        check_conformance_gate(decl, label)

    check_compatibility(decl, label, claims_roc_platform=claims_roc_platform)

    check(
        decl.get("provenance") == "host-attested-catalogue",
        f"{label}: provenance must be 'host-attested-catalogue'",
    )
    check(
        is_non_empty_str(decl.get("name")),
        f"{label}: name must be a non-empty string",
    )
    check(
        is_non_empty_str(decl.get("display_name")),
        f"{label}: display_name must be a non-empty string",
    )
    check(
        is_int(decl.get("version")) and decl["version"] >= 1,
        f"{label}: version must be a positive integer (forward-only)",
    )
    check(
        is_int(decl.get("epoch")) and decl["epoch"] >= 1,
        f"{label}: epoch must be a positive integer (forward-only)",
    )
    check(
        isinstance(decl.get("components"), dict) and len(decl["components"]) >= 3,
        f"{label}: at least three components must be declared",
    )
    caps = decl.get("capabilities")
    if not isinstance(caps, dict):
        check(False, f"{label}: [capabilities] table is required")
        req_caps = None
        opt_caps = None
    else:
        req_caps = caps.get("required")
        opt_caps = caps.get("optional")
        check(
            isinstance(req_caps, list) and len(req_caps) >= 1,
            f"{label}: capabilities.required must be a non-empty list",
        )
        check(
            isinstance(opt_caps, list),
            f"{label}: capabilities.optional must be a list",
        )
        if isinstance(req_caps, list) and isinstance(opt_caps, list):
            hashable_req = all(isinstance(c, str) for c in req_caps)
            hashable_opt = all(isinstance(c, str) for c in opt_caps)
            if hashable_req:
                check(
                    len(req_caps) == len(set(req_caps)),
                    f"{label}: capabilities.required must not contain duplicates",
                )
            if hashable_opt:
                check(
                    len(opt_caps) == len(set(opt_caps)),
                    f"{label}: capabilities.optional must not contain duplicates",
                )
            if hashable_req and hashable_opt:
                check(
                    set(req_caps).isdisjoint(opt_caps),
                    f"{label}: capabilities.required and capabilities.optional must be disjoint",
                )
            for cap in req_caps + opt_caps:
                check(
                    isinstance(cap, str)
                    and not any(cap.startswith(prefix) for prefix in FORBIDDEN_PREFIXES),
                    f"{label}: capability {cap!r} uses a forbidden ambient prefix",
                )
    check(
        isinstance(decl.get("companions"), list),
        f"{label}: companions must be a list (empty when the shape has none)",
    )
    perf = decl.get("performance")
    if not isinstance(perf, dict):
        check(False, f"{label}: [performance] table is required")
    else:
        check(
            isinstance(perf.get("class"), str) and perf["class"].startswith("ecs-"),
            f"{label}: performance.class must name an ECS performance class",
        )
    # Every optional specialization must be an optional capability.
    specs = decl.get("specializations")
    if specs is not None:
        if not isinstance(specs, dict):
            check(False, f"{label}: [specializations] must be a table")
        else:
            raw_spec_opt = specs.get("optional", [])
            if not isinstance(raw_spec_opt, list) or not all(
                isinstance(item, str) for item in raw_spec_opt
            ):
                check(False, f"{label}: specializations.optional must be a list of strings")
            else:
                opt_set = set(opt_caps) if isinstance(opt_caps, list) and all(
                    isinstance(c, str) for c in opt_caps
                ) else set()
                check(
                    set(raw_spec_opt) <= opt_set,
                    f"{label}: specializations.optional must be a subset of capabilities.optional",
                )
    lb = decl.get("leaderboard")
    if lb is not None:
        if not isinstance(lb, dict):
            check(False, f"{label}: [leaderboard] must be a table")
        else:
            cbid = lb.get("canonical_board_id")
            check(
                isinstance(cbid, str)
                and bool(re.fullmatch(r"system:[a-z0-9-]+:cart:(?:<slug>|[a-z0-9-]+)", cbid)),
                f"{label}: leaderboard.canonical_board_id must match 'system:<id>:cart:<slug>'",
            )
            rschema = lb.get("replay_schema")
            check(
                rschema == "id.vm-replay/v1",
                f"{label}: leaderboard.replay_schema must be 'id.vm-replay/v1'",
            )


def check_profile(profile):
    fmt = profile.get("format_version")
    check(is_int(fmt) and fmt == 1, "profile: format_version must be 1")
    check(profile.get("kind") == "profile", "profile: kind must be 'profile'")
    check(
        is_int(profile.get("version")) and profile["version"] >= 1,
        "profile: version must be a positive integer (forward-only)",
    )
    check(
        profile.get("name") == "cartridge-machine-minimal"
        and profile.get("aliases") == ["fantasy-console-minimal"],
        "profile: canonical cartridge-machine-minimal name and legacy alias required",
    )
    caps = profile.get("capabilities")
    if not isinstance(caps, dict):
        check(False, "profile: [capabilities] table is required")
    else:
        check(
            caps.get("required") == PROFILE_CAPS,
            f"profile: required capabilities must be exactly {PROFILE_CAPS}",
        )
        check(
            caps.get("optional") == [],
            "profile: a minimal profile has no optional capabilities",
        )
    step = profile.get("step")
    if not isinstance(step, dict):
        check(False, "profile: [step] table is required")
    else:
        step_hz = step.get("hz")
        check(is_int(step_hz) and step_hz == 60, "profile: the step clock must be 60 Hz")
        check(
            step.get("wall_clock_visible") is False,
            "profile: the cartridge must never see a wall clock",
        )
    snap = profile.get("snapshot")
    if not isinstance(snap, dict):
        check(False, "profile: [snapshot] table is required")
    else:
        check(
            snap.get("required") is True,
            "profile: whole-machine snapshots must be required",
        )
        check(
            is_int(snap.get("max_bytes")) and snap["max_bytes"] >= 1,
            "profile: snapshot.max_bytes must be a positive integer",
        )
    bounds = profile.get("bounds")
    if not isinstance(bounds, dict):
        check(False, "profile: [bounds] table is required")
    else:
        for key in (
            "framebuffer_max_width",
            "framebuffer_max_height",
            "framebuffer_max_colors",
            "gamepads_min",
            "gamepads_max",
            "tone_channels",
            "save_slot_max_bytes",
        ):
            val = bounds.get(key)
            check(
                is_int(val) and val >= 1,
                f"profile: bounds.{key} must be a positive integer",
            )
    forbidden = profile.get("forbidden")
    prefixes = forbidden.get("capability_prefixes", []) if isinstance(forbidden, dict) else []
    if not isinstance(prefixes, list) or not all(isinstance(p, str) for p in prefixes):
        check(False, "profile: forbidden.capability_prefixes must be a list of strings")
        prefixes = []
    for family in ("fs.", "net.", "http.", "time.", "random."):
        check(
            family in prefixes,
            f"profile: '{family}' must be a forbidden capability family",
        )
    for cap in PROFILE_CAPS:
        check(
            not any(cap.startswith(p) for p in prefixes),
            f"profile: required capability {cap} falls in a forbidden family",
        )
    pres = profile.get("presentation")
    fallback = pres.get("terminal_fallback") if isinstance(pres, dict) else None
    check(
        isinstance(fallback, list) and len(fallback) >= 1 and fallback[-1] == "braille",
        "profile: the last terminal fallback must be braille (works in any Unicode terminal)",
    )


def profile_gaps(profile, decl):
    """Return the reasons decl does not satisfy profile; empty when it does."""
    gaps = []
    if not isinstance(profile, dict):
        return ["profile is malformed"]
    if not isinstance(decl, dict):
        return ["declaration is malformed"]
    caps = decl.get("capabilities")
    if not isinstance(caps, dict):
        caps = {}
    req_list = caps.get("required") if isinstance(caps.get("required"), list) else []
    opt_list = caps.get("optional") if isinstance(caps.get("optional"), list) else []
    offered = {c for c in req_list + opt_list if isinstance(c, str)}

    p_caps = profile.get("capabilities")
    p_req = p_caps.get("required") if isinstance(p_caps, dict) else None
    if not isinstance(p_req, list) or not all(isinstance(c, str) for c in p_req):
        gaps.append("profile capabilities.required is malformed")
    else:
        missing = sorted(set(p_req) - offered)
        if missing:
            gaps.append(f"missing {missing}")

    p_forbidden = profile.get("forbidden")
    prefixes = (
        p_forbidden.get("capability_prefixes")
        if isinstance(p_forbidden, dict)
        else None
    )
    if not isinstance(prefixes, list) or not all(isinstance(p, str) for p in prefixes):
        gaps.append("profile forbidden.capability_prefixes is malformed")
    else:
        ambient = sorted(
            c for c in req_list if isinstance(c, str) and any(c.startswith(p) for p in prefixes)
        )
        if ambient:
            gaps.append(f"requires forbidden {ambient}")

    comps = decl.get("components")
    if not isinstance(comps, dict):
        comps = {}
    b = profile.get("bounds")
    if not isinstance(b, dict):
        gaps.append("profile bounds table is malformed")
        b = {}
    fb_max_w = b.get("framebuffer_max_width")
    fb_max_h = b.get("framebuffer_max_height")
    fb_max_c = b.get("framebuffer_max_colors")
    disp = comps.get("display")
    if not isinstance(disp, dict):
        disp = {}
    w, h, colors = disp.get("width"), disp.get("height"), disp.get("palette_colors")
    if disp.get("kind") != "framebuffer" or not (
        is_int(fb_max_w)
        and is_int(fb_max_h)
        and is_int(fb_max_c)
        and is_int(w)
        and is_int(h)
        and is_int(colors)
        and 0 < w <= fb_max_w
        and 0 < h <= fb_max_h
        and 0 < colors <= fb_max_c
    ):
        gaps.append("display outside the framebuffer bounds")

    p_step = profile.get("step")
    step_hz = p_step.get("hz") if isinstance(p_step, dict) else None
    frame_rate_hz = disp.get("frame_rate_hz")
    if not (is_int(step_hz) and is_int(frame_rate_hz) and frame_rate_hz == step_hz):
        gaps.append("display frame rate is not the profile step rate")

    pad = comps.get("input")
    if not isinstance(pad, dict):
        pad = {}
    players = pad.get("players", 0)
    gp_min = b.get("gamepads_min")
    gp_max = b.get("gamepads_max")
    if pad.get("kind") != "gamepad" or not (
        is_int(gp_min) and is_int(gp_max) and is_int(players) and gp_min <= players <= gp_max
    ):
        gaps.append("gamepads outside the bounds")

    audio = comps.get("audio")
    if not isinstance(audio, dict):
        audio = {}
    channels = audio.get("channels")
    tone_ch = b.get("tone_channels")
    if audio.get("kind") != "tone" or not (
        is_int(tone_ch) and is_int(channels) and channels == tone_ch
    ):
        gaps.append("no tone synth with the profile's channel count")

    store = comps.get("storage")
    if not isinstance(store, dict):
        store = {}
    store_bytes = store.get("bytes")
    save_max = b.get("save_slot_max_bytes")
    if store.get("kind") != "disk" or not (
        is_int(save_max) and is_int(store_bytes) and 0 <= store_bytes <= save_max
    ):
        gaps.append("save slot missing or larger than the bound")

    mem = comps.get("memory")
    mem_bytes = mem.get("bytes", 0) if isinstance(mem, dict) else 0
    mem_store_bytes = store.get("bytes", 0)
    p_snap = profile.get("snapshot")
    snap_max = p_snap.get("max_bytes") if isinstance(p_snap, dict) else None
    if not (
        is_int(mem_bytes) and is_int(mem_store_bytes) and mem_bytes >= 0 and mem_store_bytes >= 0
    ):
        gaps.append("memory or storage bytes invalid")
    elif not is_int(snap_max):
        gaps.append("profile snapshot.max_bytes is malformed")
    else:
        state_bytes = mem_bytes + mem_store_bytes
        if state_bytes > snap_max:
            gaps.append(f"machine state of {state_bytes} bytes exceeds one snapshot")
    return gaps


def check_chip8_imports(game_src):
    """Audit all top-level imports in Game.roc against the audited allowlist."""
    imports = extract_roc_imports(game_src)
    disallowed = [
        imp
        for imp in imports
        if any(imp.lower().startswith(prefix) for prefix in DISALLOWED_IMPORT_PREFIXES)
    ]
    check(
        not disallowed,
        f"chip8 app: Game.roc imports disallowed ambient modules: {disallowed}",
    )
    check(
        imports == EXPECTED_CHIP8_IMPORTS,
        f"chip8 app: Game.roc imports changed ({imports}); re-audit the declaration",
    )


def run_checks(declarations_dir=HERE, id_root=ID_ROOT):
    """Run all cartridge machine declaration, chip8 audit, and minimal-profile checks."""
    failures.clear()
    id_root = Path(id_root)
    declaration_files = discover_declaration_files(declarations_dir)
    check(bool(declaration_files), "no cartridge machine declaration *.toml files discovered")

    decls = {}
    for path in declaration_files:
        label = path.stem
        try:
            decl = load_path(path)
        except (OSError, UnicodeDecodeError, ValueError) as exc:
            check(False, f"{label}: failed to parse TOML ({exc})")
            continue
        check_format(decl, label)
        decls[label] = decl

    # WASM-4's fixed contract (public spec, wasm4.org).
    wasm4 = decls.get("wasm4")
    check(wasm4 is not None, "wasm4.toml must be present")
    if wasm4 is not None:
        w_comps = wasm4.get("components")
        if not isinstance(w_comps, dict):
            check(False, "wasm4: [components] table is required")
        else:
            d = w_comps.get("display")
            check(
                isinstance(d, dict)
                and is_int(d.get("width"))
                and is_int(d.get("height"))
                and is_int(d.get("palette_colors"))
                and (d["width"], d["height"], d["palette_colors"]) == (160, 160, 4),
                "wasm4: display must be 160x160 with a 4-colour palette",
            )
            w_mem = w_comps.get("memory")
            check(
                isinstance(w_mem, dict) and is_int(w_mem.get("bytes")) and w_mem["bytes"] == 65536,
                "wasm4: linear memory must be 64 KiB",
            )
            w_cart = w_comps.get("cartridge")
            check(
                isinstance(w_cart, dict)
                and is_int(w_cart.get("max_bytes"))
                and w_cart["max_bytes"] == 65536,
                "wasm4: cartridge cap must be 64 KiB",
            )
            w_stor = w_comps.get("storage")
            check(
                isinstance(w_stor, dict) and is_int(w_stor.get("bytes")) and w_stor["bytes"] == 1024,
                "wasm4: disk storage must be 1024 bytes",
            )
            inp = w_comps.get("input")
            check(
                isinstance(inp, dict)
                and is_int(inp.get("players"))
                and is_int(inp.get("buttons_per_pad"))
                and inp["players"] == 4
                and inp["buttons_per_pad"] == 6,
                "wasm4: four gamepads of six buttons (d-pad + two actions)",
            )
            w_net = w_comps.get("netplay")
            check(
                isinstance(w_net, dict)
                and is_int(w_net.get("max_players"))
                and w_net["max_players"] == 4,
                "wasm4: netplay must seat the same four players",
            )

    # CHIP-8's caps must equal the constants the app itself runs
    # with, re-derived from apps/chip8/game/Game.roc.
    chip8 = decls.get("chip8")
    check(chip8 is not None, "chip8.toml must be present")
    if chip8 is not None:
        game_roc_path = id_root / "apps" / "chip8" / "game" / "Game.roc"
        try:
            game_src = game_roc_path.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError) as exc:
            check(False, f"chip8: failed to read apps/chip8/game/Game.roc ({exc})")
            game_src = None

        if game_src is not None:

            def roc_const(name):
                m = re.search(rf"^{name} = (\d+)(?:\s|#|$)", game_src, re.MULTILINE)
                if not m:
                    return None
                try:
                    return int(m.group(1))
                except ValueError:
                    return None

            c_comps = chip8.get("components")
            if not isinstance(c_comps, dict):
                check(False, "chip8: [components] table is required")
            else:
                mem = c_comps.get("memory")
                check(
                    isinstance(mem, dict)
                    and is_int(mem.get("bytes"))
                    and mem["bytes"] == roc_const("mem_size") == 4096,
                    "chip8: RAM must match Game.roc mem_size (4096)",
                )
                check(
                    isinstance(mem, dict)
                    and is_int(mem.get("rom_base"))
                    and mem["rom_base"] == roc_const("rom_base") == 512,
                    "chip8: rom_base must match Game.roc (0x200)",
                )
                check(
                    isinstance(mem, dict)
                    and is_int(mem.get("font_base"))
                    and mem["font_base"] == roc_const("font_base") == 80,
                    "chip8: font_base must match Game.roc (0x050)",
                )
                disp = c_comps.get("display")
                disp_ok = (
                    isinstance(disp, dict)
                    and is_int(disp.get("width"))
                    and is_int(disp.get("height"))
                )
                check(
                    disp_ok
                    and (disp["width"], disp["height"])
                    == (roc_const("fb_w"), roc_const("fb_h"))
                    == (64, 32),
                    "chip8: framebuffer must match Game.roc fb_w/fb_h (64x32)",
                )
                check(
                    disp_ok and roc_const("fb_len") == disp["width"] * disp["height"],
                    "chip8: Game.roc fb_len must be width*height",
                )

            check_chip8_imports(game_src)

        # The chip8 audit: the app's scanned footprint — its manifest
        # purity/permissions and the pure core's imports — must match
        # the declaration's required capability set.
        app_toml_path = id_root / "apps" / "chip8" / "app.toml"
        try:
            with open(app_toml_path, "rb") as fh:
                app = tomllib.load(fh)
        except (OSError, UnicodeDecodeError, ValueError) as exc:
            check(False, f"chip8 app: failed to load apps/chip8/app.toml ({exc})")
            app = None
        if app is not None:
            platforms_tbl = app.get("platforms")
            check(
                isinstance(platforms_tbl, dict)
                and platforms_tbl.get("purity") == "pure"
                and platforms_tbl.get("permissions") == [],
                "chip8 app: app.toml must stay purity='pure' with no permissions",
            )
        used = {
            "display.framebuffer",
            "input.keypad",
            "timer.delay",
            "timer.sound",
            "audio.beep",
        }
        c_caps = chip8.get("capabilities")
        if not isinstance(c_caps, dict) or not isinstance(c_caps.get("required"), list):
            check(False, "chip8: capabilities.required must be a list")
        else:
            declared = {c for c in c_caps["required"] if isinstance(c, str)}
            check(
                used <= declared,
                f"chip8: used capabilities not declared: {sorted(used - declared)}",
            )
            check(
                declared <= used,
                f"chip8: declared capabilities the app never uses: {sorted(declared - used)}",
            )
            check(
                c_caps.get("optional") == [],
                "chip8: no optional capabilities — the contract is fixed",
            )

    # Honesty guards: scripted/AST subsets are NOT fixed bytecode VMs.
    for machine_name, reason in NON_FIXED_BYTECODE_MACHINES:
        entry = decls.get(machine_name)
        if entry is not None:
            comps = entry.get("components")
            cart = comps.get("cartridge") if isinstance(comps, dict) else None
            check(
                isinstance(cart, dict) and cart.get("fixed_bytecode_vm") is False,
                f"{machine_name}: must declare fixed_bytecode_vm = false ({reason})",
            )

    # The minimal fantasy-console profile (#23024).
    profile_path = Path(declarations_dir) / PROFILE_FILENAME
    try:
        profile = load_path(profile_path)
    except (OSError, UnicodeDecodeError, ValueError) as exc:
        check(False, f"profile: failed to load {PROFILE_FILENAME} ({exc})")
        profile = None
    if profile is not None:
        check_profile(profile)
        if wasm4 is not None:
            wasm4_gaps = profile_gaps(profile, wasm4)
            check(
                not wasm4_gaps,
                f"profile: wasm4 must satisfy cartridge-machine-minimal ({wasm4_gaps})",
            )
        if chip8 is not None:
            check(
                bool(profile_gaps(profile, chip8)),
                "profile: chip8 must not satisfy cartridge-machine-minimal (keypad and beeper only)",
            )

    return sorted(decls.keys()), list(failures)


def main(argv):
    if argv:
        print("usage: check_declarations.py  (takes no arguments)", file=sys.stderr)
        return 2

    decl_names, errs = run_checks()
    if errs:
        for failure in errs:
            print(f"FAIL {failure}")
        return 1
    print(
        f"CHECK_OK {', '.join(decl_names)} declarations valid ({len(decl_names)} cartridge machine declarations); "
        "chip8 footprint == declared set; wasm4 satisfies cartridge-machine-minimal, chip8 does not"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
