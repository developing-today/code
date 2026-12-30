package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

/**
 * Pure-JVM regression suite for {@link AccountBadge} session-state routing,
 * refresh deduplication, cookie change detection, portrait bounds scaling,
 * and portrait payload checks.
 */
public final class AccountBadge0046zTest {

    private static String repeatHex(char c, int count) {
        char[] chars = new char[count];
        java.util.Arrays.fill(chars, c);
        return new String(chars);
    }

    @Test
    public void offerReturningAndTargetUrlFollowSessionAndCookieState() {
        AppSession signedIn = AppSession.signedInForUserId("u-" + repeatHex('a', 64));

        assertTrue(AccountBadge.offerReturning(AppSession.GUEST, ""));
        assertFalse(AccountBadge.offerReturning(AppSession.GUEST, "cookie=1"));
        assertFalse(AccountBadge.offerReturning(AppSession.CHECKING, ""));
        assertFalse(AccountBadge.offerReturning(signedIn, ""));

        assertEquals(HostedLinks.PROFILE, AccountBadge.accountTargetUrl(signedIn, "cookie=1"));
        assertEquals(HostedActivity.ACCOUNT, AccountBadge.accountTargetUrl(signedIn, ""));
        assertEquals(HostedActivity.ACCOUNT, AccountBadge.accountTargetUrl(AppSession.GUEST, "cookie=1"));
        assertEquals(HostedActivity.ACCOUNT, AccountBadge.accountTargetUrl(null, "cookie=1"));
    }

    @Test
    public void initialSessionSettledLabelsAndDescriptionsHandleNullSafely() {
        assertEquals(AppSession.UNVERIFIED, AccountBadge.initialSessionForCookie(null));
        assertEquals(AppSession.GUEST, AccountBadge.initialSessionForCookie(""));
        assertEquals(AppSession.CHECKING, AccountBadge.initialSessionForCookie("tok=abc"));

        assertFalse(AccountBadge.isSettled(null));
        assertFalse(AccountBadge.isSettled(AppSession.CHECKING));
        assertTrue(AccountBadge.isSettled(AppSession.GUEST));
        assertTrue(AccountBadge.isSettled(AppSession.UNVERIFIED));

        assertEquals(AppSession.UNVERIFIED, AccountBadge.effectiveSession(null));
        assertEquals(AppSession.UNVERIFIED.label, AccountBadge.label(null));
        assertTrue(AccountBadge.contentDescription(AppSession.GUEST).endsWith(" Open app account"));

        AppSession signedIn = AppSession.signedInForUserId("u-" + repeatHex('b', 64));
        assertTrue(AccountBadge.isSignedIn(signedIn));
        assertFalse(AccountBadge.isSignedIn(AppSession.GUEST));
        assertTrue(AccountBadge.contentDescription(signedIn).endsWith(" Open profile"));
    }

    @Test
    public void refreshGuardsAndCacheInvalidationHandleGenerationsAndCookies() {
        assertTrue(AccountBadge.shouldClearSignedInCache(AppSession.GUEST, "tok"));
        assertTrue(AccountBadge.shouldClearSignedInCache(AppSession.REVOKED, "tok"));
        assertTrue(AccountBadge.shouldClearSignedInCache(AppSession.UNVERIFIED, ""));
        assertTrue(AccountBadge.shouldClearSignedInCache(AppSession.UNVERIFIED, null));
        assertFalse(AccountBadge.shouldClearSignedInCache(AppSession.UNVERIFIED, "tok"));

        assertTrue(AccountBadge.shouldSkipRefresh("c1", "c1"));
        assertFalse(AccountBadge.shouldSkipRefresh(null, null));
        assertFalse(AccountBadge.shouldSkipRefresh("c1", "c2"));

        assertFalse(AccountBadge.cookieChanged("c1", "c1"));
        assertTrue(AccountBadge.cookieChanged("c1", "c2"));
        assertFalse(AccountBadge.shouldRestartRefresh(null, null));
        assertTrue(AccountBadge.shouldRestartRefresh(null, "c1"));
        assertTrue(AccountBadge.hasCookieChanged("c1", null));

        assertEquals("prev", AccountBadge.nextSettledDescription(AppSession.CHECKING, "prev"));
        assertEquals(AppSession.GUEST.description,
                AccountBadge.nextSettledDescription(AppSession.GUEST, "prev"));

        assertTrue(AccountBadge.shouldApplyResult(3, 3, false, false));
        assertFalse(AccountBadge.shouldApplyResult(2, 3, false, false));
        assertFalse(AccountBadge.shouldApplyResult(3, 3, true, false));
        assertFalse(AccountBadge.shouldApplyResult(3, 3, false, true));
    }

    @Test
    public void portraitBoundsAndPayloadChecksClampInvalidDensitiesAndEmptyPayloads() {
        assertEquals(22, AccountBadge.portraitBoundsPx(Float.NaN));
        assertEquals(22, AccountBadge.portraitBoundsPx(Float.POSITIVE_INFINITY));
        assertEquals(11, AccountBadge.portraitBoundsPx(0.1f));
        assertEquals(66, AccountBadge.portraitBoundsPx(3.0f));
        assertEquals(11, AccountBadge.portraitPaddingPx(3.0f));

        assertEquals(0, AccountBadge.portraitIconSizePx(Float.NaN));
        assertEquals(0, AccountBadge.portraitIconSizePx(0f));
        assertEquals(0, AccountBadge.portraitIconSizePx(-2f));
        assertEquals(44, AccountBadge.portraitIconSizePx(2.0f));

        assertFalse(AccountBadge.hasRgbPortrait(null));
        assertFalse(AccountBadge.hasSvgPortrait(null));
        assertFalse(AccountBadge.hasPortraitSource(AppSession.GUEST));
        assertFalse(AccountBadge.hasPortraitPayload(AppSession.GUEST));

        AccountBadge.clearSignedInCache();
        assertFalse(AccountBadge.wasSignedInForCookie("anything"));
        assertFalse(AccountBadge.wasSignedInForCookie(null));
    }
}
