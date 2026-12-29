#!/usr/bin/env python3
"""Guard for keyring unlock surviving daemon restarts (code#10724).

gnome-keyring normally unlocks via PAM at graphical login; a daemon
restart during service recovery bypasses that and leaves Secret
Service consumers silently unauthenticated. The landed mechanism
re-unlocks from a kernel-keyring cached password (never disk). This
pure core judges the state: a plaintext password on disk is always a
finding, locked-with-no-cache is a named state (not silent success),
and locked-with-cache but no auto-unlock wiring will not self-heal.
"""


def evaluate(state):
    """Return finding codes for a keyring state dict.

    Keys: collection_locked, daemon_restarted_out_of_session,
    cached_password_available, auto_unlock_wired,
    password_stash_wired, plaintext_password_on_disk,
    consumer_error (str|None).
    """
    findings = []
    if state.get("plaintext_password_on_disk"):
        findings.append("plaintext-password-on-disk")
    locked = bool(state.get("collection_locked"))
    cached = bool(state.get("cached_password_available"))
    wired = bool(state.get("auto_unlock_wired"))
    if locked and not cached:
        findings.append("locked-no-cached-password")
    if locked and cached and not wired:
        findings.append("auto-unlock-not-wired")
    if wired and not state.get("password_stash_wired"):
        # The unlocker can only work if login stashes the password.
        findings.append("password-stash-not-wired")
    err = (state.get("consumer_error") or "").lower()
    if "locked" in err and not locked:
        findings.append("consumer-locked-but-collection-unlocked")
    if locked and state.get("daemon_restarted_out_of_session") and not wired:
        findings.append("restart-bypasses-pam-unlock")
    return findings


def _self_check():
    ok = {
        "collection_locked": False,
        "daemon_restarted_out_of_session": True,
        "cached_password_available": True,
        "auto_unlock_wired": True,
        "password_stash_wired": True,
        "plaintext_password_on_disk": False,
        "consumer_error": None,
    }
    assert evaluate(ok) == []
    assert "plaintext-password-on-disk" in evaluate(
        {**ok, "plaintext_password_on_disk": True}
    )
    print("keyring_unlock_guard self-check ok")


if __name__ == "__main__":
    _self_check()
