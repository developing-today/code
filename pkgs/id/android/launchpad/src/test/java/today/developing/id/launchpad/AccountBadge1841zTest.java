package today.developing.id.launchpad;

import org.json.JSONObject;
import org.junit.After;
import org.junit.Before;
import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertSame;
import static org.junit.Assert.assertTrue;

/**
 * Pure JVM unit tests for AccountBadge session transitions, refresh gating,
 * portrait payload checks, and density-scaled icon geometry.
 */
public final class AccountBadge1841zTest {
    private static final String USER_ID =
            "u-0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    @Before
    public void setUp() {
        AccountBadge.clearSignedInCache();
    }

    @After
    public void tearDown() {
        AccountBadge.clearSignedInCache();
    }

    @Test
    public void initialSessionForCookieMapsNullBlankAndPresentStates() {
        assertSame(AppSession.UNVERIFIED, AccountBadge.initialSessionForCookie(null));
        assertSame(AppSession.GUEST, AccountBadge.initialSessionForCookie(""));
        assertSame(AppSession.CHECKING, AccountBadge.initialSessionForCookie("session=abc"));
    }

    @Test
    public void settledAndEffectiveSessionHandleNullAndTransientStates() {
        assertFalse(AccountBadge.isSettled(null));
        assertFalse(AccountBadge.isSettled(AppSession.CHECKING));
        assertTrue(AccountBadge.isSettled(AppSession.GUEST));
        assertTrue(AccountBadge.isSettled(AppSession.UNVERIFIED));

        assertSame(AppSession.UNVERIFIED, AccountBadge.effectiveSession(null));
        assertSame(AppSession.UNVERIFIED, AccountBadge.effectiveSession(AppSession.UNVERIFIED));
    }

    @Test
    public void shouldApplyResultRequiresMatchingSequenceLiveAndAttachedState() {
        // (request, current generation, finishing, destroyed)
        assertTrue(AccountBadge.shouldApplyResult(7, 7, false, false));
        assertFalse(AccountBadge.shouldApplyResult(6, 7, false, false));
        assertFalse(AccountBadge.shouldApplyResult(7, 7, true, false));
        assertFalse(AccountBadge.shouldApplyResult(7, 7, false, true));
    }

    @Test
    public void cookieChangeAndRefreshRestartDetectTransitionsAccurately() {
        assertFalse(AccountBadge.cookieChanged(null, null));
        assertFalse(AccountBadge.cookieChanged("a=1", "a=1"));
        assertTrue(AccountBadge.cookieChanged("a=1", "a=2"));
        assertTrue(AccountBadge.cookieChanged(null, "a=1"));
        assertTrue(AccountBadge.hasCookieChanged("a=1", null));

        assertFalse(AccountBadge.shouldRestartRefresh("a=1", "a=1"));
        assertTrue(AccountBadge.shouldRestartRefresh("a=1", "a=2"));
        assertTrue(AccountBadge.shouldRestartRefresh(null, "a=1"));
    }

    @Test
    public void portraitDetectionValidatesRgbLengthAndSvgPrefix() throws Exception {
        assertFalse(AccountBadge.hasRgbPortrait(null));
        assertFalse(AccountBadge.hasSvgPortrait(null));
        assertFalse(AccountBadge.hasPortraitSource(AppSession.GUEST));

        StringBuilder rgb4096 = new StringBuilder(4096);
        for (int i = 0; i < 4096; i++) {
            rgb4096.append('a');
        }
        AppSession rgbSession = AppSession.from(new JSONObject()
                .put("id", USER_ID)
                .put("rgb", rgb4096.toString()));
        assertTrue(AccountBadge.isSignedIn(rgbSession));
        assertTrue(AccountBadge.hasRgbPortrait(rgbSession));
        assertFalse(AccountBadge.hasSvgPortrait(rgbSession));
        assertTrue(AccountBadge.hasPortraitSource(rgbSession));
        assertTrue(AccountBadge.hasPortraitPayload(rgbSession));

        AppSession shortRgb = AppSession.from(new JSONObject()
                .put("id", USER_ID)
                .put("rgb", "abcd"));
        assertFalse(AccountBadge.hasRgbPortrait(shortRgb));
        assertFalse(AccountBadge.hasPortraitPayload(shortRgb));

        AppSession svgSession = AppSession.from(new JSONObject()
                .put("id", USER_ID)
                .put("svg", "<svg xmlns='http://www.w3.org/2000/svg'></svg>"));
        assertTrue(AccountBadge.hasSvgPortrait(svgSession));
        assertTrue(AccountBadge.hasPortraitSource(svgSession));
        assertTrue(AccountBadge.hasPortraitPayload(svgSession));
    }

    @Test
    public void portraitBoundsAndPaddingClampInvalidAndLowDensities() {
        assertEquals(22, AccountBadge.portraitBoundsPx(Float.NaN));
        assertEquals(22, AccountBadge.portraitBoundsPx(Float.POSITIVE_INFINITY));
        assertEquals(11, AccountBadge.portraitBoundsPx(0.1f));
        assertEquals(1, AccountBadge.portraitPaddingPx(0.1f));
        assertEquals(44, AccountBadge.portraitBoundsPx(2.0f));
        assertEquals(7, AccountBadge.portraitPaddingPx(2.0f));
        assertEquals(0, AccountBadge.portraitIconSizePx(-1.0f));
        assertEquals(44, AccountBadge.portraitIconSizePx(2.0f));
    }

    @Test
    public void accountTargetUrlRoutesSignedInUsersToProfileAndGuestsToAccount() throws Exception {
        assertEquals(HostedActivity.ACCOUNT, AccountBadge.accountTargetUrl(AppSession.GUEST, ""));
        AppSession signedIn = AppSession.from(new JSONObject().put("id", USER_ID));
        assertEquals(HostedLinks.PROFILE, AccountBadge.accountTargetUrl(signedIn, "s=live"));
    }
}
