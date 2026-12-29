#!/usr/bin/env python3
"""Guard for developing-today/code#1890: mcpx docs site platform.

Order matters: choose the generator first, then CI build + GitHub Pages
deploy, then the custom subdomain (Pages must exist before a custom
domain can be set), then the agent-markdown twin of every page.
MkDocs Material is excluded (maintenance mode, end of life 2027-05-05).
"""

ORDER = ("generator", "pages-deploy", "subdomain", "agent-twin")
EXCLUDED_GENERATORS = ("mkdocs-material",)


def evaluate(plan):
    findings = []
    steps = plan.get("steps") or []
    if tuple(steps) != ORDER:
        findings.append(
            "platform order must be generator -> pages-deploy -> subdomain "
            "-> agent-twin, got %r" % (steps,)
        )
    generator = (plan.get("generator") or "").lower()
    if not generator:
        findings.append("a site generator must be chosen before dependents start")
    if generator in EXCLUDED_GENERATORS:
        findings.append("MkDocs Material is excluded: maintenance mode, EOL 2027-05-05")
    if plan.get("subdomain_before_pages_enabled"):
        findings.append("custom domain cannot be set before the Pages site exists")
    if not plan.get("deploy_via_ci_artifact"):
        findings.append("site must build in CI and deploy as a Pages artifact")
    if not plan.get("explicit_cname_overrides_wildcard"):
        findings.append("subdomain needs an explicit CNAME overriding the wildcard")
    if not plan.get("https_enforced"):
        findings.append("subdomain must serve over HTTPS")
    twin = plan.get("agent_twin") or {}
    if not twin.get("md_beside_every_html"):
        findings.append("agent twin: a .md beside every .html page")
    if not twin.get("llms_txt"):
        findings.append("agent twin: llms.txt index required")
    if not twin.get("bot_home_install_prompt"):
        findings.append("bot home page must carry the install prompt")
    return findings


GOOD_PLAN = {
    "steps": ["generator", "pages-deploy", "subdomain", "agent-twin"],
    "generator": "mdbook",
    "subdomain_before_pages_enabled": False,
    "deploy_via_ci_artifact": True,
    "explicit_cname_overrides_wildcard": True,
    "https_enforced": True,
    "agent_twin": {
        "md_beside_every_html": True,
        "llms_txt": True,
        "bot_home_install_prompt": True,
    },
}


def main():
    findings = evaluate(GOOD_PLAN)
    assert not findings, findings
    print("mcpx_docs_platform_guard self-check PASS")


if __name__ == "__main__":
    main()
