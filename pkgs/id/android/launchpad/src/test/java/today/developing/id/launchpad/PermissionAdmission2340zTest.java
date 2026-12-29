package today.developing.id.launchpad;

import java.io.ByteArrayInputStream;
import java.io.InputStream;
import java.util.ArrayDeque;
import java.util.Arrays;
import org.junit.Test;
import static org.junit.Assert.*;

/**
 * Boundary and failure-rollback regression tests for PermissionAdmission:
 * request validation limits, stream hashing edge cases, ambiguity revocation,
 * and fail-closed admission rollback.
 */
public class PermissionAdmission2340zTest {
    private static final String SLUG = "checklist";
    private static final String PAGE = OfflineAssets.page(SLUG);
    private static final String APP_HASH = "content/raw-blake3-256." + "d".repeat(64);
    private static final String PUBLISHER = "pub.developing-today_1";
    private static final String NONCE_A = "1".repeat(64);
    private static final String NONCE_B = "2".repeat(64);
    private static final byte[] WASM_16 = {
        0, 97, 115, 109, 1, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8
    };
    private static final String BUILD_16 = OfflineBundleDiff.sha256Hex(WASM_16);

    private static final class StubOwner implements PermissionAdmission.Owner {
        boolean live = true;
        boolean throwInCurrent = false;
        int unsubscribed = 0;
        int closed = 0;
        PermissionAdmission.Request expected;

        PermissionAdmission.Request request(String nonce) {
            expected = new PermissionAdmission.Request(APP_HASH, PUBLISHER, BUILD_16, SLUG, nonce, this);
            return expected;
        }

        @Override
        public boolean current(PermissionAdmission.Request request) {
            if (throwInCurrent) {
                throw new IllegalStateException("owner unavailable");
            }
            return live && request == expected;
        }

        @Override
        public Runnable onWithdrawal(PermissionAdmission.Request request, Runnable cancel) {
            return () -> unsubscribed++;
        }

        Runnable open(PermissionAdmission.Session session) {
            assertTrue(session.current());
            return () -> closed++;
        }
    }

    @Test
    public void requestValidationEnforcesExactLengthAndFormatBounds() {
        StubOwner owner = new StubOwner();
        String maxApp = "a".repeat(128);
        String maxPub = "p".repeat(128);
        PermissionAdmission.Request ok =
                new PermissionAdmission.Request(maxApp, maxPub, BUILD_16, SLUG, NONCE_A, owner);
        assertEquals(PermissionSheet.PROTOCOL + "/" + NONCE_A, ok.protocol());
        assertEquals(maxApp, ok.app);
        assertEquals(maxPub, ok.publisher);

        PermissionAdmission.Request hashApp =
                new PermissionAdmission.Request(APP_HASH, PUBLISHER, BUILD_16, SLUG, NONCE_A, owner);
        assertEquals(APP_HASH, hashApp.app);

        assertThrows(IllegalArgumentException.class,
                () -> new PermissionAdmission.Request(null, PUBLISHER, BUILD_16, SLUG, NONCE_A, owner));
        assertThrows(IllegalArgumentException.class,
                () -> new PermissionAdmission.Request("a".repeat(129), PUBLISHER, BUILD_16, SLUG, NONCE_A, owner));
        assertThrows(IllegalArgumentException.class,
                () -> new PermissionAdmission.Request("content/raw-blake3-256." + "d".repeat(63), PUBLISHER, BUILD_16, SLUG, NONCE_A, owner));
        assertThrows(IllegalArgumentException.class,
                () -> new PermissionAdmission.Request("content/raw-blake3-256." + "D".repeat(64), PUBLISHER, BUILD_16, SLUG, NONCE_A, owner));
        assertThrows(IllegalArgumentException.class,
                () -> new PermissionAdmission.Request(APP_HASH, null, BUILD_16, SLUG, NONCE_A, owner));
        assertThrows(IllegalArgumentException.class,
                () -> new PermissionAdmission.Request(APP_HASH, "p".repeat(129), BUILD_16, SLUG, NONCE_A, owner));
        assertThrows(IllegalArgumentException.class,
                () -> new PermissionAdmission.Request(APP_HASH, PUBLISHER, "not-a-sha256", SLUG, NONCE_A, owner));
        assertThrows(IllegalArgumentException.class,
                () -> new PermissionAdmission.Request(APP_HASH, PUBLISHER, BUILD_16, "", NONCE_A, owner));
        assertThrows(IllegalArgumentException.class,
                () -> new PermissionAdmission.Request(APP_HASH, PUBLISHER, BUILD_16, SLUG, null, owner));
        assertThrows(IllegalArgumentException.class,
                () -> new PermissionAdmission.Request(APP_HASH, PUBLISHER, BUILD_16, SLUG, NONCE_A, null));
    }

    @Test
    public void moduleStreamPassThroughShortAndEarlyCloseCasesFailClosed() throws Exception {
        PermissionAdmission host = new PermissionAdmission(Runnable::run);
        StubOwner owner = new StubOwner();

        ByteArrayInputStream passthrough = new ByteArrayInputStream(WASM_16);
        assertSame(passthrough, host.module(OfflineAssets.modulePath(SLUG), passthrough));

        host.navigate(null);
        ByteArrayInputStream afterNullNav = new ByteArrayInputStream(WASM_16);
        assertSame(afterNullNav, host.module(OfflineAssets.modulePath(SLUG), afterNullNav));

        // Fewer than 8 bytes cannot establish a module digest.
        byte[] tooShort = Arrays.copyOf(WASM_16, 7);
        String shortDigest = OfflineBundleDiff.sha256Hex(tooShort);
        host.navigate(PAGE);
        try (InputStream s = host.module(OfflineAssets.modulePath(SLUG), new ByteArrayInputStream(tooShort))) {
            assertEquals(7, s.available());
            assertArrayEquals(tooShort, s.readAllBytes());
        }
        PermissionAdmission.Request shortReq =
                new PermissionAdmission.Request(APP_HASH, PUBLISHER, shortDigest, SLUG, NONCE_A, owner);
        owner.expected = shortReq;
        assertThrows(IllegalStateException.class, () -> host.admit(shortReq, () -> PAGE, owner::open));

        // Closing stream before EOF prevents digest completion.
        host.navigate(PAGE);
        InputStream closedEarly = host.module(OfflineAssets.modulePath(SLUG), new ByteArrayInputStream(WASM_16));
        byte[] prefix = new byte[8];
        assertEquals(8, closedEarly.read(prefix, 0, 8));
        closedEarly.close();
        assertThrows(IllegalStateException.class, () -> host.admit(owner.request(NONCE_A), () -> PAGE, owner::open));
    }

    @Test
    public void chunkedOffsetReadMatchesExactSha256AndAdmitsCleanly() throws Exception {
        PermissionAdmission host = new PermissionAdmission(Runnable::run);
        StubOwner owner = new StubOwner();
        host.navigate(PAGE);

        byte[] buffer = new byte[24];
        try (InputStream in = host.module(OfflineAssets.modulePath(SLUG), new ByteArrayInputStream(WASM_16))) {
            int n1 = in.read(buffer, 2, 5);
            int n2 = in.read(buffer, 7, 11);
            int eof = in.read(buffer, 18, 4);
            assertEquals(5, n1);
            assertEquals(11, n2);
            assertEquals(-1, eof);
        }
        assertArrayEquals(WASM_16, Arrays.copyOfRange(buffer, 2, 18));

        PermissionAdmission.Session session = host.admit(owner.request(NONCE_A), () -> PAGE, owner::open);
        assertTrue(session.current());
        session.close();
        assertFalse(session.current());
        assertEquals(1, owner.closed);
        assertEquals(1, owner.unsubscribed);
    }

    @Test
    public void wrongModuleSlugQueuesDetachAndMarksPageAmbiguous() throws Exception {
        ArrayDeque<Runnable> ui = new ArrayDeque<>();
        PermissionAdmission host = new PermissionAdmission(ui::add);
        StubOwner owner = new StubOwner();
        host.navigate(PAGE);

        ByteArrayInputStream raw = new ByteArrayInputStream(WASM_16);
        assertSame(raw, host.module(OfflineAssets.modulePath("counter"), raw));
        assertEquals(1, ui.size());
        ui.remove().run();

        assertThrows(IllegalStateException.class, () -> host.admit(owner.request(NONCE_A), () -> PAGE, owner::open));
    }

    @Test
    public void openFailureAndSupplierExceptionsRollbackAndConsumeNonce() throws Exception {
        PermissionAdmission host = new PermissionAdmission(Runnable::run);
        StubOwner owner = new StubOwner();
        host.navigate(PAGE);
        try (InputStream in = host.module(OfflineAssets.modulePath(SLUG), new ByteArrayInputStream(WASM_16))) {
            in.readAllBytes();
        }

        // Exception inside currentPage supplier fails closed before subscribing.
        assertThrows(IllegalStateException.class, () -> host.admit(owner.request(NONCE_A), () -> {
            throw new RuntimeException("webview gone");
        }, owner::open));
        assertEquals(0, owner.unsubscribed);

        // Exception inside owner.current fails closed before subscribing.
        owner.throwInCurrent = true;
        assertThrows(IllegalStateException.class, () -> host.admit(owner.request(NONCE_A), () -> PAGE, owner::open));
        owner.throwInCurrent = false;
        assertEquals(0, owner.unsubscribed);

        // open returning null rolls back subscription and consumes NONCE_A.
        assertThrows(IllegalStateException.class,
                () -> host.admit(owner.request(NONCE_A), () -> PAGE, session -> null));
        assertEquals(1, owner.unsubscribed);

        // Reusing NONCE_A is refused even after rollback.
        assertThrows(IllegalStateException.class,
                () -> host.admit(owner.request(NONCE_A), () -> PAGE, owner::open));

        // open throwing RuntimeException rolls back subscription and consumes NONCE_B.
        assertThrows(RuntimeException.class,
                () -> host.admit(owner.request(NONCE_B), () -> PAGE, session -> {
                    throw new RuntimeException("dialog crash");
                }));
        assertEquals(2, owner.unsubscribed);
        assertThrows(IllegalStateException.class,
                () -> host.admit(owner.request(NONCE_B), () -> PAGE, owner::open));
    }
}
