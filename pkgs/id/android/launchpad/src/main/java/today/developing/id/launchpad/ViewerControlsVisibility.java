package today.developing.id.launchpad;

/** The viewer opens edge to edge. Only Back reveals the Android toolbar.
 * Keep the choice through a reload or a fragment change within the page. */
import java.util.Objects;

/** Owns the timed visibility policy for the shared viewer toolbar. */
final class ViewerControlsVisibility {
    static final boolean START_FULL = true;

    private ViewerControlsVisibility() {}
    interface Scheduler {
        void postDelayed(Runnable action, long delayMillis);
        void removeCallbacks(Runnable action);
    }

    interface Listener {
        void onVisibilityChanged(boolean visible);
    }

    private final Scheduler scheduler;
    private final Listener listener;
    private final Runnable hideAction = this::hideIfIdle;
    private boolean fullScreen;
    private boolean visible = true;
    private int openMenus;

    ViewerControlsVisibility(Scheduler scheduler, Listener listener) {
        this.scheduler = Objects.requireNonNull(scheduler, "scheduler");
        this.listener = Objects.requireNonNull(listener, "listener");
    }

    boolean isVisible() { return visible; }

    boolean isFullScreen() { return fullScreen; }

    boolean hasOpenMenus() { return openMenus > 0; }

    int openMenuCount() { return openMenus; }

    /** Resets the idle hide timer during active full-screen interaction, showing controls if hidden. */
    void onUserInteraction() {
        if (!fullScreen) return;
        setVisible(true);
        scheduleHide();
    }

    /** Cancels any pending delayed hide callback during Activity/View teardown. */
    void dispose() {
        cancelHide();
    }

    void enterFullScreen() {
        fullScreen = true;
        setVisible(true);
        scheduleHide();
    }

    void exitFullScreen() {
        fullScreen = false;
        cancelHide();
        setVisible(true);
    }

    void toggleFromTap() {
        if (!fullScreen) return;
        if (visible) {
            cancelHide();
            setVisible(false);
        } else {
            setVisible(true);
            scheduleHide();
        }
    }

    void menuOpened() {
        openMenus++;
        cancelHide();
    }

    void menuClosed() {
        if (openMenus > 0) openMenus--;
        scheduleHide();
    }

    private void hideIfIdle() {
        if (fullScreen && visible && openMenus == 0) setVisible(false);
    }

    private void scheduleHide() {
        cancelHide();
        if (fullScreen && visible && openMenus == 0)
            scheduler.postDelayed(hideAction, AUTO_HIDE_DELAY_MS);
    }

    static boolean newPage(String previous, String next) {
        if (previous == null || next == null) return false;
        return !stripFragment(previous).equals(stripFragment(next));
    }

    /** True when both URLs are non-null and resolve to the same document (reload or fragment navigation). */
    static boolean sameDocument(String previous, String next) {
        if (previous == null || next == null) return false;
        return stripFragment(previous).equals(stripFragment(next));
    }

    /**
     * Determine whether the viewer should be in full edge-to-edge mode after navigating from
     * {@code previous} to {@code next}: keep full mode if already full, reset to full on a new
     * document, and preserve revealed controls across reloads or in-page fragment changes.
     */
    static boolean shouldResetToFull(String previous, String next, boolean currentlyFull) {
        return currentlyFull || newPage(previous, next);
    }

    /** Strip any {@code #fragment} suffix from a URL, returning {@code null} for {@code null}. */
    static String stripFragment(String url) {
        if (url == null) return null;
        int hash = url.indexOf('#');
        return hash < 0 ? url : url.substring(0, hash);
    }

    static String documentUrl(String url) {
        return url == null ? null : document(url);
    }

    static boolean isSameDocument(String previous, String next) {
        if (previous == null || next == null) return false;
        return document(previous).equals(document(next));
    }

    static boolean hasFragment(String url) {
        return url != null && url.indexOf('#') >= 0;
    }

    static boolean nextFullScreenState(boolean currentFull, String previous, String next) {
        return newPage(previous, next) ? START_FULL : currentFull;
    }
}
