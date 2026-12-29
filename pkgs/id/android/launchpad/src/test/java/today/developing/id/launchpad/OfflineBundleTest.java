package today.developing.id.launchpad;

import org.junit.Test;

import java.net.URI;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.HashSet;
import java.util.Set;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

import static org.junit.Assert.*;

/** Check the actual Gradle output, after Sync includes and excludes have run. */
public final class OfflineBundleTest {
    private static final Pattern HTML = Pattern.compile(
            "<(?:script|link)\\b[^>]*?\\b(?:src|href)=[\"']([^\"']+)[\"']");
    private static final Pattern IMPORT = Pattern.compile(
            "(?m)^\\s*(?:import|export)\\s+(?:(?:[^;\"']*?)\\bfrom\\s*)?[\"']([^\"']+)[\"']");

    @Test public void everyStaticPlayerDependencyIsBothInstalledAndRoutable() throws Exception {
        // Oracle: walk from the entry HTML with URL resolution like a browser.
        // An allowlisted name alone is insufficient if Sync dropped that file.
        Path assets = Path.of(System.getProperty("launchpad.assets"));
        assertTrue(Files.isRegularFile(assets.resolve("packaged.json")));
        assertTrue(Files.isRegularFile(assets.resolve("try/community/target.mjs")));
        // Both variants fetch verified modules into app-private storage.
        assertTrue(BuildConfig.PRIVATE_MODULES);
        if (!BuildConfig.DEBUG) assertEquals("today.developing.id.launchpad", BuildConfig.APPLICATION_ID);
        Path bundledModules = assets.resolve("try/player/apps");
        if (Files.isDirectory(bundledModules)) {
            try (var files = Files.list(bundledModules)) {
                assertFalse("Offline modules must be staged by variant, outside common assets",
                        files.anyMatch(Files::isRegularFile));
            }
        }
        for (String file : new String[]{"appearance.css", "appearance.mjs", "portraits.mjs", "audio.mjs"}) {
            String name = "try/community/" + file;
            String url = "https://appassets.androidplatform.net/" + name;
            assertEquals(name, OfflineAssets.resolve(url, false, Set.of()));
            assertNull(OfflineAssets.resolve(url, true, Set.of()));
            assertNull(OfflineAssets.resolve(url + "?extra", false, Set.of()));
            visit(assets, name, new HashSet<>());
        }
        // The input determines whether we expect a shell. A missing output
        // must not let a broken full handoff skip the dependency walk.
        Path source = Path.of(System.getProperty("launchpad.playerSource"));
        if (!Files.isRegularFile(source.resolve("index.html"))) {
            assertFalse("Catalog-only builds must not install a partial player",
                    Files.exists(assets.resolve("try/player")));
            return;
        }
        Set<String> visited = new HashSet<>();
        visit(assets, "try/player/index.html", visited);
        // The graph host and replay stylesheet are loaded on demand.
        for (String path : new String[]{"try/graph/android-ordered.mjs", "try/player/replay.css"}) {
            assertEquals(path, OfflineAssets.resolve("https://appassets.androidplatform.net/" + path,
                    false, Set.of()));
            visit(assets, path, visited);
        }
        assertTrue(visited.contains("try/graph/ordered-reads.mjs"));
        assertTrue(visited.contains("try/graph/ordered-cache.mjs"));
        assertTrue(visited.contains("try/graph/cache-summary.mjs"));
        assertTrue(visited.contains("try/graph/blake3.mjs"));
        assertTrue(visited.contains("try/player/graph-stream.mjs"));
        assertTrue(visited.contains("try/player/player.mjs"));
        assertTrue(visited.contains("try/player/touch/view.mjs"));
        assertTrue(visited.contains("try/player/touch/tool-form.mjs"));
        assertTrue(visited.contains("try/community/target.mjs"));
        assertTrue(Files.isRegularFile(assets.resolve("try/player/catalog.json")));
    }

    @Test public void graphModulesAreOnlyExactLocalSubresources() {
        // Oracle: only packaged dependencies, never a graph API or a navigation.
        String origin = "https://appassets.androidplatform.net/";
        for (String file : new String[]{"android-ordered", "ordered-reads", "ordered-cache", "batch", "bundle-manifest",
                "cache-summary", "read-pull", "chunks", "pack", "blake3"}) {
            String path = "try/graph/" + file + ".mjs";
            String url = origin + path;
            assertEquals(path, OfflineAssets.resolve(url, false, Set.of()));
            assertEquals("text/javascript", OfflineAssets.mime(path));
            assertNull(OfflineAssets.resolve(url, true, Set.of()));
            assertNull(OfflineAssets.resolve(url + "?v=1", false, Set.of()));
            assertNull(OfflineAssets.resolve("https://other.test/" + path, false, Set.of()));
        }
        for (String path : new String[]{"try/graph/api", "try/graph/api?blob=id", "try/graph/app.mjs",
                "try/graph/%70ack.mjs", "try/graph/../graph/pack.mjs", "try/store/store.mjs",
                "try/graph/cache-summary.mjs#fragment", "try/graph/cache-policy.mjs",
                "try/community/people.mjs", "try/platforms/private.mjs"}) {
            assertNull(OfflineAssets.resolve(origin + path, false, Set.of()));
        }
    }

    private static void visit(Path assets, String path, Set<String> visited) throws Exception {
        if (!visited.add(path)) return;
        Path file = assets.resolve(path);
        assertTrue("Missing bundled asset " + path, Files.isRegularFile(file));
        if (path.endsWith(".css")) return;
        URI url = URI.create(OfflineAssets.ROOT).resolve("/" + path);
        Matcher matches = (path.endsWith(".html") ? HTML : IMPORT).matcher(new String(Files.readAllBytes(file), StandardCharsets.UTF_8));
        while (matches.find()) {
            URI child = url.resolve(matches.group(1));
            String expected = child.getPath().substring(1);
            assertEquals("Unroutable import in " + path, expected,
                    OfflineAssets.resolve(child.toString(), false, Set.of()));
            visit(assets, expected, visited);
        }
    }
}
