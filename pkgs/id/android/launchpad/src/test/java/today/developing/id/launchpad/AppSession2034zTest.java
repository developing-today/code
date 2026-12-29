package today.developing.id.launchpad;

import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.*;

public class AppSession2034zTest {
    @Test public void sentinelStatesHaveDistinctPredicatesAndSignOutFlags() {
        assertTrue(AppSession.GUEST.isSettled());
        assertTrue(AppSession.GUEST.isGuest());
        assertFalse(AppSession.GUEST.isChecking());
        assertFalse(AppSession.GUEST.isUnverified());
        assertFalse(AppSession.GUEST.isRevoked());
        assertFalse(AppSession.GUEST.signedIn);
        assertTrue(AppSession.GUEST.confirmedSignedOut);

        assertFalse(AppSession.CHECKING.isSettled());
        assertTrue(AppSession.CHECKING.isChecking());
        assertFalse(AppSession.CHECKING.isGuest());
        assertFalse(AppSession.CHECKING.confirmedSignedOut);

        assertTrue(AppSession.UNVERIFIED.isSettled());
        assertTrue(AppSession.UNVERIFIED.isUnverified());
        assertFalse(AppSession.UNVERIFIED.confirmedSignedOut);

        assertTrue(AppSession.REVOKED.isSettled());
        assertTrue(AppSession.REVOKED.isRevoked());
        assertTrue(AppSession.REVOKED.confirmedSignedOut);
    }

    @Test public void userIdTokenTailAndCookieValidation() {
        String id = "u-" + "a".repeat(56) + "01234567";
        String token = "f".repeat(64);

        assertTrue(AppSession.isValidUserId(id));
        assertFalse(AppSession.isValidUserId(null));
        assertFalse(AppSession.isValidUserId("u-" + "A".repeat(64)));
        assertFalse(AppSession.isValidUserId("u-" + "a".repeat(63)));
        assertEquals("01234567", AppSession.accountTail(id));
        assertNull(AppSession.accountTail("invalid"));

        assertTrue(AppSession.isValidSessionToken(token));
        assertFalse(AppSession.isValidSessionToken(null));
        assertFalse(AppSession.isValidSessionToken("f".repeat(63)));
        assertFalse(AppSession.isValidSessionToken("g".repeat(64)));
        assertEquals(AppSession.SESSION_COOKIE_NAME + "=" + token, AppSession.cookieHeader(token));
        assertNull(AppSession.cookieHeader("not-a-token"));
    }

    @Test public void fromJsonRejectsEmptyOversizedAndMalformedPayloads() {
        assertSame(AppSession.UNVERIFIED, AppSession.fromJson(null));
        assertSame(AppSession.UNVERIFIED, AppSession.fromJson(""));
        assertSame(AppSession.UNVERIFIED, AppSession.fromJson("{bad json"));
        assertSame(AppSession.UNVERIFIED, AppSession.fromJson(" ".repeat(AppSession.MAX_RESPONSE_BYTES + 1)));
        assertSame(AppSession.GUEST, AppSession.fromJson("{\"id\":null}"));
        assertSame(AppSession.UNVERIFIED, AppSession.from(null));
    }

    @Test public void fromProfileSanitizesNameSymbolAndEqualityContract() throws Exception {
        String id = "u-" + "b".repeat(56) + "deadbeef";
        JSONObject valid = new JSONObject()
                .put("id", id)
                .put("name", "  Ada_Lovelace  ")
                .put("symbol", "🦉")
                .put("svg", "<svg/>")
                .put("rgb", "#112233");
        AppSession signed = AppSession.from(valid);
        assertTrue(signed.signedIn);
        assertFalse(signed.confirmedSignedOut);
        assertTrue(signed.isSettled());
        assertFalse(signed.isGuest());
        assertEquals("🦉 Ada_Lovelace", signed.label);
        assertEquals("Signed in to this app as Ada_Lovelace.", signed.description);
        assertEquals("<svg/>", signed.svg);
        assertEquals("#112233", signed.rgb);
        assertEquals("AppSession{signedIn=true}", signed.toString());

        AppSession copy = AppSession.from(valid);
        assertEquals(signed, copy);
        assertEquals(signed.hashCode(), copy.hashCode());

        // Name matching full id, tail, or invalid characters falls back to "Player", and unknown symbols are dropped.
        AppSession fallbackTail = AppSession.from(new JSONObject()
                .put("id", id)
                .put("name", "deadbeef")
                .put("symbol", "🚀"));
        assertEquals("Player", fallbackTail.label);
        assertEquals("Signed in to this app as Player.", fallbackTail.description);

        AppSession fallbackId = AppSession.from(new JSONObject()
                .put("id", id)
                .put("name", id));
        assertEquals("Player", fallbackId.label);

        AppSession fallbackChars = AppSession.from(new JSONObject()
                .put("id", id)
                .put("name", "<script>"));
        assertEquals("Player", fallbackChars.label);
    }
}
