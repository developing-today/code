package today.developing.id.launchpad;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;
import org.junit.Test;
import static org.junit.Assert.*;

/**
 * Edge-case and contract tests for PermissionAdmission reader handoff,
 * response hashing, single-use nonce enforcement, and session lifecycle.
 */
public class PermissionAdmission1237zTest {
    private static final String SLUG = "checklist";
    private static final String OTHER_SLUG = "notebook";
    private static final String PAGE = OfflineAssets.page(SLUG);
    private static final String APP_SLUG = "id.checklist_v1-alpha";
    private static final String APP_CONTENT_HASH = "content/raw-blake3-256." + "a".repeat(64);
    private static final String PUBLISHER = "pub.dev-01_test";
    private static final byte[] VALID_WASM = {0, 97, 115, 109, 1, 0, 0, 0, 42};
    private static final String VALID_BUILD = OfflineBundleDiff.sha256Hex(VALID_WASM);
    private static final String NONCE_1 = "1".repeat(64);
    private static final String NONCE_2 = "2".repeat(64);
    private static final String NONCE_3 = "3".repeat(64);

    private static final class FakeOwner implements PermissionAdmission.Owner {
        boolean live = true;
        boolean returnNullUnsubscribe = false;
        boolean cancelDuringSubscribe = false;
        int subscriptions = 0;
        int unsubscriptions = 0;
        Runnable lastCancel;
        PermissionAdmission.Request bound;

        PermissionAdmission.Request makeRequest(String app, String slug, String build, String nonce) {
            bound = new PermissionAdmission.Request(app, PUBLISHER, build, slug, nonce, this);
            return bound;
        }

        @Override
        public boolean current(PermissionAdmission.Request request) {
            return live && request == bound;
        }

        @Override
        public Runnable onWithdrawal(PermissionAdmission.Request request, Runnable cancel) {
            subscriptions++;
            lastCancel = cancel;
            if (cancelDuringSubscribe) {
                cancel.run();
            }
            if (returnNullUnsubscribe) {
                return null;
            }
            return () -> unsubscriptions++;
        }
    }

    private static void drainByteByByte(InputStream stream) throws IOException {
        try (InputStream in = stream) {
            while (in.read() >= 0) {
                // consume full response
            }
        }
    }

    private static void drainBuffered(InputStream stream, int chunkSize) throws IOException {
        byte[] buf = new byte[chunkSize];
        try (InputStream in = stream) {
            while (in.read(buf, 0, buf.length) >= 0) {
                // consume full response
            }
        }
    }

    @Test
    public void requestAcceptsSlugAndContentHashAndFormatsProtocol() {
        FakeOwner owner = new FakeOwner();
        PermissionAdmission.Request slugReq =
                new PermissionAdmission.Request(APP_SLUG, PUBLISHER, VALID_BUILD, SLUG, NONCE_1, owner);
        assertEquals(PermissionSheet.PROTOCOL + "/" + NONCE_1, slugReq.protocol());

        PermissionAdmission.Request hashReq =
                new PermissionAdmission.Request(APP_CONTENT_HASH, PUBLISHER, VALID_BUILD, SLUG, NONCE_2, owner);
        assertEquals(PermissionSheet.PROTOCOL + "/" + NONCE_2, hashReq.protocol());
    }

    @Test
    public void requestRejectsMalformedFieldsAndNullOwner() {
        FakeOwner owner = new FakeOwner();
        assertThrows(IllegalArgumentException.class, () ->
                new PermissionAdmission.Request(null, PUBLISHER, VALID_BUILD, SLUG, NONCE_1, owner));
        assertThrows(IllegalArgumentException.class, () ->
                new PermissionAdmission.Request("bad/app", PUBLISHER, VALID_BUILD, SLUG, NONCE_1, owner));
        assertThrows(IllegalArgumentException.class, () ->
                new PermissionAdmission.Request("a".repeat(129), PUBLISHER, VALID_BUILD, SLUG, NONCE_1, owner));
        assertThrows(IllegalArgumentException.class, () ->
                new PermissionAdmission.Request("content/raw-blake3-256." + "A".repeat(64), PUBLISHER, VALID_BUILD, SLUG, NONCE_1, owner));
        assertThrows(IllegalArgumentException.class, () ->
                new PermissionAdmission.Request(APP_SLUG, "", VALID_BUILD, SLUG, NONCE_1, owner));
        assertThrows(IllegalArgumentException.class, () ->
                new PermissionAdmission.Request(APP_SLUG, PUBLISHER, "not-a-digest", SLUG, NONCE_1, owner));
        assertThrows(IllegalArgumentException.class, () ->
                new PermissionAdmission.Request(APP_SLUG, PUBLISHER, VALID_BUILD, "../escape", NONCE_1, owner));
        assertThrows(IllegalArgumentException.class, () ->
                new PermissionAdmission.Request(APP_SLUG, PUBLISHER, VALID_BUILD, SLUG, "f".repeat(63), owner));
        assertThrows(IllegalArgumentException.class, () ->
                new PermissionAdmission.Request(APP_SLUG, PUBLISHER, VALID_BUILD, SLUG, "F".repeat(64), owner));
        assertThrows(IllegalArgumentException.class, () ->
                new PermissionAdmission.Request(APP_SLUG, PUBLISHER, VALID_BUILD, SLUG, NONCE_1, null));
    }

    @Test
    public void moduleRejectsSubEightBytePayloadAndIncompleteClose() throws Exception {
        PermissionAdmission admission = new PermissionAdmission(Runnable::run);
        FakeOwner owner = new FakeOwner();

        // Fewer than 8 bytes never sets target digest.
        byte[] tooShort = {0, 97, 115, 109, 1, 0, 0};
        String shortDigest = OfflineBundleDiff.sha256Hex(tooShort);
        admission.navigate(PAGE);
        drainByteByByte(admission.module(OfflineAssets.modulePath(SLUG), new ByteArrayInputStream(tooShort)));
        PermissionAdmission.Request shortReq = owner.makeRequest(APP_SLUG, SLUG, shortDigest, NONCE_1);
        assertThrows(IllegalStateException.class, () ->
                admission.admit(shortReq, () -> PAGE, s -> () -> {}));

        // Closing the stream before EOF aborts digest completion.
        admission.navigate(PAGE);
        InputStream partial = admission.module(OfflineAssets.modulePath(SLUG), new ByteArrayInputStream(VALID_WASM));
        assertTrue(partial.read() >= 0);
        partial.close();
        PermissionAdmission.Request partialReq = owner.makeRequest(APP_SLUG, SLUG, VALID_BUILD, NONCE_2);
        assertThrows(IllegalStateException.class, () ->
                admission.admit(partialReq, () -> PAGE, s -> () -> {}));
    }

    @Test
    public void singleByteReadAndBufferedReadProduceAdmissibleDigestAndEnforceSingleUseNonce() throws Exception {
        PermissionAdmission admission = new PermissionAdmission(Runnable::run);
        FakeOwner owner = new FakeOwner();
        AtomicInteger dismissed = new AtomicInteger();

        admission.navigate(PAGE);
        drainByteByByte(admission.module(OfflineAssets.modulePath(SLUG), new ByteArrayInputStream(VALID_WASM)));

        PermissionAdmission.Request req1 = owner.makeRequest(APP_SLUG, SLUG, VALID_BUILD, NONCE_1);
        PermissionAdmission.Session s1 = admission.admit(req1, () -> PAGE, s -> dismissed::incrementAndGet);
        assertTrue(s1.current());

        // Reusing the exact same nonce must be rejected even after closing.
        s1.close();
        assertFalse(s1.current());
        assertEquals(1, dismissed.get());
        assertEquals(1, owner.unsubscriptions);

        PermissionAdmission.Request replay = owner.makeRequest(APP_SLUG, SLUG, VALID_BUILD, NONCE_1);
        assertThrows(IllegalStateException.class, () ->
                admission.admit(replay, () -> PAGE, s -> () -> {}));

        // Buffered read on a fresh navigation admits a new nonce.
        admission.navigate(PAGE);
        drainBuffered(admission.module(OfflineAssets.modulePath(SLUG), new ByteArrayInputStream(VALID_WASM)), 3);
        PermissionAdmission.Request req2 = owner.makeRequest(APP_CONTENT_HASH, SLUG, VALID_BUILD, NONCE_2);
        PermissionAdmission.Session s2 = admission.admit(req2, () -> PAGE, s -> dismissed::incrementAndGet);
        assertTrue(s2.current());
        s2.close();
        assertEquals(2, dismissed.get());
    }

    @Test
    public void secondModuleLoadOrWrongSlugMarksPageAmbiguousAndDetachesActiveSession() throws Exception {
        PermissionAdmission admission = new PermissionAdmission(Runnable::run);
        FakeOwner owner = new FakeOwner();
        AtomicInteger dismissed = new AtomicInteger();

        admission.navigate(PAGE);
        drainBuffered(admission.module(OfflineAssets.modulePath(SLUG), new ByteArrayInputStream(VALID_WASM)), 4);
        PermissionAdmission.Request req1 = owner.makeRequest(APP_SLUG, SLUG, VALID_BUILD, NONCE_1);
        PermissionAdmission.Session active = admission.admit(req1, () -> PAGE, s -> dismissed::incrementAndGet);
        assertTrue(active.current());

        // A second module fetch on the same page marks the page ambiguous and detaches.
        drainBuffered(admission.module(OfflineAssets.modulePath(SLUG), new ByteArrayInputStream(VALID_WASM)), 4);
        assertFalse(active.current());
        assertEquals(1, dismissed.get());
        assertEquals(1, owner.unsubscriptions);

        // Subsequent admissions on that ambiguous page are refused.
        PermissionAdmission.Request req2 = owner.makeRequest(APP_SLUG, SLUG, VALID_BUILD, NONCE_2);
        assertThrows(IllegalStateException.class, () ->
                admission.admit(req2, () -> PAGE, s -> () -> {}));

        // Loading a different slug's module on SLUG's page also marks the page ambiguous.
        admission.navigate(PAGE);
        drainBuffered(admission.module(OfflineAssets.modulePath(OTHER_SLUG), new ByteArrayInputStream(VALID_WASM)), 4);
        PermissionAdmission.Request req3 = owner.makeRequest(APP_SLUG, SLUG, VALID_BUILD, NONCE_3);
        assertThrows(IllegalStateException.class, () ->
                admission.admit(req3, () -> PAGE, s -> () -> {}));
    }

    @Test
    public void rollbackAndReleaseCleanUpEvenWhenDismissThrowsOrPageDrifts() throws Exception {
        PermissionAdmission admission = new PermissionAdmission(Runnable::run);
        FakeOwner owner = new FakeOwner();

        admission.navigate(PAGE);
        drainBuffered(admission.module(OfflineAssets.modulePath(SLUG), new ByteArrayInputStream(VALID_WASM)), 4);

        // Null unsubscribe rolls back cleanly.
        owner.returnNullUnsubscribe = true;
        PermissionAdmission.Request reqNullSub = owner.makeRequest(APP_SLUG, SLUG, VALID_BUILD, NONCE_1);
        assertThrows(IllegalStateException.class, () ->
                admission.admit(reqNullSub, () -> PAGE, s -> () -> {}));
        owner.returnNullUnsubscribe = false;

        // Null dismiss unsubscribes and rolls back cleanly.
        PermissionAdmission.Request reqNullDismiss = owner.makeRequest(APP_SLUG, SLUG, VALID_BUILD, NONCE_2);
        assertThrows(IllegalStateException.class, () ->
                admission.admit(reqNullDismiss, () -> PAGE, s -> null));
        assertEquals(1, owner.unsubscriptions);

        // When dismiss throws during close(), unsubscribe still runs in finally block,
        // and repeated close() is idempotent.
        AtomicBoolean pageMatches = new AtomicBoolean(true);
        List<String> events = new ArrayList<>();
        PermissionAdmission.Request reqLive = owner.makeRequest(APP_SLUG, SLUG, VALID_BUILD, NONCE_3);
        PermissionAdmission.Session session = admission.admit(
                reqLive,
                () -> pageMatches.get() ? PAGE : OfflineAssets.page(OTHER_SLUG),
                s -> () -> {
                    events.add("dismiss");
                    throw new IllegalStateException("dialog already gone");
                });
        assertTrue(session.current());

        // Current page drift triggers automatic close inside current().
        pageMatches.set(false);
        assertThrows(IllegalStateException.class, session::current);
        assertEquals(1, events.size());
        assertEquals(2, owner.unsubscriptions);

        // Subsequent close() is a no-op.
        session.close();
        assertEquals(1, events.size());
        assertEquals(2, owner.unsubscriptions);
    }
}
