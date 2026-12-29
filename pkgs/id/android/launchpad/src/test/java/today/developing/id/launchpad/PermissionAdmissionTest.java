package today.developing.id.launchpad;

import java.io.ByteArrayInputStream;
import java.io.InputStream;
import java.util.ArrayDeque;
import java.util.Arrays;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

/** Oracle: only the owner of the exact response and live page may open one dialog. */
public class PermissionAdmissionTest {
    private static final String SLUG = "checklist";
    private static final String PAGE = OfflineAssets.page(SLUG);
    private static final String APP = "content/raw-blake3-256." + "e".repeat(64);
    private static final String PUBLISHER = "u-" + "f".repeat(64);
    private static final String PAIR = "a".repeat(64);
    private static final byte[] WASM = {0, 97, 115, 109, 1, 0, 0, 0};
    private static final String BUILD = OfflineBundleDiff.sha256Hex(WASM);

    private static class Owner implements PermissionAdmission.Owner {
        boolean live = true;
        int subscriptions, removed, opened, closed;
        Runnable cancel;
        PermissionAdmission.Request expected;

        PermissionAdmission.Request request(String nonce) {
            expected = new PermissionAdmission.Request(APP, PUBLISHER, BUILD, SLUG, nonce, this);
            return expected;
        }

        @Override public boolean current(PermissionAdmission.Request request) {
            return live && request == expected;
        }

        @Override public Runnable onWithdrawal(PermissionAdmission.Request request, Runnable cancel) {
            assertSame(expected, request);
            this.cancel = cancel;
            subscriptions++;
            return () -> removed++;
        }

        Runnable open(PermissionAdmission.Session session) {
            assertTrue(session.current());
            opened++;
            return () -> closed++;
        }
    }

    private final PermissionAdmission permissions = new PermissionAdmission(Runnable::run);
    private final Owner owner = new Owner();

    private InputStream module(byte[] bytes) {
        return permissions.module(OfflineAssets.modulePath(SLUG), new ByteArrayInputStream(bytes));
    }

    private void load() throws Exception {
        permissions.navigate(PAGE);
        try (InputStream content = module(WASM)) {
            assertEquals(0, content.read());
            assertArrayEquals(Arrays.copyOfRange(WASM, 1, WASM.length), content.readAllBytes());
        }
    }

    @Test public void actualModuleAndGraphIdentityAreBoundSeparately() throws Exception {
        load();
        assertEquals(0, owner.opened);
        PermissionAdmission.Session session = permissions.admit(owner.request(PAIR), () -> PAGE, owner::open);
        assertTrue(session.current());
        assertEquals("id.permissions/v1/" + PAIR, session.request.protocol());
        assertEquals(APP, session.request.app);
        assertEquals(SLUG, session.request.slug);
        JSONObject model = new JSONObject().put("id", "fb5bfac1-6ba1-4196-97fa-e4e85d7b605c")
                .put("app", APP).put("publisher", PUBLISHER).put("buildSha256", BUILD)
                .put("launch", new JSONArray()).put("later", new JSONArray()).put("allowStanding", false)
                .put("requests", new JSONArray().put(new JSONObject().put("key", "time.tick")
                        .put("maxUses", 2).put("expires", 60000).put("reason", "").put("context", "")
                        .put("warning", true)));
        PermissionAdmission.Request r = session.request;
        assertTrue(new PermissionSheet(model.toString(), r.app, r.publisher, r.build, 1).asks.get(0).warning);
        model.put("app", SLUG);
        assertThrows(JSONException.class, () -> new PermissionSheet(model.toString(), r.app, r.publisher, r.build, 1));
        session.close();
        assertEquals(1, owner.closed);
        assertEquals(1, owner.removed);
    }

    @Test public void rejectUnsafeIdentityAndReusedOrNoncanonicalPair() throws Exception {
        for (String bad : new String[]{"short", PAIR.toUpperCase(), PAIR + "/", PAIR + " "})
            assertThrows(IllegalArgumentException.class, () -> owner.request(bad));
        assertThrows(IllegalArgumentException.class,
                () -> new PermissionAdmission.Request("a/b", PUBLISHER, BUILD, SLUG, PAIR, owner));
        assertThrows(IllegalArgumentException.class,
                () -> new PermissionAdmission.Request(APP, "changed\\path", BUILD, SLUG, PAIR, owner));
        assertThrows(IllegalArgumentException.class,
                () -> new PermissionAdmission.Request(APP, PUBLISHER, BUILD, "../checklist", PAIR, owner));
        load();
        permissions.admit(owner.request(PAIR), () -> PAGE, owner::open);
        permissions.detach();
        assertThrows(IllegalStateException.class, () -> permissions.admit(owner.request(PAIR), () -> PAGE, owner::open));
        assertEquals(1, owner.opened);
        assertEquals(1, owner.closed);
    }

    @Test public void incompleteStaleChangedAndWrongPageResponsesCannotAdmit() throws Exception {
        PermissionAdmission.Request request = owner.request(PAIR);
        permissions.navigate(PAGE);
        InputStream old = module(WASM);
        old.read();
        assertThrows(IllegalStateException.class, () -> permissions.admit(request, () -> PAGE, owner::open));
        permissions.navigate(PAGE);
        old.readAllBytes();
        assertThrows(IllegalStateException.class, () -> permissions.admit(request, () -> PAGE, owner::open));
        module(Arrays.copyOf(WASM, 9)).readAllBytes();
        assertThrows(IllegalStateException.class, () -> permissions.admit(request, () -> PAGE, owner::open));
        load();
        for (String other : new String[]{PAGE + "&seed=1", PAGE + "#other", OfflineAssets.page("counter")})
            assertThrows(IllegalStateException.class, () -> permissions.admit(request, () -> other, owner::open));
        assertEquals(0, owner.subscriptions);
        assertEquals(0, owner.opened);
    }

    @Test public void exactCancellationAndLateOldCallbacksCannotDismissAReplacement() throws Exception {
        load();
        PermissionAdmission.Session first = permissions.admit(owner.request(PAIR), () -> PAGE, owner::open);
        Owner second = new Owner();
        PermissionAdmission.Session replacement = permissions.admit(second.request("b".repeat(64)), () -> PAGE, second::open);
        assertFalse(first.current());
        assertEquals(1, owner.closed);
        assertEquals(1, owner.removed);
        owner.cancel.run();
        first.close();
        assertTrue(replacement.current());
        assertEquals(0, second.closed);
        second.cancel.run();
        assertFalse(replacement.current());
        assertEquals(1, second.closed);
        assertEquals(1, second.removed);
    }

    @Test public void cancellationBeforeAndDuringTransferFailsClosed() throws Exception {
        load();
        Owner gone = new Owner() {
            @Override public Runnable onWithdrawal(PermissionAdmission.Request request, Runnable cancel) {
                Runnable remove = super.onWithdrawal(request, cancel);
                cancel.run();
                return remove;
            }
        };
        assertThrows(IllegalStateException.class,
                () -> permissions.admit(gone.request(PAIR), () -> PAGE, gone::open));
        assertEquals(0, gone.opened);
        assertEquals(1, gone.removed);
        assertThrows(IllegalStateException.class, () -> permissions.admit(owner.request("b".repeat(64)), () -> PAGE,
                session -> {
                    Runnable remove = owner.open(session);
                    owner.live = false;
                    return remove;
                }));
        assertEquals(1, owner.closed);
        assertEquals(1, owner.removed);
    }

    @Test public void replacementModuleAndNavigationRevokeWithoutASecondPrompt() throws Exception {
        load();
        PermissionAdmission.Session active = permissions.admit(owner.request(PAIR), () -> PAGE, owner::open);
        module(WASM).readAllBytes();
        assertFalse(active.current());
        assertEquals(1, owner.closed);
        load();
        PermissionAdmission.Session next = permissions.admit(owner.request("b".repeat(64)), () -> PAGE, owner::open);
        permissions.navigate(PAGE);
        assertFalse(next.current());
        assertEquals(2, owner.closed);
        assertEquals(2, owner.removed);
    }

    @Test public void losingTheBindingCannotBeUndoneByRestoringTheOwnerFlag() throws Exception {
        load();
        PermissionAdmission.Session session = permissions.admit(owner.request(PAIR), () -> PAGE, owner::open);
        owner.live = false;
        assertFalse(session.current());
        owner.live = true;
        assertFalse(session.current());
        assertEquals(1, owner.closed);
        assertEquals(1, owner.removed);
    }

    @Test public void offThreadWithdrawalInvalidatesBeforeUiCleanup() throws Exception {
        ArrayDeque<Runnable> ui = new ArrayDeque<>();
        PermissionAdmission host = new PermissionAdmission(ui::add);
        host.navigate(PAGE);
        host.module(OfflineAssets.modulePath(SLUG), new ByteArrayInputStream(WASM)).readAllBytes();
        PermissionAdmission.Session live = host.admit(owner.request(PAIR), () -> PAGE, owner::open);
        owner.cancel.run();
        assertFalse(live.current());
        assertEquals(0, owner.closed);
        ui.remove().run();
        assertEquals(1, owner.closed);
        assertEquals(1, owner.removed);
    }
}
