package today.developing.id.launchpad;

import org.junit.Test;

import java.io.ByteArrayInputStream;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.nio.file.Files;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

import static org.junit.Assert.*;

public final class OfflineBundleStore2223zTest {
    private static byte[] wasm(int... payload) {
        byte[] bytes = new byte[8 + payload.length];
        byte[] header = {0, 0x61, 0x73, 0x6d, 1, 0, 0, 0};
        System.arraycopy(header, 0, bytes, 0, header.length);
        for (int i = 0; i < payload.length; i++) {
            bytes[8 + i] = (byte) payload[i];
        }
        return bytes;
    }

    private static String digest(byte[] bytes) {
        return OfflineBundleDiff.sha256Hex(bytes);
    }

    @Test public void validIdEnforcesCharsetAndLengthLimits() {
        assertTrue(OfflineBundleStore.validId("a"));
        assertTrue(OfflineBundleStore.validId("0"));
        assertTrue(OfflineBundleStore.validId("a" + "b".repeat(79)));

        assertFalse(OfflineBundleStore.validId(null));
        assertFalse(OfflineBundleStore.validId(""));
        assertFalse(OfflineBundleStore.validId("-leading-dash"));
        assertFalse(OfflineBundleStore.validId("UpperCase"));
        assertFalse(OfflineBundleStore.validId("under_score"));
        assertFalse(OfflineBundleStore.validId("a" + "b".repeat(80)));
    }

    @Test public void openAssetPathMatchesExactOfflineModuleRouteOnly() throws Exception {
        File files = Files.createTempDirectory("offline-store-asset-2223z").toFile();
        OfflineBundleStore store = new OfflineBundleStore(files);
        byte[] mod = wasm(4, 2);
        store.install("chess", new ByteArrayInputStream(mod));

        String validPath = OfflineAssets.PATH + "apps/chess-web.wasm";
        try (InputStream in = store.openAssetPath(validPath)) {
            assertNotNull(in);
            assertArrayEquals(mod, in.readAllBytes());
        }

        assertNull(store.openAssetPath(null));
        assertNull(store.openAssetPath("wrong/apps/chess-web.wasm"));
        assertNull(store.openAssetPath(OfflineAssets.PATH + "apps/chess.wasm"));
        assertNull(store.openAssetPath(OfflineAssets.PATH + "apps/../chess-web.wasm"));
        assertNull(store.openAssetPath(OfflineAssets.PATH + "apps/not-installed-web.wasm"));
    }

    @Test public void installWithDigestManifestAndRemoveLifecycle() throws Exception {
        File files = Files.createTempDirectory("offline-store-digest-2223z").toFile();
        OfflineBundleStore store = new OfflineBundleStore(files);
        byte[] v1 = wasm(1, 1);
        byte[] v2 = wasm(2, 2);
        String h1 = digest(v1);
        String h2 = digest(v2);

        assertThrows(IllegalArgumentException.class,
                () -> store.installWithDigest("chess", new ByteArrayInputStream(v1), "not-a-digest"));
        assertThrows(IOException.class,
                () -> store.install("chess", null));

        store.installWithDigest("chess", new ByteArrayInputStream(v1), h1);
        assertEquals(Collections.singletonMap("chess", h1), store.readDigests());

        assertThrows(IOException.class,
                () -> store.installWithDigest("chess", new ByteArrayInputStream(v2), h1));
        assertArrayEquals(v1, store.open("chess").readAllBytes());
        assertEquals(Collections.singletonMap("chess", h1), store.readDigests());

        // Plain install clears the prior digest manifest entry for that ID.
        store.install("chess", new ByteArrayInputStream(v2));
        assertTrue(store.readDigests().isEmpty());
        assertArrayEquals(v2, store.open("chess").readAllBytes());

        // Re-record digest and verify remove() cleans both module and manifest entry.
        store.installWithDigest("chess", new ByteArrayInputStream(v2), h2);
        assertEquals(Collections.singletonMap("chess", h2), store.readDigests());
        assertTrue(store.remove("chess"));
        assertFalse(store.isInstalled("chess"));
        assertTrue(store.readDigests().isEmpty());
        assertFalse(store.remove("../evil"));
        assertTrue(store.remove("never-installed"));
    }

    @Test public void readDigestsFiltersOrphansAndRefreshHandlesMissingAndRemoved() throws Exception {
        File files = Files.createTempDirectory("offline-store-orphan-2223z").toFile();
        OfflineBundleStore store = new OfflineBundleStore(files);
        byte[] installedBytes = wasm(7, 7);
        String hInstalled = digest(installedBytes);
        String hGhost = digest(wasm(8, 8));
        String hNew = digest(wasm(9, 9));

        store.install("kept", new ByteArrayInputStream(installedBytes));
        Map<String, String> seeded = new HashMap<String, String>();
        seeded.put("kept", hInstalled);
        seeded.put("ghost", hGhost);
        store.writeDigests(seeded);

        // readDigests returns only actually installed modules.
        assertEquals(Collections.singletonMap("kept", hInstalled), store.readDigests());

        assertThrows(IllegalArgumentException.class,
                () -> store.refresh(Collections.singletonMap("kept", hInstalled), null));

        // Refresh where "kept" is removed remotely and "missing-new" fails to download.
        List<OfflineBundleDiff.RefreshOutcome> outcomes = store.refresh(
                Collections.singletonMap("missing-new", hNew),
                id -> { throw new IOException("offline"); });

        Map<String, OfflineBundleDiff.RefreshOutcome> byId = new HashMap<String, OfflineBundleDiff.RefreshOutcome>();
        for (OfflineBundleDiff.RefreshOutcome outcome : outcomes) {
            byId.put(outcome.id, outcome);
        }
        assertEquals(OfflineBundleDiff.ModuleState.REMOVED, byId.get("kept").state);
        assertTrue(store.isInstalled("kept"));
        assertEquals(OfflineBundleDiff.ModuleState.MISSING, byId.get("missing-new").state);
        assertNull(byId.get("missing-new").retainedDigest);
        assertEquals(hNew, byId.get("missing-new").expectedDigest);

        store.writeDigests(Collections.<String, String>emptyMap());
        assertTrue(store.readDigests().isEmpty());
    }
}
