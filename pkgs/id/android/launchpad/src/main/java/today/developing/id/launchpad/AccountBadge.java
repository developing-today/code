package today.developing.id.launchpad;

import android.app.Activity;
import android.view.View;
import android.widget.Button;

import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.RejectedExecutionException;

/** Activity-owned view of the WebView identity. A cookie alone cannot prove a live session. */
final class AccountBadge {
    private final Activity host;
    private final Button button;
    private final ExecutorService io = Executors.newSingleThreadExecutor();
    private AppSession current = AppSession.CHECKING;
    private boolean resumed;
    private boolean closed;
    private int generation;
    private String pending;
    private String lastSettledDescription;

    AccountBadge(Activity host, Button button) {
        this.host = host;
        this.button = button;
    }

    String description() { return current.description; }

    // A stale guest label can race with another window signing in. Never
    // start a provider request while a session is present or uncertain.
    static boolean offerReturning(AppSession session, String cookie) {
        return session == AppSession.GUEST && "".equals(cookie);
    }

    void openAccount() {
        HostedActivity.openAccount(host, offerReturning(current, cookie()));
    }

    void resume() {
        if (closed) return;
        resumed = true;
        refresh();
    }

    void pause() {
        resumed = false;
        pending = null;
        ++generation;
    }

    private String cookie() {
        try { return GoogleSignIn.session(); }
        catch (RuntimeException missingWebView) { return null; }
    }

    void refresh() {
        if (!resumed || closed || io.isShutdown()) return;
        String cookie = cookie();
        if (cookie != null && cookie.equals(pending)) return;
        int request = ++generation;
        pending = null;
        if (cookie == null || cookie.isEmpty()) {
            show(cookie == null ? AppSession.UNVERIFIED : AppSession.GUEST);
            return;
        }
        pending = cookie;
        show(AppSession.CHECKING);
        try {
            io.execute(() -> {
                AppSession result = AppSession.check(cookie);
                host.runOnUiThread(() -> {
                    if (request != generation || host.isFinishing() || host.isDestroyed()) return;
                    pending = null;
                    if (!cookie.equals(cookie())) refresh();
                    else show(result);
                });
            });
        } catch (RejectedExecutionException closed) {
            pending = null;
        }
    }

    static int announcementMode(AppSession session, String previousSettledDescription) {
        if (session == null || session == AppSession.CHECKING || session.description == null) {
            return View.ACCESSIBILITY_LIVE_REGION_NONE;
        }
        return !session.description.equals(previousSettledDescription)
                ? View.ACCESSIBILITY_LIVE_REGION_POLITE : View.ACCESSIBILITY_LIVE_REGION_NONE;
    }

    static String contentDescription(AppSession session) {
        AppSession effective = session != null ? session : AppSession.UNVERIFIED;
        return effective.description + " Open app account";
    }

    private void show(AppSession session) {
        AppSession effective = session != null ? session : AppSession.UNVERIFIED;
        current = effective;
        // A cookie recheck can show Checking before reporting the same account.
        // Only a changed, settled description should speak automatically.
        button.setAccessibilityLiveRegion(announcementMode(effective, lastSettledDescription));
        if (effective != AppSession.CHECKING) lastSettledDescription = effective.description;
        button.setText(effective.label);
        button.setContentDescription(contentDescription(effective));
    }

    void close() {
        closed = true;
        pause();
        io.shutdownNow();
    }
}
