package org.developingtoday.id.launchpad;

/** A timed-out or stale WebView callback cannot silently dismiss the editor. */
final class NotebookExit {
    // Return only a boolean. A missing surface, script error or timeout needs confirmation.
    static final String CLEAN = "(() => { const s = document.getElementById('surface'); "
            + "return !!s && s.dataset.unsaved !== 'true'; })()";

    enum Decision { LEAVE, CONFIRM, IGNORE }
    private long generation;
    private boolean checking;

    long begin() {
        checking = true;
        return ++generation;
    }

    Decision result(long token, String value) {
        if (!checking || token != generation) return Decision.IGNORE;
        checking = false;
        return "true".equals(value) ? Decision.LEAVE : Decision.CONFIRM;
    }

    void cancel() { checking = false; }
}
