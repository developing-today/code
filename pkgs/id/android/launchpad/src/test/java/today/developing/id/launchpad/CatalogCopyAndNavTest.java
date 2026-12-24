package today.developing.id.launchpad;

import org.json.JSONObject;
import org.junit.Test;

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;

import static org.junit.Assert.*;

public final class CatalogCopyAndNavTest {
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
        String source = Files.readString(path, StandardCharsets.UTF_8);
        assertTrue("LaunchpadActivity bottom nav must include Super tab",
                source.contains("ViewerControls.action(nav, \"Super\", 1f, () -> hosted(CatalogRouting.SUPER_URL));"));
        assertTrue("LaunchpadActivity must keep Graph/Chat/Forums/Pages/Store tabs",
                source.contains("\"Graph\"") && source.contains("\"Chat\"")
                        && source.contains("\"Forums\"") && source.contains("\"Pages\"")
                        && source.contains("\"Store\""));
        assertFalse("LaunchpadActivity must not override onBackPressed()",
                source.contains("void onBackPressed()"));
    }

    @Test public void hostedActivityRemovesExternalBrowserDownloadDialog() throws Exception {
        Path path = Paths.get("src/main/java/today/developing/id/launchpad/HostedActivity.java");
        if (!Files.isRegularFile(path)) {
            path = Paths.get("pkgs/id/android/launchpad/src/main/java/today/developing/id/launchpad/HostedActivity.java");
        }
        String source = Files.readString(path, StandardCharsets.UTF_8);
        assertFalse("HostedActivity must not show external browser download prompt",
                source.contains("Download in your browser?"));
        assertTrue("HostedActivity must wire AppDownloads download listener",
                source.contains("downloads.startHttp("));
        assertTrue("HostedActivity must check SuperBack on Back",
                source.contains("SuperBack.isSuperPage("));
    }
}
