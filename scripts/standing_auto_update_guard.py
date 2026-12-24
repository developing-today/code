"""Guard for #14134 standing auto-update convergence."""


def check(items):
    f = []
    for s in items:
        n = s.get("name", "?")
        if not s.get("pin"):
            f.append(f"{n}: no pin naming intended version")
        if not s.get("converge_path"):
            f.append(f"{n}: no automatic gated converge path")
        if s.get("running") != s.get("pin") and not s.get("drift_surfaced"):
            f.append(f"{n}: drift running!=pin not surfaced by census")
        if s.get("failed_update_replaced_running"):
            f.append(f"{n}: failed update replaced running version")
        if s.get("override"):
            if not s.get("override_ledger"):
                f.append(f"{n}: override not recorded in repo ledger at apply time")
            if not s.get("override_probe"):
                f.append(f"{n}: override without live probe")
            if s.get("switch_reverts_override") and not s.get("switch_held"):
                f.append(f"{n}: switch would silently revert recorded live fix")
        if s.get("surface") == "laptop" and s.get("rectifier") != "nixos-flake-main":
            f.append(f"{n}: laptop rectifier must be NixOS flake on main")
        if s.get("surface") == "laptop" and not s.get("generations_retained"):
            f.append(f"{n}: Nix generations not retained for rollback")
    return f


def self_check():
    ok = [{"name": "fleet", "pin": "1", "running": "1", "converge_path": "init"}]
    assert check(ok) == []
    assert check([{"name": "x", "pin": "2", "running": "1"}])
    print("standing_auto_update_guard self-check ok")


if __name__ == "__main__":
    self_check()
