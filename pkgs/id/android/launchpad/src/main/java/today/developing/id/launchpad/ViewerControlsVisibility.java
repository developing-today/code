package today.developing.id.launchpad;

import java.util.Objects;

/** Owns the timed visibility policy for the shared viewer toolbar. */
final class ViewerControlsVisibility {
    static final long AUTO_HIDE_DELAY_MS = 4_000;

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

    boolean hasOpenMenu() { return openMenus > 0; }

    int openMenuCount() { return openMenus; }

    void userInteraction() {
        if (fullScreen && visible && openMenus == 0) scheduleHide();
    }

    void close() {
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

    private void cancelHide() {
        scheduler.removeCallbacks(hideAction);
    }

    private void setVisible(boolean value) {
        if (visible == value) return;
        visible = value;
        listener.onVisibilityChanged(value);
    }
}
