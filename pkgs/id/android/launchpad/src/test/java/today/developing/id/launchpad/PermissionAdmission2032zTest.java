package today.developing.id.launchpad;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicReference;
import org.junit.Test;
import static org.junit.Assert.*;

/**
 * Contract tests for {@link PermissionAdmission} identity validation, module
 * response hashing, single-use nonces, and withdrawal/navigation teardown.
 */
public class PermissionAdmission2032zTest {
    private static final String SLUG = "checklist";
    private static final String PAGE = OfflineAssets.page(SLUG);
    private static final String CONTENT_APP = "content/raw-blake3-256." + "a".repeat(64);
    private static final String SIMPLE_APP = "id.launchpad_app-1";
    private static final String PUBLISHER = "pub.developing-today_1";
    private static final byte[] WASM_HEADER = {0, 97, 115, 109, 1, 0, 0, 0, 1, 4, 1, 96};
    private static final String BUILD = OfflineBundleDiff.sha256Hex(WASM_HEADER);
    private static final String NONCE_1 = "1".repeat(64);
    private static final String NONCE_2 = "2".repeat(64);

    private static final class StubOwner implements PermissionAdmission.Owner {
        boolean live = true;
        boolean returnNullUnsubscribe = false;
        int subscriptions = 0;
        int unsubscribed = 0;
        int opened = 0;
        int dismissed = 0;
        Runnable lastCancel;
        PermissionAdmission.Request expected;

        PermissionAdmission.Request request(String app, String nonce) {
            expected = new PermissionAdmission.Request(app, PUBLISHER, BUILD, SLUG, nonce, this);
            return expected;
        }

        @Override
        public boolean current(PermissionAdmission.Request request) {
            return live && request == expected;
        }

        @Override
        public Runnable onWithdrawal(PermissionAdmission.Request request, Runnable cancel) {
            assertSame(expected, request);
            this.lastCancel = cancel;
            subscriptions++;
            if (returnNullUnsubscribe) {
                return null;
            }
            return () -> unsubscribed++;
        }

        Runnable open(PermissionAdmission.Session session) {
            assertTrue(session.current());
            opened++;
            return () -> dismissed++;
        }
    }

    private static void drainFully(InputStream stream, boolean singleByte) throws IOException {
        try (InputStream in = stream) {
            if (singleByte) {
                while (in.read() >= 0) {
                    // consume until EOF
                }
            } else {
                byte[] buf = new byte[4];
                while (in.read(buf, 0, buf.length) >= 0) {
                    // consume until EOF
                }
            }
        }
    }

    @Test
    public void requestValidatesIdentityFieldsAndDerivesProtocol() {
        StubOwner owner = new StubOwner();
        PermissionAdmission.Request contentReq =
                new PermissionAdmission.Request(CONTENT_APP, PUBLISHER, BUILD, SLUG, NONCE_1, owner);
        assertEquals(PermissionSheet.PROTOCOL + "/" + NONCE_1, contentReq.protocol());

        PermissionAdmission.Request simpleReq =
                new PermissionAdmission.Request(SIMPLE_APP, PUBLISHER, BUILD, SLUG, NONCE_2, owner);
        assertEquals(PermissionSheet.PROTOCOL + "/" + NONCE_2, simpleReq.protocol());

        assertThrows(IllegalArgumentException.class, () ->
                new PermissionAdmission.Request(null, PUBLISHER, BUILD, SLUG, NONCE_1, owner));
        assertThrows(IllegalArgumentException.class, () ->
                new PermissionAdmission.Request("bad/app", PUBLISHER, BUILD, SLUG, NONCE_1, owner));
        assertThrows(IllegalArgumentException.class, () ->
                new PermissionAdmission.Request(CONTENT_APP, "", BUILD, SLUG, NONCE_1, owner));
        assertThrows(IllegalArgumentException.class, () ->
                new PermissionAdmission.Request(CONTENT_APP, PUBLISHER, "not-a-digest", SLUG, NONCE_1, owner));
        assertThrows(IllegalArgumentException.class, () ->
                new PermissionAdmission.Request(CONTENT_APP, PUBLISHER, BUILD, "../escape", NONCE_1, owner));
        assertThrows(IllegalArgumentException.class, () ->
                new PermissionAdmission.Request(CONTENT_APP, PUBLISHER, BUILD, SLUG, "A".repeat(64), owner));
        assertThrows(IllegalArgumentException.class, () ->
                new PermissionAdmission.Request(CONTENT_APP, PUBLISHER, BUILD, SLUG, "a".repeat(63), owner));
        assertThrows(IllegalArgumentException.class, () ->
                new PermissionAdmission.Request(CONTENT_APP, PUBLISHER, BUILD, SLUG, NONCE_1, null));
    }

    @Test
    public void admitRequiresCompletedMinimumLengthModuleStream() throws Exception {
        PermissionAdmission admission = new PermissionAdmission(Runnable::run);
        StubOwner owner = new StubOwner();
        admission.navigate(PAGE);

        // No module stream read yet.
        assertThrows(IllegalStateException.class, () ->
                admission.admit(owner.request(CONTENT_APP, NONCE_1), () -> PAGE, owner::open));

        // Too-short stream (< 8 bytes) never records a digest.
        admission.navigate(PAGE);
        byte[] tooShort = {0, 97, 115, 109, 1, 0, 0};
        drainFully(admission.module(OfflineAssets.modulePath(SLUG), new ByteArrayInputStream(tooShort)), false);
        assertThrows(IllegalStateException.class, () ->
                admission.admit(owner.request(CONTENT_APP, NONCE_1), () -> PAGE, owner::open));

        // Closing before EOF leaves digest unset.
        admission.navigate(PAGE);
        try (InputStream partial = admission.module(
                OfflineAssets.modulePath(SLUG), new ByteArrayInputStream(WASM_HEADER))) {
            assertEquals(0, partial.read());
        }
        assertThrows(IllegalStateException.class, () ->
                admission.admit(owner.request(CONTENT_APP, NONCE_1), () -> PAGE, owner::open));
    }

    @Test
    public void admitSucceedsAfterSingleByteAndChunkedModuleReads() throws Exception {
        for (boolean singleByte : new boolean[]{true, false}) {
            PermissionAdmission admission = new PermissionAdmission(Runnable::run);
            StubOwner owner = new StubOwner();
            admission.navigate(PAGE);
            drainFully(
                    admission.module(OfflineAssets.modulePath(SLUG), new ByteArrayInputStream(WASM_HEADER)),
                    singleByte);

            PermissionAdmission.Session session =
                    admission.admit(owner.request(CONTENT_APP, NONCE_1), () -> PAGE, owner::open);
            assertTrue(session.current());
            assertEquals(1, owner.subscriptions);
            assertEquals(1, owner.opened);
            assertEquals(0, owner.dismissed);
            assertEquals(0, owner.unsubscribed);

            session.close();
            assertFalse(session.current());
            assertEquals(1, owner.dismissed);
            assertEquals(1, owner.unsubscribed);
        }
    }

    @Test
    public void secondModuleLoadMarksPageAmbiguousAndDetachesSession() throws Exception {
        PermissionAdmission admission = new PermissionAdmission(Runnable::run);
        StubOwner owner = new StubOwner();
        admission.navigate(PAGE);
        drainFully(
                admission.module(OfflineAssets.modulePath(SLUG), new ByteArrayInputStream(WASM_HEADER)),
                false);

        PermissionAdmission.Session session =
                admission.admit(owner.request(CONTENT_APP, NONCE_1), () -> PAGE, owner::open);
        assertTrue(session.current());

        // A second module fetch on the same page marks the page ambiguous and detaches.
        drainFully(
                admission.module(OfflineAssets.modulePath(SLUG), new ByteArrayInputStream(WASM_HEADER)),
                false);
        assertFalse(session.current());
        assertEquals(1, owner.dismissed);
        assertEquals(1, owner.unsubscribed);

        // New admissions on the ambiguous page are refused even with a fresh nonce.
        assertThrows(IllegalStateException.class, () ->
                admission.admit(owner.request(CONTENT_APP, NONCE_2), () -> PAGE, owner::open));
    }

    @Test
    public void nonceIsSingleUseWhileFreshNonceReplacesPriorSession() throws Exception {
        PermissionAdmission admission = new PermissionAdmission(Runnable::run);
        StubOwner owner = new StubOwner();
        admission.navigate(PAGE);
        drainFully(
                admission.module(OfflineAssets.modulePath(SLUG), new ByteArrayInputStream(WASM_HEADER)),
                false);

        PermissionAdmission.Session first =
                admission.admit(owner.request(CONTENT_APP, NONCE_1), () -> PAGE, owner::open);
        assertTrue(first.current());

        // Reusing NONCE_1 is rejected.
        assertThrows(IllegalStateException.class, () ->
                admission.admit(owner.request(CONTENT_APP, NONCE_1), () -> PAGE, owner::open));

        // A fresh nonce replaces the first session and closes it cleanly.
        PermissionAdmission.Session second =
                admission.admit(owner.request(CONTENT_APP, NONCE_2), () -> PAGE, owner::open);
        assertFalse(first.current());
        assertTrue(second.current());
        assertEquals(1, owner.dismissed);
        assertEquals(1, owner.unsubscribed);

        second.close();
        assertEquals(2, owner.dismissed);
        assertEquals(2, owner.unsubscribed);
    }

    @Test
    public void ownerWithdrawalCancelsSessionAndIsIdempotent() throws Exception {
        PermissionAdmission admission = new PermissionAdmission(Runnable::run);
        StubOwner owner = new StubOwner();
        admission.navigate(PAGE);
        drainFully(
                admission.module(OfflineAssets.modulePath(SLUG), new ByteArrayInputStream(WASM_HEADER)),
                false);

        PermissionAdmission.Session session =
                admission.admit(owner.request(CONTENT_APP, NONCE_1), () -> PAGE, owner::open);
        assertNotNull(owner.lastCancel);

        owner.lastCancel.run();
        owner.lastCancel.run();
        session.close();

        assertFalse(session.current());
        assertEquals(1, owner.dismissed);
        assertEquals(1, owner.unsubscribed);
    }

    @Test
    public void pageDriftOrNavigationInvalidatesActiveSession() throws Exception {
        PermissionAdmission admission = new PermissionAdmission(Runnable::run);
        StubOwner owner = new StubOwner();
        AtomicReference<String> currentUrl = new AtomicReference<>(PAGE);
        admission.navigate(PAGE);
        drainFully(
                admission.module(OfflineAssets.modulePath(SLUG), new ByteArrayInputStream(WASM_HEADER)),
                false);

        PermissionAdmission.Session session =
                admission.admit(owner.request(CONTENT_APP, NONCE_1), currentUrl::get, owner::open);
        assertTrue(session.current());

        // Simulated URL drift invalidates session on next current() check.
        currentUrl.set(OfflineAssets.page("other"));
        assertFalse(session.current());
        assertEquals(1, owner.dismissed);
        assertEquals(1, owner.unsubscribed);

        // Fresh load followed by navigate(null) also detaches immediately.
        currentUrl.set(PAGE);
        admission.navigate(PAGE);
        drainFully(
                admission.module(OfflineAssets.modulePath(SLUG), new ByteArrayInputStream(WASM_HEADER)),
                false);
        PermissionAdmission.Session second =
                admission.admit(owner.request(CONTENT_APP, NONCE_2), currentUrl::get, owner::open);
        assertTrue(second.current());

        admission.navigate(null);
        assertFalse(second.current());
        assertEquals(2, owner.dismissed);
        assertEquals(2, owner.unsubscribed);
    }

    @Test
    public void nullOrThrowingOpenRollsBackSubscriptionCleanly() throws Exception {
        PermissionAdmission admission = new PermissionAdmission(Runnable::run);
        StubOwner owner = new StubOwner();
        admission.navigate(PAGE);
        drainFully(
                admission.module(OfflineAssets.modulePath(SLUG), new ByteArrayInputStream(WASM_HEADER)),
                false);

        AtomicInteger rollbackCount = new AtomicInteger();
        AtomicBoolean openCalled = new AtomicBoolean();
        assertThrows(IllegalStateException.class, () ->
                admission.admit(owner.request(CONTENT_APP, NONCE_1), () -> PAGE, session -> {
                    openCalled.set(true);
                    return null;
                }));
        assertTrue(openCalled.get());
        assertEquals(1, owner.subscriptions);
        assertEquals(1, owner.unsubscribed);

        owner.returnNullUnsubscribe = true;
        assertThrows(IllegalStateException.class, () ->
                admission.admit(owner.request(CONTENT_APP, NONCE_2), () -> PAGE, session -> {
                    rollbackCount.incrementAndGet();
                    return () -> {};
                }));
        assertEquals(0, rollbackCount.get());
    }
}
