package today.developing.id.launchpad;

import org.junit.Test;

import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;
import java.util.Set;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

public final class OfflineBundleRefresh0732zTest {

    private static final String DIGEST_A =
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    private static final String DIGEST_B =
            "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

    @Test
    public void constantsAndParseCatalogDigestsPreferWasmShaAndFailClosed() {
        assertEquals(
                CatalogRouting.ORIGIN + "/" + OfflineAssets.PATH + "catalog.json",
                OfflineBundleRefresh.CATALOG_URL);
        assertEquals(4 * 1024 * 1024, OfflineBundleRefresh.MAX_CATALOG_BYTES);
        assertEquals(64, OfflineBundleRefresh.MAX_JSON_DEPTH);

        assertTrue(OfflineBundleRefresh.parseCatalogDigests(null).isEmpty());
        assertTrue(OfflineBundleRefresh.parseCatalogDigests("").isEmpty());
        assertTrue(OfflineBundleRefresh.parseCatalogDigests("[]").isEmpty());
        assertTrue(OfflineBundleRefresh.parseCatalogDigests("{}").isEmpty());
        assertTrue(OfflineBundleRefresh.parseCatalogDigests("[{\"id\":\"broken\"").isEmpty());

        String json = "["
                + "{\"id\":\"zeta\",\"sha256\":\"" + DIGEST_B + "\"},"
                + "{\"id\":\"alpha\",\"sha256\":\"" + DIGEST_B + "\",\"wasmSha256\":\"" + DIGEST_A + "\"},"
                + "{\"id\":\"BAD_ID\",\"sha256\":\"" + DIGEST_A + "\"},"
                + "{\"id\":\"short-hash\",\"wasmSha256\":\"deadbeef\"}"
                + "]";
        Map<String, String> parsed = OfflineBundleRefresh.parseCatalogDigests(json);
        assertEquals(2, parsed.size());
        assertEquals(DIGEST_A, parsed.get("alpha"));
        assertEquals(DIGEST_B, parsed.get("zeta"));
        assertEquals(Arrays.asList("alpha", "zeta"), Arrays.asList(parsed.keySet().toArray(new String[0])));
        try {
            parsed.put("extra", DIGEST_A);
            fail("Expected UnsupportedOperationException for unmodifiable parsed map");
        } catch (UnsupportedOperationException expected) {
            // expected
        }
    }

    @Test
    public void filterInstalledDigestsIntersectsRemoteInstalledAndAllowedSets() {
        Map<String, String> remote = new HashMap<>();
        remote.put("alpha", DIGEST_A);
        remote.put("beta", DIGEST_B);
        remote.put("gamma", DIGEST_A);
        remote.put("bad-digest", "NOTHEX");
        remote.put("BAD_ID", DIGEST_A);

        Set<String> installed = new HashSet<>(Arrays.asList("alpha", "beta", "bad-digest", "BAD_ID"));
        Set<String> allowed = new HashSet<>(Arrays.asList("alpha", "gamma", "bad-digest", "BAD_ID"));

        Map<String, String> filtered = OfflineBundleRefresh.filterInstalledDigests(remote, installed, allowed);
        assertEquals(Collections.singletonMap("alpha", DIGEST_A), filtered);

        assertTrue(OfflineBundleRefresh.filterInstalledDigests(null, installed, allowed).isEmpty());
        assertTrue(OfflineBundleRefresh.filterInstalledDigests(remote, Collections.<String>emptySet(), allowed).isEmpty());
        assertTrue(OfflineBundleRefresh.filterInstalledDigests(remote, installed, null).isEmpty());
    }

    @Test
    public void refreshInstalledFailsClosedOnNullArguments() {
        Map<String, String> remote = Collections.singletonMap("alpha", DIGEST_A);
        Set<String> allowed = Collections.singleton("alpha");
        assertTrue(OfflineBundleRefresh.refreshInstalled(null, remote, allowed, id -> null).isEmpty());
        assertTrue(OfflineBundleRefresh.refreshInstalled(null, null, null, null).isEmpty());
    }
}
