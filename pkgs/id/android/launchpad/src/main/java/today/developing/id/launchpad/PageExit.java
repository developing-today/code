package today.developing.id.launchpad;

import java.util.Objects;
import java.util.function.Consumer;

/** One exit at a time. A replaced document or late WebView callback cannot commit an old navigation. */
final class PageExit {
    static final int FLUSH_TIMEOUT_MS = 8000;
    static final int POLL_INTERVAL_MS = 100;

    interface Host {
        void evaluate(String script, Consumer<String> result);
        void later(int delayMillis, Runnable task);
        void confirm(Runnable leave, Runnable stay);
    }

    private final Host host;
    private int generation;
    private Runnable pending;
    private boolean confirming;

    PageExit(Host host) {
        this.host = Objects.requireNonNull(host, "host");
    }

    boolean isPending() { return pending != null; }

    boolean isConfirming() { return confirming; }

    boolean isIdle() { return pending == null && !confirming; }

    int generation() { return generation; }

    static boolean isCleanResult(String result) { return "1".equals(result); }

    static boolean isPendingResult(String result) { return "0".equals(result); }

    void cancel() {
        generation++;
        pending = null;
        confirming = false;
    }

    void leave(Runnable action) {
        if (action == null || pending != null) return;
        pending = action;
        int id = ++generation;
        host.later(FLUSH_TIMEOUT_MS, () -> check(id, null));
        // evaluateJavascript cannot await a Promise. Only exchange a status code,
        // never an editor value, URL, or a callable Java object.
        String start = "(() => {"
                + "if (typeof window.launchpadHasPendingEdits !== 'function') "
                + "return document.querySelector('.ProseMirror,.page-recovery') ? -1 : 1;"
                + "if (window.launchpadHasPendingEdits() === false) return 1;"
                + "const state = window.__launchpadExit = { id:" + id + ", status:0 };"
                + "Promise.resolve(window.launchpadFlushEdits()).then(ok => {"
                + "state.status = ok === true ? 1 : -1; }, () => { state.status = -1; });"
                + "return 0; })()";
        host.evaluate(start, result -> check(id, result));
    }

    private void check(int id, String result) {
        if (generation != id || confirming) return;
        if (isCleanResult(result)) {
            finish(id, true);
        } else if (isPendingResult(result)) {
            host.later(POLL_INTERVAL_MS, () -> {
                if (generation != id || confirming) return;
                // A new keystroke since the save completed must not be discarded.
                String poll = "(() => {const s = window.__launchpadExit;"
                        + "if (!s || s.id !== " + id + ") return -1;"
                        + "if (s.status === 1 && window.launchpadHasPendingEdits() !== false) return -1;"
                        + "return s.status; })()";
                host.evaluate(poll, value -> check(id, value));
            });
        } else {
            confirming = true;
            host.confirm(() -> finish(id, true), () -> finish(id, false));
        }
    }

    private void finish(int id, boolean leave) {
        if (generation != id) return;
        Runnable action = pending;
        cancel();
        if (leave && action != null) action.run();
    }
}
