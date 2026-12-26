"""Guard for #14945 CF-5 hosted PM read surfaces."""

M4 = {"decisions", "alerts", "notifications", "preferences-redirect", "dns", "comments"}
M5 = {
    "board",
    "roadmap",
    "program",
    "queue",
    "quota",
    "events",
    "overview",
    "today",
    "digest",
    "reports",
    "aa",
    "chat",
    "console-now",
}
PLANES = {
    "board": "tenant-turso",
    "alerts": "fleet-platform-turso",
    "notifications": "fleet-platform-turso",
    "decisions": "d1",
}


def check(surfaces):
    f = []
    for s in surfaces:
        n = s.get("name", "?")
        if n not in M4 | M5:
            f.append(f"{n}: not a CF-5 surface")
        if s.get("host") != "pm.security.cab":
            f.append(f"{n}: not hosted at canonical name")
        if not s.get("freshness_visible"):
            f.append(f"{n}: data-plane freshness not visible")
        if n in PLANES and s.get("data_plane") != PLANES[n]:
            f.append(f"{n}: wrong data plane {s.get('data_plane')}")
        if s.get("open_write_amp_finding"):
            f.append(f"{n}: cutover with open write-amplification finding (#14865)")
        if s.get("credentials_in_url"):
            f.append(f"{n}: credentials in URL")
        if not s.get("record"):
            f.append(f"{n}: per-surface moved/stayed/schema/deploy record missing")
        if s.get("deploy") != "versions+route-flip":
            f.append(f"{n}: deploy/rollback must be versions + route flip")
        if n == "preferences-redirect" and not s.get("s4_done"):
            f.append(f"{n}: redirect before #14084 S4")
    return f


def self_check():
    ok = [
        {
            "name": "alerts",
            "host": "pm.security.cab",
            "freshness_visible": True,
            "data_plane": "fleet-platform-turso",
            "record": True,
            "deploy": "versions+route-flip",
        }
    ]
    assert check(ok) == []
    assert check([{"name": "board", "host": "laptop"}])
    print("pm_hosted_read_surface_guard self-check ok")


if __name__ == "__main__":
    self_check()
