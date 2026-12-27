package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import org.json.JSONObject;
import org.junit.Test;

public final class AppSession0120zTest {
    private static final String HEX64_A =
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    private static final String HEX64_B =
            "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
    private static final String VALID_UID = "u-" + HEX64_A;

    @Test
    public void sentinelStatePredicatesAndUserIdValidation() {
        assertTrue(AppSession.GUEST.isSettled());
        assertTrue(AppSession.GUEST.isGuest());
        assertTrue(AppSession.GUEST.confirmedSignedOut);
        assertNull(AppSession.GUEST.userId());

        assertFalse(AppSession.CHECKING.isSettled());
        assertTrue(AppSession.CHECKING.isChecking());
        assertFalse(AppSession.CHECKING.confirmedSignedOut);

        assertTrue(AppSession.UNVERIFIED.isSettled());
        assertTrue(AppSession.UNVERIFIED.isUnverified());
        assertTrue(AppSession.REVOKED.isRevoked());
        assertTrue(AppSession.REVOKED.confirmedSignedOut);

        assertTrue(AppSession.isValidUserId(VALID_UID));
        assertFalse(AppSession.isValidUserId("u-" + HEX64_A.toUpperCase()));
        assertFalse(AppSession.isValidUserId("u-short"));
        assertEquals("89abcdef", AppSession.accountTail(VALID_UID));
        assertNull(AppSession.accountTail("invalid"));

        assertTrue(AppSession.isValidSessionToken(HEX64_A));
        assertFalse(AppSession.isValidSessionToken(null));
        assertEquals("__Host-launchpad=" + HEX64_A, AppSession.cookieHeader(HEX64_A));
        assertNull(AppSession.cookieHeader("not-hex"));
    }

    @Test
    public void cookieHeaderExtractionFailsClosedOnConflictsOrInvalidValues() {
        assertEquals(
                HEX64_A,
                AppSession.extractSessionTokenFromCookieHeader(
                        "theme=dark; __Host-launchpad=" + HEX64_A + "; locale=en"));
        // Duplicate identical token is accepted.
        assertEquals(
                HEX64_A,
                AppSession.extractSessionTokenFromCookieHeader(
                        "__Host-launchpad=" + HEX64_A + "; __Host-launchpad=" + HEX64_A));
        // Conflicting duplicate tokens fail closed.
        assertNull(
                AppSession.extractSessionTokenFromCookieHeader(
                        "__Host-launchpad=" + HEX64_A + "; __Host-launchpad=" + HEX64_B));
        // Malformed token fails closed.
        assertNull(AppSession.extractSessionTokenFromCookieHeader("__Host-launchpad=short"));
        assertNull(AppSession.extractSessionTokenFromCookieHeader(""));
        assertNull(AppSession.extractSessionTokenFromCookieHeader(null));
    }

    @Test
    public void fromJsonParsesProfileSanitizesNameAndHandlesNullOrMalformed() throws Exception {
        JSONObject valid = new JSONObject()
                .put("id", VALID_UID)
                .put("name", "Drew")
                .put("symbol", "\uD83E\uDD8A")
                .put("rgb", "#112233");
        AppSession session = AppSession.fromJson(valid.toString());
        assertTrue(session.signedIn);
        assertEquals(VALID_UID, session.userId());
        assertEquals("\uD83E\uDD8A Drew", session.label);
        assertEquals("Signed in to this app as Drew.", session.description);

        // Name equal to raw ID or account tail falls back to "Player".
        JSONObject tailName = new JSONObject().put("id", VALID_UID).put("name", "89abcdef");
        AppSession fallback = AppSession.from(tailName);
        assertTrue(fallback.signedIn);
        assertEquals("Player", fallback.label);

        // Null id maps to GUEST; invalid JSON or oversized payload maps to UNVERIFIED.
        assertTrue(AppSession.from(new JSONObject().put("id", JSONObject.NULL)).isGuest());
        assertTrue(AppSession.fromJson("{not-json").isUnverified());
        assertTrue(AppSession.fromJson("").isUnverified());
    }

    @Test
    public void profileEndpointUrlAndSignedInForUserId() {
        assertEquals(
                "https://id.developing.today/try/player/profile",
                AppSession.profileEndpointUrl("https://id.developing.today///"));
        assertNull(AppSession.profileEndpointUrl("http://id.developing.today"));
        assertNull(AppSession.profileEndpointUrl("https://"));
        assertNull(AppSession.profileEndpointUrl(null));

        AppSession signed = AppSession.signedInForUserId(VALID_UID);
        assertTrue(signed.signedIn);
        assertEquals(VALID_UID, signed.userId());
        assertEquals("#89abcdef", signed.accountTag());
        assertTrue(AppSession.signedInForUserId("bad").isUnverified());
    }
}
