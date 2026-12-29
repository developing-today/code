package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertSame;
import static org.junit.Assert.assertTrue;

/** Pure-JVM JUnit 4 unit tests for {@link AccountBadge} session state and portrait sizing helpers (Refs #5199). */
public final class AccountBadge1337zTest {

    @Test
    public void initialSessionAndSettledPredicatesMatchCookieState() {
        assertSame(AppSession.UNVERIFIED, AccountBadge.initialSessionForCookie(null));
        assertSame(AppSession.GUEST, AccountBadge.initialSessionForCookie(""));
        assertSame(AppSession.CHECKING, AccountBadge.initialSessionForCookie("__Host-launchpad=abc"));

        assertFalse(AccountBadge.isSettled(null));
        assertFalse(AccountBadge.isSettled(AppSession.CHECKING));
        assertTrue(AccountBadge.isSettled(AppSession.GUEST));
        assertTrue(AccountBadge.isSettled(AppSession.UNVERIFIED));
        assertTrue(AccountBadge.isSettled(AppSession.REVOKED));

        assertSame(AppSession.UNVERIFIED, AccountBadge.effectiveSession(null));
        assertSame(AppSession.GUEST, AccountBadge.effectiveSession(AppSession.GUEST));
        assertEquals(AppSession.UNVERIFIED.label, AccountBadge.label(null));
        assertEquals(AppSession.GUEST.label, AccountBadge.label(AppSession.GUEST));
    }

    @Test
    public void offerReturningAndTargetUrlEnforceSignedOutAndNonEmptyCookieGuards() {
        assertTrue(AccountBadge.offerReturning(AppSession.GUEST, ""));
        assertFalse(AccountBadge.offerReturning(AppSession.GUEST, null));
        assertFalse(AccountBadge.offerReturning(AppSession.GUEST, "tok"));
        assertFalse(AccountBadge.offerReturning(AppSession.CHECKING, ""));
        assertFalse(AccountBadge.offerReturning(AppSession.UNVERIFIED, ""));
        assertFalse(AccountBadge.offerReturning(AppSession.REVOKED, ""));

        assertEquals(HostedActivity.ACCOUNT, AccountBadge.accountTargetUrl(null, null));
        assertEquals(HostedActivity.ACCOUNT, AccountBadge.accountTargetUrl(AppSession.GUEST, ""));
        assertEquals(HostedActivity.ACCOUNT, AccountBadge.accountTargetUrl(AppSession.CHECKING, "tok"));
        assertEquals(HostedActivity.ACCOUNT, AccountBadge.accountTargetUrl(AppSession.REVOKED, "tok"));

        assertFalse(AccountBadge.isSignedIn(null));
        assertFalse(AccountBadge.isSignedIn(AppSession.GUEST));
        assertFalse(AccountBadge.isSignedIn(AppSession.UNVERIFIED));
        assertFalse(AccountBadge.isSignedIn(AppSession.REVOKED));
    }

    @Test
    public void cacheClearingAndContentDescriptionHandleNullAndSettledStates() {
        AccountBadge.clearSignedInCache();
        assertFalse(AccountBadge.wasSignedInForCookie(null));
        assertFalse(AccountBadge.wasSignedInForCookie(""));
        assertFalse(AccountBadge.wasSignedInForCookie("cookie-1337z"));

        assertTrue(AccountBadge.shouldClearSignedInCache(AppSession.UNVERIFIED, null));
        assertTrue(AccountBadge.shouldClearSignedInCache(AppSession.UNVERIFIED, ""));
        assertTrue(AccountBadge.shouldClearSignedInCache(AppSession.GUEST, "cookie-1337z"));
        assertTrue(AccountBadge.shouldClearSignedInCache(AppSession.REVOKED, "cookie-1337z"));
        assertFalse(AccountBadge.shouldClearSignedInCache(AppSession.UNVERIFIED, "cookie-1337z"));
        assertFalse(AccountBadge.shouldClearSignedInCache(AppSession.CHECKING, "cookie-1337z"));

        assertEquals(
                AppSession.UNVERIFIED.description + " Open app account",
                AccountBadge.contentDescription(null));
        assertEquals(
                AppSession.GUEST.description + " Open app account",
                AccountBadge.contentDescription(AppSession.GUEST));
        assertEquals(
                AppSession.REVOKED.description,
                AccountBadge.nextSettledDescription(AppSession.REVOKED, "prior"));
        assertEquals(
                "prior",
                AccountBadge.nextSettledDescription(AppSession.CHECKING, "prior"));
        assertNull(AccountBadge.nextSettledDescription(null, null));
    }

    @Test
    public void refreshCookieAndGenerationGuardsPreventStaleCallbacks() {
        assertTrue(AccountBadge.shouldSkipRefresh("c1", "c1"));
        assertFalse(AccountBadge.shouldSkipRefresh(null, null));
        assertFalse(AccountBadge.shouldSkipRefresh("c1", "c2"));

        assertFalse(AccountBadge.cookieChanged(null, null));
        assertFalse(AccountBadge.cookieChanged("c1", "c1"));
        assertTrue(AccountBadge.cookieChanged("c1", "c2"));
        assertTrue(AccountBadge.cookieChanged(null, "c1"));

        assertFalse(AccountBadge.shouldRestartRefresh(null, null));
        assertTrue(AccountBadge.shouldRestartRefresh(null, "c1"));
        assertTrue(AccountBadge.shouldRestartRefresh("c1", null));
        assertFalse(AccountBadge.shouldRestartRefresh("c1", "c1"));

        assertFalse(AccountBadge.hasCookieChanged(null, null));
        assertTrue(AccountBadge.hasCookieChanged("c1", "c2"));

        assertTrue(AccountBadge.shouldApplyResult(5, 5, false, false));
        assertFalse(AccountBadge.shouldApplyResult(4, 5, false, false));
        assertFalse(AccountBadge.shouldApplyResult(5, 5, true, false));
        assertFalse(AccountBadge.shouldApplyResult(5, 5, false, true));
    }

    @Test
    public void portraitPayloadAndDensityBoundsClampNonFiniteAndNonPositiveValues() {
        assertFalse(AccountBadge.hasRgbPortrait(null));
        assertFalse(AccountBadge.hasSvgPortrait(null));
        assertFalse(AccountBadge.hasPortraitSource(AppSession.GUEST));
        assertFalse(AccountBadge.hasPortraitPayload(AppSession.GUEST));

        assertEquals(22, AccountBadge.portraitBoundsPx(Float.NaN));
        assertEquals(22, AccountBadge.portraitBoundsPx(Float.POSITIVE_INFINITY));
        assertEquals(11, AccountBadge.portraitBoundsPx(0.1f));
        assertEquals(44, AccountBadge.portraitBoundsPx(2.0f));
        assertEquals(7, AccountBadge.portraitPaddingPx(2.0f));

        assertEquals(0, AccountBadge.portraitIconSizePx(Float.NaN));
        assertEquals(0, AccountBadge.portraitIconSizePx(0f));
        assertEquals(0, AccountBadge.portraitIconSizePx(-2f));
        assertEquals(66, AccountBadge.portraitIconSizePx(3.0f));
    }
}
