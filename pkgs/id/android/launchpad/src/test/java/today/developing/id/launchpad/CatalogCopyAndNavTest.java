package today.developing.id.launchpad;

import org.json.JSONObject;
import org.junit.Test;

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;

import static org.junit.Assert.*;

public final class CatalogCopyAndNavTest {
    // Files.readString is Java 11; the Android unit-test compile
    // classpath does not provide it (#30751, run 51651446385).
    private static String readSource(Path path) throws Exception {
        return new String(Files.readAllBytes(path), StandardCharsets.UTF_8);
    }

    @Test public void launchOptionsHintReflectsCloudflareSyncAndLocalOfflineCache() throws Exception {
        JSONObject item = new JSONObject()
                .put("id", "chess")
                .put("kind", "app")
                .put("namespace", "id")
                .put("shards", 1)
                .put("launch", "/try/player/?app=chess");
        Catalog.LaunchOptions options = new Catalog.LaunchOptions(item, null, true);
        assertEquals("chess", options.offlineId);
        assertTrue("Expected Cloudflare sync framing: " + options.hint,
                options.hint.contains("Cloudflare"));
        assertTrue("Expected local cache framing: " + options.hint,
                options.hint.contains("caches"));
        assertFalse("Must not claim saves stay only in offline player: " + options.hint,
                options.hint.contains("stay in the offline player"));
    }

    @Test public void launchpadActivityBottomNavIncludesSuperTabAndNoBackOverride() throws Exception {
        Path path = Paths.get("src/main/java/today/developing/id/launchpad/LaunchpadActivity.java");
        if (!Files.isRegularFile(path)) {
            path = Paths.get("pkgs/id/android/launchpad/src/main/java/today/developing/id/launchpad/LaunchpadActivity.java");
        }
        String source = readSource(path);
        assertTrue("LaunchpadActivity bottom nav must wrap in HorizontalScrollView",
                source.contains("HorizontalScrollView navScroll = new HorizontalScrollView(this);")
                        && source.contains("navScroll.setHorizontalFadingEdgeEnabled(true);")
                        && source.contains("navScroll.setFadingEdgeLength(dp(24));")
                        && source.contains("navScroll.setFillViewport(true);")
                        && source.contains("navScroll.addView(nav);"));
        assertTrue("LaunchpadActivity bottom nav must use symmetric dp(2) outer / dp(4) inner margins",
                source.contains("lp.setMarginStart(navHalfGap);")
                        && source.contains("lp.setMarginEnd(navHalfGap);"));
        assertTrue("LaunchpadActivity bottom nav must include Super tab",
                source.contains("ViewerControls.action(nav, \"Super\", 1f, () -> hosted(CatalogRouting.SUPER_URL));"));
        assertTrue("LaunchpadActivity must keep Graph/Chat/Forums/Pages/Store tabs",
                source.contains("\"Graph\"") && source.contains("\"Chat\"")
                        && source.contains("\"Forums\"") && source.contains("\"Pages\"")
                        && source.contains("\"Store\""));
        assertFalse("LaunchpadActivity must not override onBackPressed()",
                source.contains("void onBackPressed()"));
        assertFalse("LaunchpadActivity must not call registerBackCallback(",
                source.contains("registerBackCallback("));
    }

    @Test public void playerActivityHidesShelfDownloadAndAllowsBlobConnectSrc() throws Exception {
        Path path = Paths.get("src/main/java/today/developing/id/launchpad/PlayerActivity.java");
        if (!Files.isRegularFile(path)) {
            path = Paths.get("pkgs/id/android/launchpad/src/main/java/today/developing/id/launchpad/PlayerActivity.java");
        }
        String source = readSource(path);
        assertTrue("PlayerActivity must hide .shelf-download offline",
                source.contains(".shelf-download,#offline"));
        assertTrue("PlayerActivity CSP must allow connect-src 'self' blob:",
                source.contains("connect-src 'self' blob:;"));
        assertTrue("PlayerActivity must toast on offline .download click",
                source.contains("Bundle download requires an online connection."));
        assertFalse("PlayerActivity must not initialize AppDownloads as a field initializer",
                source.contains("private final AppDownloads downloads = new AppDownloads"));
        assertTrue("PlayerActivity must initialize AppDownloads in onCreate()",
                source.contains("downloads = new AppDownloads(this, true);"));
    }

    @Test public void hostedActivityRemovesExternalBrowserDownloadDialog() throws Exception {
        Path path = Paths.get("src/main/java/today/developing/id/launchpad/HostedActivity.java");
        if (!Files.isRegularFile(path)) {
            path = Paths.get("pkgs/id/android/launchpad/src/main/java/today/developing/id/launchpad/HostedActivity.java");
        }
        String source = readSource(path);
        assertFalse("HostedActivity must not show external browser download prompt",
                source.contains("Download in your browser?"));
        assertFalse("HostedActivity must not show misleading 'Saving inside Launchpad…' toast",
                source.contains("Saving inside Launchpad"));
        assertTrue("HostedActivity must wire AppDownloads download listener",
                source.contains("downloads.startHttp("));
        assertTrue("HostedActivity must invoke triggerBlobUrl for blob: links",
                source.contains("downloads.triggerBlobUrl("));
        assertTrue("HostedActivity must check SuperBack on Back",
                source.contains("SuperBack.isSuperPage("));
        assertTrue("HostedActivity must handle step_up_required dialog with re-approval guidance",
                source.contains("Verify your account first")
                        && source.contains("Opening verification refreshes your session"));
        assertTrue("HostedActivity must scope approve-link interception to same-origin and main-frame Toast",
                source.contains("HostedLinks.isSameOrigin(url) || destination != null")
                        && source.contains("else if (request.isForMainFrame())"));
    }

    @Test public void appDownloadsShimExposesStoreM2NativeMethods() throws Exception {
        Path path = Paths.get("src/main/java/today/developing/id/launchpad/AppDownloads.java");
        if (!Files.isRegularFile(path)) {
            path = Paths.get("pkgs/id/android/launchpad/src/main/java/today/developing/id/launchpad/AppDownloads.java");
        }
        String source = readSource(path);
        assertTrue("AppDownloads must expose downloadUrl and saveBase64 on window.idNativeDownload",
                source.contains("window.idNativeDownload = { saveBlob, saveDataUrl, saveUrl, downloadUrl, saveBase64 };"));
        int start = source.indexOf("private static final String JS_SHIM_TEMPLATE =");
        int end = source.indexOf("private static final class PendingStream", start);
        assertTrue("JS_SHIM_TEMPLATE bounds found", start > 0 && end > start);
        String shimBlock = source.substring(start, end);
        int firstPct = shimBlock.indexOf('%');
        assertTrue("JS_SHIM_TEMPLATE must contain %s placeholder", firstPct >= 0 && shimBlock.startsWith("%s", firstPct));
        assertEquals("JS_SHIM_TEMPLATE must contain only one % placeholder for String.format",
                -1, shimBlock.indexOf('%', firstPct + 2));
        assertTrue("AppDownloads must enforce raw base64 cap and strict regex",
                shimBlock.contains("MAX_BASE64_RAW_CHARS")
                        && shimBlock.contains("[A-Za-z0-9+\\\\/]{4}"));
        assertTrue("AppDownloads must resolve relative saveUrl URLs and forward mime",
                shimBlock.contains("new URL(String(url || ''), location.href).href")
                        && shimBlock.contains("mime: safeMime"));
        assertTrue("AppDownloads must cap concurrent saveDataUrl jobs and rate-limit error toasts",
                source.contains("MAX_ACTIVE_DATA_URL_JOBS = 1")
                        && source.contains("ERROR_TOAST_COOLDOWN_MS = 2_000L"));
    }
}
