#!/usr/bin/env python3
"""fleet connect transport guard (#10356).

Transport chosen explicitly by flag, not by which tool was
invoked; session/resume model declared; drop semantics named
per path; stdin/PTY only on paths that support them; caller
environment crossing declared, never silently assumed.
"""


def evaluate(s):
    f = []
    if not s.get("explicit_transport_selection"):
        f.append("transport-not-explicit")
    if s.get("transport_chosen_by_tool_invoked"):
        f.append("transport-implicit-by-tool")
    if not s.get("session_resume_model"):
        f.append("no-session-resume-model")
    if not s.get("drop_semantics_named"):
        f.append("drop-semantics-unnamed")
    if s.get("stdin_on_no_stdin_path"):
        f.append("stdin-on-no-stdin-path")
    if s.get("interactive_on_exec_path"):
        f.append("interactive-on-exec-path")
    if not s.get("env_crossing_declared"):
        f.append("env-crossing-undeclared")
    if not s.get("detached_jobs_survive_client_death"):
        f.append("detached-jobs-die-with-client")
    return f


OK = {
    "explicit_transport_selection": True,
    "transport_chosen_by_tool_invoked": False,
    "session_resume_model": True,
    "drop_semantics_named": True,
    "stdin_on_no_stdin_path": False,
    "interactive_on_exec_path": False,
    "env_crossing_declared": True,
    "detached_jobs_survive_client_death": True,
}


def _self_check():
    assert evaluate(OK) == []
    assert "transport-not-explicit" in evaluate(
        dict(OK, explicit_transport_selection=False)
    )
    print("fleet_connect_transport_guard self-check OK")


if __name__ == "__main__":
    _self_check()
