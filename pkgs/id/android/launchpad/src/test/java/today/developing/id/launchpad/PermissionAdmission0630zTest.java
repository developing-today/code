package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertSame;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicReference;
import org.junit.Test;

public final class PermissionAdmission0630zTest {
    private static final String VALID_SLUG = "clock-demo";
    private static final String VALID_NONCE_A =
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    private static final String VALID_NONCE_B =
            "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
    private static final String VALID_CONTENT_APP =
            "content/raw-blake3-256."
                    + "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    private static byte[] sampleWasmBytes() {
        return new byte[] {0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0x01, 0x04, 0x01, 0x60};
    }

    private static String sha256Hex(byte[] bytes) {
        return OfflineBundleDiff.hex(OfflineBundleDiff.newSha256().digest(bytes));
    }

    private static void drain(InputStream stream) throws IOException {
        byte[] buf = new byte[16];
        while (stream.read(buf) != -1) {
            // Drain stream so PermissionAdmission completes digest computation.
        }
        stream.close();
    }

    private static PermissionAdmission.Owner activeOwner(
            AtomicBoolean alive,
            AtomicInteger unsubCount,
            AtomicReference<Runnable> capturedCancel) {
        return new PermissionAdmission.Owner() {
            @Override
            public boolean current(PermissionAdmission.Request request) {
                return alive.get();
            }

            @Override
            public Runnable onWithdrawal(PermissionAdmission.Request request, Runnable cancel) {
                capturedCancel.set(cancel);
                return unsubCount::incrementAndGet;
            }
        };
    }

    @Test
    public void requestValidationEnforcesIdentifiersDigestSlugNonceAndOwner() {
        String digest = sha256Hex(sampleWasmBytes());
        AtomicBoolean alive = new AtomicBoolean(true);
        PermissionAdmission.Owner owner =
                activeOwner(alive, new AtomicInteger(), new AtomicReference<>());

        PermissionAdmission.Request standard =
                new PermissionAdmission.Request(
                        "clock.app_1", "dev-today", digest, VALID_SLUG, VALID_NONCE_A, owner);
        assertEquals(PermissionSheet.PROTOCOL + "/" + VALID_NONCE_A, standard.protocol());

        PermissionAdmission.Request contentKey =
                new PermissionAdmission.Request(
                        VALID_CONTENT_APP, "dev-today", digest, VALID_SLUG, VALID_NONCE_B, owner);
        assertEquals(VALID_CONTENT_APP, contentKey.app);

        String[][] invalidCases = new String[][] {
            {"bad app!", "dev-today", digest, VALID_SLUG, VALID_NONCE_A},
            {"clock.app_1", "", digest, VALID_SLUG, VALID_NONCE_A},
            {"clock.app_1", "dev-today", "not-a-digest", VALID_SLUG, VALID_NONCE_A},
            {"clock.app_1", "dev-today", digest, "INVALID_SLUG", VALID_NONCE_A},
            {"clock.app_1", "dev-today", digest, VALID_SLUG, "short-nonce"},
            {"clock.app_1", "dev-today", digest, VALID_SLUG, VALID_NONCE_A.toUpperCase()}
        };
        for (String[] row : invalidCases) {
            try {
                new PermissionAdmission.Request(row[0], row[1], row[2], row[3], row[4], owner);
                fail("Expected IllegalArgumentException for app=" + row[0] + " slug=" + row[3]);
            } catch (IllegalArgumentException expected) {
                assertEquals("Invalid reader admission", expected.getMessage());
            }
        }

        try {
            new PermissionAdmission.Request(
                    "clock.app_1", "dev-today", digest, VALID_SLUG, VALID_NONCE_A, null);
            fail("Expected IllegalArgumentException for null owner");
        } catch (IllegalArgumentException expected) {
            assertEquals("Invalid reader admission", expected.getMessage());
        }
    }

    @Test
    public void admitSucceedsAfterCompleteModuleReadAndRejectsNonceReplay() throws IOException {
        byte[] wasm = sampleWasmBytes();
        String digest = sha256Hex(wasm);
        String pageUrl = OfflineAssets.page(VALID_SLUG);
        String assetPath = OfflineAssets.PATH + "apps/" + VALID_SLUG + "-web.wasm";

        PermissionAdmission admission = new PermissionAdmission(Runnable::run);
        admission.navigate(pageUrl);
        drain(admission.module(assetPath, new ByteArrayInputStream(wasm)));

        AtomicBoolean alive = new AtomicBoolean(true);
        AtomicInteger unsubCount = new AtomicInteger();
        AtomicInteger dismissCount = new AtomicInteger();
        AtomicReference<Runnable> cancelHook = new AtomicReference<>();
        PermissionAdmission.Owner owner = activeOwner(alive, unsubCount, cancelHook);

        PermissionAdmission.Request first =
                new PermissionAdmission.Request(
                        "clock.app_1", "dev-today", digest, VALID_SLUG, VALID_NONCE_A, owner);
        PermissionAdmission.Session session =
                admission.admit(first, () -> pageUrl, s -> dismissCount::incrementAndGet);

        assertSame(first, session.request);
        assertTrue(session.current());

        // Replaying the same nonce must fail even while page and digest still match.
        PermissionAdmission.Request replay =
                new PermissionAdmission.Request(
                        "clock.app_1", "dev-today", digest, VALID_SLUG, VALID_NONCE_A, owner);
        try {
            admission.admit(replay, () -> pageUrl, s -> () -> {});
            fail("Expected duplicate nonce rejection");
        } catch (IllegalStateException expected) {
            assertEquals("Admission unavailable", expected.getMessage());
        }

        // Closing is idempotent and releases both dismiss and withdrawal callbacks once.
        session.close();
        session.close();
        assertFalse(session.current());
        assertEquals(1, dismissCount.get());
        assertEquals(1, unsubCount.get());
    }

    @Test
    public void moduleAmbiguityShortReadsAndNavigationInvalidateAdmission() throws IOException {
        byte[] wasm = sampleWasmBytes();
        String digest = sha256Hex(wasm);
        String pageUrl = OfflineAssets.page(VALID_SLUG);
        String assetPath = OfflineAssets.PATH + "apps/" + VALID_SLUG + "-web.wasm";

        AtomicBoolean alive = new AtomicBoolean(true);
        PermissionAdmission.Owner owner =
                activeOwner(alive, new AtomicInteger(), new AtomicReference<>());
        PermissionAdmission.Request req =
                new PermissionAdmission.Request(
                        "clock.app_1", "dev-today", digest, VALID_SLUG, VALID_NONCE_A, owner);

        // Short module (< 8 bytes) never records a digest.
        PermissionAdmission shortAdmission = new PermissionAdmission(Runnable::run);
        shortAdmission.navigate(pageUrl);
        drain(shortAdmission.module(assetPath, new ByteArrayInputStream("tiny".getBytes(StandardCharsets.UTF_8))));
        try {
            shortAdmission.admit(req, () -> pageUrl, s -> () -> {});
            fail("Expected short module to block admission");
        } catch (IllegalStateException expected) {
            assertEquals("Admission unavailable", expected.getMessage());
        }

        // Reading a second module on the same page marks the page ambiguous.
        PermissionAdmission ambiguousAdmission = new PermissionAdmission(Runnable::run);
        ambiguousAdmission.navigate(pageUrl);
        drain(ambiguousAdmission.module(assetPath, new ByteArrayInputStream(wasm)));
        drain(ambiguousAdmission.module(assetPath, new ByteArrayInputStream(wasm)));
        try {
            ambiguousAdmission.admit(req, () -> pageUrl, s -> () -> {});
            fail("Expected second module load on same page to block admission");
        } catch (IllegalStateException expected) {
            assertEquals("Admission unavailable", expected.getMessage());
        }

        // Navigating away detaches an active session via UI executor.
        List<Runnable> queued = new ArrayList<>();
        PermissionAdmission navAdmission = new PermissionAdmission(queued::add);
        navAdmission.navigate(pageUrl);
        drain(navAdmission.module(assetPath, new ByteArrayInputStream(wasm)));
        AtomicInteger dismissCount = new AtomicInteger();
        AtomicInteger unsubCount = new AtomicInteger();
        PermissionAdmission.Owner navOwner =
                activeOwner(alive, unsubCount, new AtomicReference<>());
        PermissionAdmission.Request navReq =
                new PermissionAdmission.Request(
                        "clock.app_1", "dev-today", digest, VALID_SLUG, VALID_NONCE_B, navOwner);
        PermissionAdmission.Session active =
                navAdmission.admit(navReq, () -> pageUrl, s -> dismissCount::incrementAndGet);
        assertTrue(active.current());

        navAdmission.navigate(OfflineAssets.page("other-app"));
        assertFalse(active.current());
        for (Runnable r : queued) {
            r.run();
        }
        assertEquals(1, dismissCount.get());
        assertEquals(1, unsubCount.get());
    }

    @Test
    public void withdrawalDuringOpenCleansUpAndThrowsBindingWithdrawn() throws IOException {
        byte[] wasm = sampleWasmBytes();
        String digest = sha256Hex(wasm);
        String pageUrl = OfflineAssets.page(VALID_SLUG);
        String assetPath = OfflineAssets.PATH + "apps/" + VALID_SLUG + "-web.wasm";

        PermissionAdmission admission = new PermissionAdmission(Runnable::run);
        admission.navigate(pageUrl);
        drain(admission.module(assetPath, new ByteArrayInputStream(wasm)));

        AtomicBoolean alive = new AtomicBoolean(true);
        AtomicInteger unsubCount = new AtomicInteger();
        AtomicInteger dismissCount = new AtomicInteger();
        AtomicReference<Runnable> cancelHook = new AtomicReference<>();
        PermissionAdmission.Owner owner = activeOwner(alive, unsubCount, cancelHook);

        PermissionAdmission.Request req =
                new PermissionAdmission.Request(
                        "clock.app_1", "dev-today", digest, VALID_SLUG, VALID_NONCE_A, owner);

        try {
            admission.admit(
                    req,
                    () -> pageUrl,
                    session -> {
                        // Simulate owner withdrawing right as dialog opens.
                        alive.set(false);
                        return dismissCount::incrementAndGet;
                    });
            fail("Expected Binding withdrawn when owner becomes inactive during open");
        } catch (IllegalStateException expected) {
            assertEquals("Binding withdrawn", expected.getMessage());
        }
        assertEquals(1, dismissCount.get());
        assertEquals(1, unsubCount.get());
    }
}
