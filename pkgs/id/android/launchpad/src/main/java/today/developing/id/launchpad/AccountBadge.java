package today.developing.id.launchpad;

import android.app.Activity;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.drawable.BitmapDrawable;
import android.util.Base64;
import com.caverock.androidsvg.SVG;
import android.view.View;
import android.widget.Button;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.RejectedExecutionException;
import java.util.Objects;


/** Activity-owned view of the WebView identity. A cookie alone cannot prove a live session. */
final class AccountBadge {
    private static volatile String lastSignedInCookie;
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
    AppSession current() { return current; }
    String description() { return current.description; }
    // A stale guest label can race with another window signing in. Never
    // start a provider request while a session is present or uncertain.
    static boolean offerReturning(AppSession session, String cookie) {
        return session == AppSession.GUEST && "".equals(cookie);
    }
    static String accountTargetUrl(AppSession session, String cookie) {
        return session != null && session.signedIn && cookie != null && !cookie.isEmpty()
                ? HostedLinks.PROFILE : HostedActivity.ACCOUNT;
    }
    static boolean wasSignedInForCookie(String cookie) {
        return cookie != null && !cookie.isEmpty() && cookie.equals(lastSignedInCookie);
    }
    static void clearSignedInCache() {
        lastSignedInCookie = null;
    }
    boolean isSignedIn() {
        String cookie = cookie();
        return current != null && current.signedIn && cookie != null && !cookie.isEmpty();
    }
    void openAccount() {
        if (host == null || closed) return;
        String cookie = cookie();
        boolean cachedProfile = cookie != null && !cookie.isEmpty()
                && (!isSettled(current) || current.isUnverified())
                && wasSignedInForCookie(cookie);
        if (HostedLinks.PROFILE.equals(accountTargetUrl(current, cookie)) || cachedProfile) {
            HostedActivity.open(host, HostedLinks.PROFILE);
        } else {
            HostedActivity.openAccount(host, offerReturning(current, cookie));
        }
    }
    static AppSession initialSessionForCookie(String cookie) {
        if (cookie == null) return AppSession.UNVERIFIED;
        return cookie.isEmpty() ? AppSession.GUEST : AppSession.CHECKING;
    }
    static boolean isSettled(AppSession session) {
        return session != null && session != AppSession.CHECKING;
    }
    static String label(AppSession session) {
        return effectiveSession(session).label;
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
        if (!resumed || closed || host == null || io.isShutdown()) return;
        String cookie = cookie();
        if (cookie != null && cookie.equals(pending)) return;
        int request = ++generation;
        pending = null;
        AppSession initial = initialSessionForCookie(cookie);
        if (isSettled(initial)) {
            show(initial, null, cookie);
            return;
        }
        pending = cookie;
        show(AppSession.CHECKING, null, cookie);
        try {
            io.execute(() -> {
                AppSession result = AppSession.check(cookie);
                Bitmap portrait = portrait(result);
                host.runOnUiThread(() -> {
                    if (request != generation || host.isFinishing() || host.isDestroyed()) return;
                    pending = null;
                    if (!cookie.equals(cookie())) refresh();
                    else show(result, portrait, cookie);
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
        return effective.description + (effective.signedIn ? " Open profile" : " Open app account");
    }
    // Only the first-party profile endpoint supplies these generated shapes or 32x32 RGB pixels.
    private static Bitmap portrait(AppSession session) {
        try {
            if (hasRgbPortrait(session)) {
                byte[] rgb = Base64.decode(session.rgb, Base64.NO_WRAP);
                if (rgb.length != 3072) return null;
                int[] pixels = new int[1024];
                for (int i = 0; i < pixels.length; i++) {
                    pixels[i] = Color.rgb(rgb[3*i] & 255, rgb[3*i+1] & 255, rgb[3*i+2] & 255);
                }
                return Bitmap.createBitmap(pixels, 32, 32, Bitmap.Config.ARGB_8888);
            }
            if (hasSvgPortrait(session)) {
                SVG image = SVG.getFromString(session.svg);
                image.setDocumentWidth(96f);
                image.setDocumentHeight(96f);
                Bitmap bitmap = Bitmap.createBitmap(96, 96, Bitmap.Config.ARGB_8888);
                image.renderToCanvas(new Canvas(bitmap));
                return bitmap;
            }
        } catch (Exception invalidPortrait) {
            // An invalid image must never change the signed-in state.
        }
        return null;
    }
    static boolean shouldClearSignedInCache(AppSession session, String verifiedCookie) {
        return verifiedCookie == null || verifiedCookie.isEmpty()
                || (session != null && session.confirmedSignedOut);
    }
    private void show(AppSession session, Bitmap portrait, String verifiedCookie) {
        AppSession effective = session != null ? session : AppSession.UNVERIFIED;
        current = effective;
        if (effective.signedIn && verifiedCookie != null && !verifiedCookie.isEmpty()) {
            lastSignedInCookie = verifiedCookie;
        } else if (shouldClearSignedInCache(effective, verifiedCookie)) {
            lastSignedInCookie = null;
        }
        // A cookie recheck can show Checking before reporting the same account.
        // Only a changed, settled description should speak automatically.
        int mode = announcementMode(effective, lastSettledDescription);
        if (isSettled(effective)) lastSettledDescription = effective.description;
        if (button != null) {
            button.setAccessibilityLiveRegion(mode);
            BitmapDrawable icon = null;
            if (portrait != null) {
                icon = new BitmapDrawable(button.getResources(), portrait);
                int size = Math.round(22 * button.getResources().getDisplayMetrics().density);
                icon.setBounds(0, 0, size, size);
                button.setCompoundDrawablePadding(size / 6);
            }
            button.setCompoundDrawablesRelative(icon, null, null, null);
            button.setText(label(effective));
            button.setContentDescription(contentDescription(effective));
        }
    }
    void close() {
        closed = true;
        pause();
        io.shutdownNow();
    }
    static boolean isSignedIn(AppSession session) {
        return session != null && session.signedIn;
    }
    static boolean shouldSkipRefresh(String cookie, String pending) {
        return cookie != null && cookie.equals(pending);
    }
    static boolean cookieChanged(String requestedCookie, String currentCookie) {
        return !Objects.equals(requestedCookie, currentCookie);
    }
    static String nextSettledDescription(AppSession session, String previousSettledDescription) {
        if (isSettled(session) && session.description != null) {
            return session.description;
        }
        return previousSettledDescription;
    }
    private void show(AppSession session) {
        AppSession effective = session != null ? session : AppSession.UNVERIFIED;
        current = effective;
        // A cookie recheck can show Checking before reporting the same account.
        // Only a changed, settled description should speak automatically.
        int mode = announcementMode(effective, lastSettledDescription);
        lastSettledDescription = nextSettledDescription(effective, lastSettledDescription);
        if (button != null) {
            button.setAccessibilityLiveRegion(mode);
            button.setText(label(effective));
            button.setContentDescription(contentDescription(effective));
        }
    }
    static boolean shouldRestartRefresh(String expectedCookie, String currentCookie) {
        return expectedCookie == null ? currentCookie != null : !expectedCookie.equals(currentCookie);
    }
    static boolean hasRgbPortrait(AppSession session) {
        return session != null && session.rgb != null && session.rgb.length() == 4096;
    }
    static boolean hasSvgPortrait(AppSession session) {
        return session != null && session.svg != null && session.svg.startsWith("<svg ");
    }
    static boolean hasPortraitSource(AppSession session) {
        return hasRgbPortrait(session) || hasSvgPortrait(session);
    }
    static int portraitBoundsPx(float density) {
        float safeDensity = Float.isNaN(density) || Float.isInfinite(density) ? 1.0f : Math.max(0.5f, density);
        return Math.max(1, Math.round(22 * safeDensity));
    }
    static int portraitPaddingPx(float density) {
        return portraitBoundsPx(density) / 6;
    }
    private void show(AppSession session, Bitmap portrait) {
        AppSession effective = session != null ? session : AppSession.UNVERIFIED;
        current = effective;
        // A cookie recheck can show Checking before reporting the same account.
        // Only a changed, settled description should speak automatically.
        int mode = announcementMode(effective, lastSettledDescription);
        if (isSettled(effective)) lastSettledDescription = effective.description;
        if (button != null) {
            button.setAccessibilityLiveRegion(mode);
            BitmapDrawable icon = null;
            if (portrait != null) {
                icon = new BitmapDrawable(button.getResources(), portrait);
                float density = button.getResources().getDisplayMetrics().density;
                int size = portraitBoundsPx(density);
                icon.setBounds(0, 0, size, size);
                button.setCompoundDrawablePadding(portraitPaddingPx(density));
            }
            button.setCompoundDrawablesRelative(icon, null, null, null);
            button.setText(label(effective));
            button.setContentDescription(contentDescription(effective));
        }
    }
    static boolean hasPortraitPayload(AppSession session) {
        if (session == null) return false;
        return (session.rgb != null && session.rgb.length() == 4096)
                || (session.svg != null && session.svg.startsWith("<svg "));
    }
    static int portraitIconSizePx(float density) {
        if (!Float.isFinite(density) || density <= 0f) return 0;
        return Math.round(22f * density);
    }
    static AppSession effectiveSession(AppSession session) {
        return session != null ? session : AppSession.UNVERIFIED;
    }
    static boolean shouldApplyResult(int request, int currentGeneration, boolean finishing, boolean destroyed) {
        return request == currentGeneration && !finishing && !destroyed;
    }
    static boolean hasCookieChanged(String expectedCookie, String currentCookie) {
        return expectedCookie == null ? currentCookie != null : !expectedCookie.equals(currentCookie);
    }
}
