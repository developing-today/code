package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

import org.json.JSONException;
import org.json.JSONObject;
import org.junit.Test;

public final class GoogleExchange0847zTest {

    private static final String HEX64 =
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    private static final String ALT_HEX64 =
            "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789";
    private static final String VALID_USER_ID = "u-" + HEX64;
    private static final String VALID_COOKIE =
            "__Host-launchpad=" + HEX64 + "; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=604800";

    @Test
    public void validatesHexTokensUserIdsAndStrictSessionCookie() {
        assertTrue(GoogleExchange.isValidHexToken(HEX64));
        assertFalse(GoogleExchange.isValidHexToken(null));
        assertFalse(GoogleExchange.isValidHexToken(HEX64.toUpperCase()));
        assertFalse(GoogleExchange.isValidHexToken(HEX64.substring(0, 63)));

        assertTrue(GoogleExchange.isValidUserId(VALID_USER_ID));
        assertFalse(GoogleExchange.isValidUserId(null));
        assertFalse(GoogleExchange.isValidUserId("x-" + HEX64));

        assertTrue(GoogleExchange.isValidSessionCookie(VALID_COOKIE));
        assertFalse(GoogleExchange.isValidSessionCookie(null));
        assertFalse(GoogleExchange.isValidSessionCookie(
                "__Host-launchpad=" + HEX64 + "; Path=/; HttpOnly; SameSite=Strict; Max-Age=604800"));
        assertFalse(GoogleExchange.isValidSessionCookie(
                "__Host-launchpad=" + HEX64 + "; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=604800"));
    }

    @Test
    public void sessionExtractsTokenFromCookieHeader() {
        assertEquals(HEX64, GoogleExchange.session("foo=bar; __Host-launchpad=" + HEX64 + "; baz=qux"));
        assertEquals("", GoogleExchange.session("foo=bar"));
        assertEquals("", GoogleExchange.session(null));
    }

    @Test
    public void messageForAndRetryableErrorCoverKnownAndUnknownCodes() {
        assertTrue(GoogleExchange.messageFor("google_client").length() > 0);
        assertTrue(GoogleExchange.messageFor("google_keys").length() > 0);
        assertTrue(GoogleExchange.messageFor("google_time").length() > 0);
        assertTrue(GoogleExchange.messageFor("google_nonce").length() > 0);
        assertTrue(GoogleExchange.messageFor("unexpected_code").length() > 0);
        assertTrue(GoogleExchange.messageFor(null).length() > 0);

        assertTrue(GoogleExchange.isRetryableError("google_keys"));
        assertTrue(GoogleExchange.isRetryableError("google_time"));
        assertTrue(GoogleExchange.isRetryableError("google_nonce"));
        assertFalse(GoogleExchange.isRetryableError("google_client"));
        assertFalse(GoogleExchange.isRetryableError(null));
    }

    @Test
    public void challengeParsesValidPayloadAndRejectsMismatchedClient() throws Exception {
        JSONObject options = new JSONObject();
        options.put("androidReady", true);
        options.put("clientId", GoogleExchange.WEB_CLIENT_ID);
        options.put("nonce", ALT_HEX64);
        JSONObject data = new JSONObject();
        data.put("ticket", HEX64);
        data.put("options", options);

        GoogleExchange.Challenge challenge = new GoogleExchange.Challenge(data);
        assertEquals(HEX64, challenge.ticket);
        assertEquals(ALT_HEX64, challenge.nonce);

        options.put("clientId", "wrong-client.apps.googleusercontent.com");
        try {
            new GoogleExchange.Challenge(data);
            fail("Expected Rejected for mismatched clientId");
        } catch (GoogleExchange.Rejected rejected) {
            assertTrue(rejected.needsPairing);
        }

        options.put("clientId", GoogleExchange.WEB_CLIENT_ID);
        options.put("androidReady", false);
        try {
            new GoogleExchange.Challenge(data);
            fail("Expected Rejected when androidReady is false");
        } catch (GoogleExchange.Rejected rejected) {
            assertTrue(rejected.needsPairing);
        }
    }

    @Test
    public void loginValidatesBodyUserIdAndStrictCookieHeader() throws Exception {
        JSONObject body = new JSONObject();
        body.put("id", VALID_USER_ID);
        GoogleExchange.Login login = new GoogleExchange.Login(body, VALID_COOKIE);
        assertEquals(VALID_USER_ID, login.id);
        assertEquals(VALID_COOKIE, login.cookie);

        try {
            new GoogleExchange.Login(body, "bad-cookie");
            fail("Expected JSONException for invalid cookie header");
        } catch (JSONException expected) {
            assertTrue(expected.getMessage().length() > 0);
        }

        JSONObject badBody = new JSONObject();
        badBody.put("id", "not-a-user");
        try {
            new GoogleExchange.Login(badBody, VALID_COOKIE);
            fail("Expected JSONException for invalid user id");
        } catch (JSONException expected) {
            assertTrue(expected.getMessage().length() > 0);
        }
    }

    @Test
    public void limitsAndRejectedFlagsMatchProtocolConstants() {
        assertEquals(16384, GoogleExchange.MAX_TOKEN_LENGTH);
        assertEquals(8192, GoogleExchange.MAX_REPLY_BYTES);
        assertTrue(new GoogleExchange.Rejected("google_client").needsPairing);
        assertFalse(new GoogleExchange.Rejected("google_nonce").needsPairing);
    }
}
