package today.developing.id.launchpad;

import java.io.ByteArrayInputStream;
import java.io.InputStream;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

/** Oracle: a private control port can open exactly its verified binding once. */
public class PermissionReaderTest implements PermissionAdmission.Owner {
    private static final String SLUG = "clock";
    private static final String PAGE = OfflineAssets.page(SLUG);
    private static final byte[] MODULE = {0, 97, 115, 109, 1, 0, 0, 0};
    private static final String BUILD = OfflineBundleDiff.sha256Hex(MODULE);
    private static final String NONCE = "a".repeat(64);
    private final PermissionAdmission permissions = new PermissionAdmission(Runnable::run);
    private boolean live = true;
    private int attempts, dialogs, dismissed, released, unsubscribed;
    private Runnable withdraw;
    private PermissionAdmission.Session active;

    private void load() throws Exception {
        permissions.navigate(PAGE);
        try (InputStream stream = permissions.module(OfflineAssets.modulePath(SLUG),
                new ByteArrayInputStream(MODULE))) {
            assertArrayEquals(MODULE, stream.readAllBytes());
        }
    }

    private JSONObject ticket() throws Exception {
        return new JSONObject().put("app", "signed-app").put("publisher", "owner")
                .put("buildSha256", BUILD).put("slug", SLUG).put("nonce", NONCE);
    }

    @Override public boolean current(PermissionAdmission.Request request) {
        return live && request.owner == this;
    }

    @Override public Runnable onWithdrawal(PermissionAdmission.Request request, Runnable cancel) {
        withdraw = cancel;
        return () -> unsubscribed++;
    }

    private PermissionReader reader() {
        return new PermissionReader("signed-app", "owner", BUILD, SLUG, this, (request, close) -> {
            attempts++;
            return permissions.admit(request, () -> PAGE, session -> {
                active = session;
                dialogs++;
                return () -> {
                    dismissed++;
                    close.run();
                };
            });
        }, ignored -> released++);
    }

    @Test public void changingAnyTicketFieldCannotOpenOrRetry() throws Exception {
        load();
        int closed = 0;
        for (String field : new String[]{"app", "publisher", "buildSha256", "slug", "nonce", "extra"}) {
            for (Object value : new Object[]{false, JSONObject.NULL, 23, "incorrect"}) {
                PermissionReader reader = reader();
                reader.receive(ticket().put(field, value).toString());
                reader.receive(ticket().toString());
                assertEquals(++closed, released);
                assertEquals(0, attempts);
            }
        }
        for (String data : new String[]{null, "cancel", "", "{}", " ".repeat(1025)}) {
            PermissionReader reader = reader();
            reader.receive(data);
            reader.receive(ticket().toString());
            assertEquals(++closed, released);
            assertEquals(0, attempts);
        }
    }

    @Test public void ownerOrResponseMustBeLiveAtHandoff() throws Exception {
        reader().receive(ticket().toString());
        load();
        live = false;
        reader().receive(ticket().toString());
        assertEquals(2, attempts);
        assertEquals(2, released);
        assertEquals(0, dialogs);
    }

    @Test public void eachEndRetiresOnlyItsOwnSessionExactlyOnce() throws Exception {
        load();
        PermissionReader first = reader();
        first.receive(ticket().toString());
        Runnable stale = withdraw;
        assertTrue(active.current());
        assertEquals(PermissionSheet.PROTOCOL + "/" + NONCE, active.request.protocol());
        first.receive("cancel");
        assertFalse(active.current());
        assertEquals(1, dismissed);
        assertEquals(1, released);
        reader().receive(ticket().toString());
        assertEquals(1, dialogs);
        assertEquals(2, released);

        PermissionReader next = reader();
        next.receive(ticket().put("nonce", "b".repeat(64)).toString());
        stale.run();
        first.receive("cancel");
        first.close();
        assertTrue(active.current());
        withdraw.run();
        assertFalse(active.current());
        assertEquals(2, dismissed);
        assertEquals(2, unsubscribed);
        assertEquals(3, released);
    }

    @Test public void duplicatePacketsAndNavigationRetireThePort() throws Exception {
        load();
        PermissionReader first = reader();
        first.receive(ticket().toString());
        first.receive(ticket().toString());
        assertFalse(active.current());
        assertEquals(1, attempts);
        PermissionReader next = reader();
        next.receive(ticket().put("nonce", "c".repeat(64)).toString());
        permissions.navigate(PAGE);
        next.receive(ticket().put("nonce", "d".repeat(64)).toString());
        assertFalse(active.current());
        assertEquals(2, attempts);
        assertEquals(2, dismissed);
        assertEquals(2, released);
    }
}
