package today.developing.id.launchpad;

import org.json.JSONException;
import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.*;

public class GoogleExchange0544zTest {
    private static final String HEX_64_A = "a".repeat(64);
    private static final String HEX_64_B = "b".repeat(64);
    private static final String VALID_USER_ID = "u-" + HEX_64_A;
    private static final String VALID_SET_COOKIE =
            "__Host-launchpad=" + HEX_64_B + "; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=604800";

    @Test
    public void sessionExtractionAndValidatorsMatchStrictHexAndCookieContract() {
        assertEquals(HEX_64_A, GoogleExchange.session("__Host-launchpad=" + HEX_64_A));
        assertEquals(HEX_64_A, GoogleExchange.session("a=1; __Host-launchpad=" + HEX_64_A + "; b=2"));
        assertEquals("", GoogleExchange.session("__Host-launchpad=" + "A".repeat(64)));
        assertEquals("", GoogleExchange.session("__Host-launchpad=short"));
        assertEquals("", GoogleExchange.session(""));
        assertEquals("", GoogleExchange.session(null));

        assertTrue(GoogleExchange.isValidHexToken(HEX_64_A));
        assertFalse(GoogleExchange.isValidHexToken("A".repeat(64)));
        assertFalse(GoogleExchange.isValidHexToken(null));

        assertTrue(GoogleExchange.isValidUserId(VALID_USER_ID));
        assertFalse(GoogleExchange.isValidUserId("d-" + HEX_64_A));
        assertFalse(GoogleExchange.isValidUserId(null));

        assertTrue(GoogleExchange.isValidSessionCookie(VALID_SET_COOKIE));
        assertFalse(GoogleExchange.isValidSessionCookie(VALID_SET_COOKIE.replace("604800", "3600")));
        assertFalse(GoogleExchange.isValidSessionCookie(VALID_SET_COOKIE.replace("SameSite=Strict", "SameSite=Lax")));
        assertFalse(GoogleExchange.isValidSessionCookie(null));
    }

    @Test
    public void challengeParsingValidatesClientIdReadinessAndHexFields() throws Exception {
        JSONObject valid = new JSONObject()
                .put("ticket", HEX_64_A)
                .put("options", new JSONObject()
                        .put("androidReady", true)
                        .put("clientId", GoogleExchange.WEB_CLIENT_ID)
                        .put("nonce", HEX_64_B));
        GoogleExchange.Challenge challenge = new GoogleExchange.Challenge(valid);
        assertEquals(HEX_64_A, challenge.ticket);
        assertEquals(HEX_64_B, challenge.nonce);

        try {
            new GoogleExchange.Challenge(null);
            fail("Expected JSONException for null challenge");
        } catch (JSONException expected) {
            // expected
        }

        JSONObject notReady = new JSONObject()
                .put("ticket", HEX_64_A)
                .put("options", new JSONObject()
                        .put("androidReady", false)
                        .put("clientId", GoogleExchange.WEB_CLIENT_ID)
                        .put("nonce", HEX_64_B));
        try {
            new GoogleExchange.Challenge(notReady);
            fail("Expected Rejected when androidReady is false");
        } catch (GoogleExchange.Rejected rejected) {
            assertTrue(rejected.needsPairing);
        }

        JSONObject badNonce = new JSONObject()
                .put("ticket", HEX_64_A)
                .put("options", new JSONObject()
                        .put("androidReady", true)
                        .put("clientId", GoogleExchange.WEB_CLIENT_ID)
                        .put("nonce", "not-hex"));
        try {
            new GoogleExchange.Challenge(badNonce);
            fail("Expected JSONException for malformed nonce");
        } catch (JSONException expected) {
            // expected
        }
    }

    @Test
    public void loginParsingAndFinishPreconditionsFailClosed() throws Exception {
        GoogleExchange.Login login = new GoogleExchange.Login(
                new JSONObject().put("id", VALID_USER_ID), VALID_SET_COOKIE);
        assertEquals(VALID_USER_ID, login.id);
        assertEquals(VALID_SET_COOKIE, login.cookie);

        try {
            new GoogleExchange.Login(null, VALID_SET_COOKIE);
            fail("Expected JSONException for null body");
        } catch (JSONException expected) {
            // expected
        }

        try {
            new GoogleExchange.Login(new JSONObject().put("id", VALID_USER_ID), "bad-cookie");
            fail("Expected JSONException for invalid Set-Cookie header");
        } catch (JSONException expected) {
            // expected
        }

        try {
            GoogleExchange.finish(null, "token");
            fail("Expected JSONException for null challenge");
        } catch (JSONException expected) {
            // expected
        }

        JSONObject valid = new JSONObject()
                .put("ticket", HEX_64_A)
                .put("options", new JSONObject()
                        .put("androidReady", true)
                        .put("clientId", GoogleExchange.WEB_CLIENT_ID)
                        .put("nonce", HEX_64_B));
        GoogleExchange.Challenge challenge = new GoogleExchange.Challenge(valid);

        for (String badToken : new String[]{null, "", "x".repeat(GoogleExchange.MAX_TOKEN_LENGTH + 1)}) {
            try {
                GoogleExchange.finish(challenge, badToken);
                fail("Expected JSONException for invalid token");
            } catch (JSONException expected) {
                // expected
            }
        }
    }

    @Test
    public void errorMappingAndRetryabilityMatchProviderCodes() {
        assertEquals("Continue Google sign-in in your browser.", GoogleExchange.messageFor("google_client"));
        assertTrue(new GoogleExchange.Rejected("google_client").needsPairing);
        assertFalse(new GoogleExchange.Rejected("google_keys").needsPairing);

        assertTrue(GoogleExchange.isRetryableError("google_keys"));
        assertTrue(GoogleExchange.isRetryableError("google_time"));
        assertTrue(GoogleExchange.isRetryableError("google_nonce"));
        assertFalse(GoogleExchange.isRetryableError("google_client"));
        assertFalse(GoogleExchange.isRetryableError("unknown"));
        assertFalse(GoogleExchange.isRetryableError(null));

        assertEquals(GoogleExchange.messageFor("google_time"), GoogleExchange.messageFor("google_nonce"));
        assertEquals(GoogleExchange.messageFor(null), GoogleExchange.messageFor("unmapped_code"));
    }
}
