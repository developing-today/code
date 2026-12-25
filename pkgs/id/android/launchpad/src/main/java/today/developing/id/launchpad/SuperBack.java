package today.developing.id.launchpad;

import java.net.URI;

/**
 * Pure-JDK coordinator for delegating Android Back to Super's in-page overlay handler
 * ({@code window.idSuperHandleBack()}) with a bounded timeout and single-fire generation token.
 */
final class SuperBack {
    static final String CHECK_SCRIPT =
            "(() => { try { return typeof window.idSuperHandleBack === 'function' "
            + "? window.idSuperHandleBack() === true : false; } catch (_) { return false; } })()";
    static final long TIMEOUT_MS = 400L;

    private long counter;
    private long activeGeneration;

    static boolean isSuperPage(String url) {
        if (url == null || url.isEmpty()) return false;
        URI uri = HostedLinks.https(url);
        if (uri == null || !HostedLinks.isSameOrigin(url)) return false;
        String path = uri.getRawPath();
        return path != null && (path.equals("/try/super") || path.startsWith("/try/super/"));
    }

    static boolean handled(String jsResult) {
        return "true".equals(jsResult);
    }

    synchronized long nextGeneration() {
        counter++;
        activeGeneration = counter;
        return activeGeneration;
    }

    synchronized boolean complete(long generation) {
        if (generation == 0 || generation != activeGeneration) return false;
        activeGeneration = 0;
        return true;
    }

    synchronized void cancel() {
        activeGeneration = 0;
    }

    synchronized boolean hasPending() {
        return activeGeneration != 0;
    }
}
