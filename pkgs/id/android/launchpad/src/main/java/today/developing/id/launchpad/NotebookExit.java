package today.developing.id.launchpad;

/** A timed-out or stale WebView callback cannot silently dismiss the editor. */
final class NotebookExit {
    // Return only a boolean. A missing surface, script error or timeout needs confirmation.
    static final String CLEAN = "(() => { const s = document.getElementById('surface'); "
            + "return !!s && s.dataset.unsaved !== 'true'; })()";

    enum Decision { LEAVE, CONFIRM, IGNORE }
    private long generation;
    private boolean checking;

    boolean isChecking() { return checking; }

    boolean isIdle() { return !checking; }

    long generation() { return generation; }

    long begin() {
        checking = true;
        return ++generation;
    }

    boolean isCurrentToken(long token) {
        return checking && token > 0 && token == generation;
    }

    boolean isStaleToken(long token) {
        return !isCurrentToken(token);
    }

    static boolean isCleanValue(String value) {
        return "true".equals(value);
    }

    static boolean isExplicitDirtyValue(String value) {
        return "false".equals(value);
    }

    static Decision classifyValue(String value) {
        return isCleanValue(value) ? Decision.LEAVE : Decision.CONFIRM;
    }

    Decision result(long token, String value) {
        if (!isCurrentToken(token)) return Decision.IGNORE;
        checking = false;
        return classifyValue(value);
    }

    Decision timeout(long token) {
        return result(token, null);
    }

    void cancel() {
        generation++;
        checking = false;
    }
}
