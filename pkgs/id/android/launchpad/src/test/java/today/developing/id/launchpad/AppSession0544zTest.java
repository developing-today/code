package today.developing.id.launchpad;

import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.*;

public class AppSession0544zTest {
    private static final String VALID_TOKEN = "0123456789abcdef".repeat(4);
    private static final String ALT_TOKEN = "fedcba9876543210".repeat(4);
    private static final String VALID_USER_ID = "u-" + "a".repeat(56) + "1234cafe";

    @Test
    public void extractSessionTokenFromCookieHeaderValidatesAndFailsClosed() {
        assertEquals(VALID_TOKEN, AppSession.extractSessionTokenFromCookieHeader(
                AppSession.SESSION_COOKIE_NAME + "=" + VALID_TOKEN));
        assertEquals(VALID_TOKEN, AppSession.extractSessionTokenFromCookieHeader(
                "theme=dark; " + AppSession.SESSION_COOKIE_NAME + "=" + VALID_TOKEN + "; lang=en"));
        // Identical duplicates are accepted; conflicting duplicates fail closed.
        assertEquals(VALID_TOKEN, AppSession.extractSessionTokenFromCookieHeader(
                AppSession.SESSION_COOKIE_NAME + "=" + VALID_TOKEN + "; "
                        + AppSession.SESSION_COOKIE_NAME + "=" + VALID_TOKEN));
        assertNull(AppSession.extractSessionTokenFromCookieHeader(
                AppSession.SESSION_COOKIE_NAME + "=" + VALID_TOKEN + "; "
                        + AppSession.SESSION_COOKIE_NAME + "=" + ALT_TOKEN));
        assertNull(AppSession.extractSessionTokenFromCookieHeader(
                AppSession.SESSION_COOKIE_NAME + "=short"));
        assertNull(AppSession.extractSessionTokenFromCookieHeader("other=1; foo=bar"));
        assertNull(AppSession.extractSessionTokenFromCookieHeader(""));
        assertNull(AppSession.extractSessionTokenFromCookieHeader(null));
    }

    @Test
    public void profileEndpointUrlRequiresHttpsAndStripsTrailingSlashes() {
        assertEquals("https://id.developing.today" + AppSession.PROFILE_PATH,
                AppSession.profileEndpointUrl("https://id.developing.today"));
        assertEquals("https://id.developing.today" + AppSession.PROFILE_PATH,
                AppSession.profileEndpointUrl("  https://id.developing.today///  "));
        assertNull(AppSession.profileEndpointUrl("http://id.developing.today"));
        assertNull(AppSession.profileEndpointUrl("https://"));
        assertNull(AppSession.profileEndpointUrl("https:///"));
        assertNull(AppSession.profileEndpointUrl("   "));
        assertNull(AppSession.profileEndpointUrl(null));
    }

    @Test
    public void signedInForUserIdAndAccountTagMatchExpectedFormat() {
        AppSession session = AppSession.signedInForUserId(VALID_USER_ID);
        assertTrue(session.signedIn);
        assertFalse(session.confirmedSignedOut);
        assertEquals("Account\n#1234cafe", session.label);
        assertEquals("#1234cafe", session.accountTag());
        assertEquals(VALID_USER_ID, session.userId());

        assertSame(AppSession.UNVERIFIED, AppSession.signedInForUserId(null));
        assertSame(AppSession.UNVERIFIED, AppSession.signedInForUserId("u-short"));
        assertNull(AppSession.GUEST.accountTag());
        assertNull(AppSession.CHECKING.accountTag());
        assertNull(AppSession.UNVERIFIED.accountTag());
        assertNull(AppSession.REVOKED.accountTag());
    }

    @Test
    public void profileSanitizationRetainsUserIdAndFallsBackToPlayer() throws Exception {
        AppSession withAllowedEmoji = AppSession.from(new JSONObject()
                .put("id", VALID_USER_ID)
                .put("name", "Trail_Runner 9")
                .put("symbol", "\uD83E\uDD8A"));
        assertTrue(withAllowedEmoji.signedIn);
        assertEquals(VALID_USER_ID, withAllowedEmoji.userId());
        assertEquals("\uD83E\uDD8A Trail_Runner 9", withAllowedEmoji.label);
        assertNull(withAllowedEmoji.accountTag());

        AppSession disallowedEmojiAndTailName = AppSession.from(new JSONObject()
                .put("id", VALID_USER_ID)
                .put("name", "1234cafe")
                .put("symbol", "X"));
        assertTrue(disallowedEmojiAndTailName.signedIn);
        assertEquals("Player", disallowedEmojiAndTailName.label);

        AppSession oversizedName = AppSession.from(new JSONObject()
                .put("id", VALID_USER_ID)
                .put("name", "a".repeat(49)));
        assertEquals("Player", oversizedName.label);

        assertTrue(AppSession.REVOKED.isRevoked());
        assertTrue(AppSession.REVOKED.confirmedSignedOut);
        assertTrue(AppSession.REVOKED.isSettled());
        assertNull(AppSession.REVOKED.userId());
    }
}
