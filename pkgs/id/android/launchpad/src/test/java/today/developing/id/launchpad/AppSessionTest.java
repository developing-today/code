package today.developing.id.launchpad;

import org.json.JSONObject;
import org.junit.Test;
import java.util.Locale;
import java.util.Random;

import static org.junit.Assert.*;

public class AppSessionTest {
    @Test public void onlyAnActivePostingIdentityCanReplaceSignIn() throws Exception {
        // Oracle: GET /try/player/profile returns a full u- ID or an explicit JSON null.
        // Saved-device metadata, missing fields and damaged responses are not a posting session.
        String id = "u-" + "c".repeat(64);
        assertSame(AppSession.GUEST, AppSession.from(new JSONObject().put("id", JSONObject.NULL)));
        assertSame(AppSession.UNVERIFIED, AppSession.from(new JSONObject().put("owner", id)));
        for (Object value : new Object[]{"", "null", id + "f", id.substring(1), id + "\n",
                "u-" + "A".repeat(64), "d-" + id.substring(2), false, 22, new JSONObject()}) {
            AppSession state = AppSession.from(new JSONObject().put("id", value));
            assertSame(AppSession.UNVERIFIED, state);
            assertFalse(state.signedIn);
        }
        assertFalse(AppSession.GUEST.signedIn);
        assertFalse(AppSession.CHECKING.signedIn);
    }

    @Test public void nicknameAndAvatarReplaceHexEvenForAccessibility() throws Exception {
        // Oracle: the last eight hex digits, including leading zeros, identify the active ID.
        Random random = new Random(714);
        for (int i = 0; i < 512; i++) {
            String tail = String.format(Locale.ROOT, "%08x", i == 0 ? 1 : random.nextInt());
            String id = "u-" + "f".repeat(56) + tail;
            AppSession active = AppSession.from(new JSONObject().put("id", id)
                    .put("alias", "Observer " + i).put("name", "Night Owl").put("symbol", "🦉"));
            assertTrue(active.signedIn);
            assertEquals("🦉 Night Owl", active.label);
            assertFalse(active.description.contains(tail));
            assertFalse(active.description.contains(id));
            assertFalse(active.description.contains("Observer"));
        }
    }

    @Test public void automaticFullScreenIsRestrictedToPlayerRoutes() {
        // Oracle: the same app argument on a graph, store or third-party URL cannot hide the bar.
        String path = "/try/player/?app=pacifism";
        assertTrue(HostedLinks.player(Catalog.ORIGIN + path));
        assertTrue(HostedLinks.player(Catalog.ORIGIN + path + "&seed=12"));
        for (String url : new String[]{null, Catalog.ORIGIN + "/try/player/", Catalog.STORE + "?app=pacifism",
                Catalog.ORIGIN + "/try/graph/?app=pacifism", "https://example.com" + path,
                Catalog.ORIGIN + path + "&app=chess", Catalog.ORIGIN + path + "%2F..",
                Catalog.STORE + "?android=" + "a".repeat(64)}) {
            assertFalse(url, HostedLinks.player(url));
        }
    }

    @Test public void nullAndMalformedSessionInputsFailClosedWithoutThrowing() {
        assertSame(AppSession.UNVERIFIED, AppSession.from(null));
        assertSame(AppSession.UNVERIFIED, AppSession.check(null));
        assertSame(AppSession.UNVERIFIED, AppSession.check(""));
        assertSame(AppSession.UNVERIFIED, AppSession.check("not-a-64-hex-token"));
        assertSame(AppSession.UNVERIFIED, AppSession.check("A".repeat(64)));
    }

    @Test public void valueEqualitySettledFlagAndBoundedJsonParsing() {
        String id = "u-" + "a".repeat(56) + "0123abcd";
        AppSession first = AppSession.fromJson("{\"id\":\"" + id + "\"}");
        AppSession second = AppSession.fromJson("{\"id\":\"" + id + "\",\"alias\":\"ignored\"}");
        assertEquals(first, second);
        assertEquals(first.hashCode(), second.hashCode());
        assertTrue(first.isSettled());
        assertTrue(AppSession.GUEST.isSettled());
        assertTrue(AppSession.UNVERIFIED.isSettled());
        assertFalse(AppSession.CHECKING.isSettled());

        assertSame(AppSession.GUEST, AppSession.fromJson("{\"id\":null}"));
        assertSame(AppSession.UNVERIFIED, AppSession.fromJson(null));
        assertSame(AppSession.UNVERIFIED, AppSession.fromJson(""));
        assertSame(AppSession.UNVERIFIED, AppSession.fromJson("{not-json"));
        assertSame(AppSession.UNVERIFIED, AppSession.fromJson(" ".repeat(AppSession.MAX_RESPONSE_BYTES + 1)));
    }

    @Test public void validationCookieHeaderAndStatePredicatesMatchOracle() {
        String validId = "u-" + "0".repeat(56) + "deadbeef";
        String validToken = "a".repeat(64);
        assertTrue(AppSession.isValidUserId(validId));
        assertFalse(AppSession.isValidUserId(null));
        assertFalse(AppSession.isValidUserId("u-" + "A".repeat(64)));
        assertFalse(AppSession.isValidUserId("d-" + "0".repeat(64)));
        assertEquals("deadbeef", AppSession.accountTail(validId));
        assertNull(AppSession.accountTail("invalid"));

        assertTrue(AppSession.isValidSessionToken(validToken));
        assertFalse(AppSession.isValidSessionToken(null));
        assertFalse(AppSession.isValidSessionToken("A".repeat(64)));
        assertEquals(AppSession.SESSION_COOKIE_NAME + "=" + validToken, AppSession.cookieHeader(validToken));
        assertNull(AppSession.cookieHeader("short"));

        assertTrue(AppSession.GUEST.isGuest());
        assertFalse(AppSession.GUEST.isChecking());
        assertFalse(AppSession.GUEST.isUnverified());
        assertTrue(AppSession.CHECKING.isChecking());
        assertFalse(AppSession.CHECKING.isGuest());
        assertTrue(AppSession.UNVERIFIED.isUnverified());
        assertFalse(AppSession.UNVERIFIED.isGuest());

        AppSession active = AppSession.fromJson("{\"id\":\"" + validId + "\"}");
        assertFalse(active.isGuest());
        assertFalse(active.isChecking());
        assertFalse(active.isUnverified());
        assertTrue(active.toString().contains("signedIn=true"));
        assertFalse(active.toString().contains("deadbeef"));
        assertFalse(active.toString().contains(validId));
    }
}
