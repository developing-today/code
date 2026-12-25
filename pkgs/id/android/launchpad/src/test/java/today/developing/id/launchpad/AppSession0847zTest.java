package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotEquals;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import org.json.JSONObject;
import org.junit.Test;

public final class AppSession0847zTest {

    private static final String HEX64 =
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    private static final String ALT_HEX64 =
            "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
    private static final String VALID_USER_ID = "u-" + HEX64;

    @Test
    public void singletonStatesExposeExpectedPredicates() {
        assertTrue(AppSession.GUEST.isGuest());
        assertTrue(AppSession.GUEST.isSettled());
        assertFalse(AppSession.GUEST.signedIn);
        assertTrue(AppSession.GUEST.confirmedSignedOut);

        assertTrue(AppSession.CHECKING.isChecking());
        assertFalse(AppSession.CHECKING.isSettled());
        assertFalse(AppSession.CHECKING.confirmedSignedOut);

        assertTrue(AppSession.UNVERIFIED.isUnverified());
        assertFalse(AppSession.UNVERIFIED.isSettled());

        assertTrue(AppSession.REVOKED.isRevoked());
        assertTrue(AppSession.REVOKED.isSettled());
        assertTrue(AppSession.REVOKED.confirmedSignedOut);
    }

    @Test
    public void validatesUserIdsAndSessionTokensStrictly() {
        assertTrue(AppSession.isValidUserId(VALID_USER_ID));
        assertFalse(AppSession.isValidUserId(null));
        assertFalse(AppSession.isValidUserId(""));
        assertFalse(AppSession.isValidUserId("u-" + HEX64.toUpperCase()));
        assertFalse(AppSession.isValidUserId("u-" + HEX64.substring(1)));
        assertFalse(AppSession.isValidUserId(HEX64));

        assertTrue(AppSession.isValidSessionToken(HEX64));
        assertFalse(AppSession.isValidSessionToken(null));
        assertFalse(AppSession.isValidSessionToken(HEX64.toUpperCase()));
        assertFalse(AppSession.isValidSessionToken(HEX64 + "0"));
    }

    @Test
    public void accountTailAndCookieHeaderHandleValidAndInvalidInputs() {
        assertEquals("89abcdef", AppSession.accountTail(VALID_USER_ID));
        assertEquals(AppSession.ACCOUNT_TAIL_LENGTH, AppSession.accountTail(VALID_USER_ID).length());
        assertNull(AppSession.accountTail("invalid-user"));

        assertEquals(AppSession.SESSION_COOKIE_NAME + "=" + HEX64, AppSession.cookieHeader(HEX64));
        assertNull(AppSession.cookieHeader("bad-token"));
        assertNull(AppSession.cookieHeader(null));
    }

    @Test
    public void fromProfileNormalizesSymbolAndFallbackName() throws Exception {
        JSONObject guestJson = new JSONObject();
        guestJson.put("id", JSONObject.NULL);
        assertEquals(AppSession.GUEST, AppSession.from(guestJson));

        JSONObject allowedSymbol = new JSONObject();
        allowedSymbol.put("id", VALID_USER_ID);
        allowedSymbol.put("name", "Drew");
        allowedSymbol.put("symbol", "🦊");
        AppSession session = AppSession.from(allowedSymbol);
        assertTrue(session.signedIn);
        assertTrue(session.isSettled());
        assertEquals(VALID_USER_ID, session.userId());
        assertEquals("🦊 Drew", session.label);

        JSONObject disallowedSymbol = new JSONObject();
        disallowedSymbol.put("id", VALID_USER_ID);
        disallowedSymbol.put("name", "   ");
        disallowedSymbol.put("symbol", "🚀");
        AppSession fallback = AppSession.from(disallowedSymbol);
        assertTrue(fallback.signedIn);
        assertEquals("Player", fallback.label);
    }

    @Test
    public void fromJsonHandlesValidGuestAndMalformedStrings() {
        assertEquals(AppSession.UNVERIFIED, AppSession.fromJson(null));
        assertEquals(AppSession.UNVERIFIED, AppSession.fromJson(""));
        assertEquals(AppSession.UNVERIFIED, AppSession.fromJson("{not-json"));
        assertEquals(AppSession.GUEST, AppSession.fromJson("{\"id\":null}"));

        AppSession parsed = AppSession.fromJson("{\"id\":\"" + VALID_USER_ID + "\",\"name\":\"Ada\"}");
        assertTrue(parsed.signedIn);
        assertEquals("Ada", parsed.label);
    }

    @Test
    public void extractSessionTokenFromCookieHeaderFailsClosedOnConflicts() {
        String single = "theme=dark; __Host-launchpad=" + HEX64 + "; lang=en";
        assertEquals(HEX64, AppSession.extractSessionTokenFromCookieHeader(single));

        String identicalDup = "__Host-launchpad=" + HEX64 + "; __Host-launchpad=" + HEX64;
        assertEquals(HEX64, AppSession.extractSessionTokenFromCookieHeader(identicalDup));

        String conflictingDup = "__Host-launchpad=" + HEX64 + "; __Host-launchpad=" + ALT_HEX64;
        assertNull(AppSession.extractSessionTokenFromCookieHeader(conflictingDup));

        String invalidValue = "__Host-launchpad=not-hex";
        assertNull(AppSession.extractSessionTokenFromCookieHeader(invalidValue));
        assertNull(AppSession.extractSessionTokenFromCookieHeader(null));
    }

    @Test
    public void profileEndpointUrlAndSignedInForUserIdWorkAsExpected() {
        assertEquals(
                "https://developing.today" + AppSession.PROFILE_PATH,
                AppSession.profileEndpointUrl("https://developing.today/"));
        assertEquals(
                "https://developing.today" + AppSession.PROFILE_PATH,
                AppSession.profileEndpointUrl("  https://developing.today  "));
        assertNull(AppSession.profileEndpointUrl(""));
        assertNull(AppSession.profileEndpointUrl(null));

        AppSession synthetic = AppSession.signedInForUserId(VALID_USER_ID);
        assertTrue(synthetic.signedIn);
        assertEquals(VALID_USER_ID, synthetic.userId());
        assertEquals("#89abcdef", synthetic.accountTag());
        assertNotEquals(AppSession.GUEST, synthetic);
        assertEquals(AppSession.UNVERIFIED, AppSession.signedInForUserId("bad-id"));
    }
}
