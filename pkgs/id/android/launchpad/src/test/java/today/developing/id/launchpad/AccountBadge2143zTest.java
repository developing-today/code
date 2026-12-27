package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.*;

/**
 * Unit tests for {@link AccountBadge} session-routing invariants,
 * initial session derivation, returning-user guard, and badge labels.
 */
public final class AccountBadge2143zTest {
    private static final String VALID_USER_ID =
            "u-0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    private static final String VALID_COOKIE =
            "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

    private static AppSession signedInSession() {
        return AppSession.fromJson("{\"id\":\"" + VALID_USER_ID + "\",\"name\":\"Alice\"}");
    }

    @Test
    public void offerReturningOnlyAllowsConfirmedGuestWithEmptyCookie() {
        AppSession signedIn = signedInSession();
        assertTrue(AccountBadge.offerReturning(AppSession.GUEST, ""));
        assertFalse(AccountBadge.offerReturning(AppSession.GUEST, null));
        assertFalse(AccountBadge.offerReturning(AppSession.GUEST, VALID_COOKIE));
        assertFalse(AccountBadge.offerReturning(AppSession.CHECKING, ""));
        assertFalse(AccountBadge.offerReturning(AppSession.UNVERIFIED, ""));
        assertFalse(AccountBadge.offerReturning(AppSession.REVOKED, ""));
        assertFalse(AccountBadge.offerReturning(signedIn, ""));
        assertFalse(AccountBadge.offerReturning(null, ""));
    }

    @Test
    public void accountTargetUrlRequiresBothSignedInSessionAndNonEmptyCookie() {
        AppSession signedIn = signedInSession();
        assertTrue(signedIn.signedIn);

        assertEquals(HostedLinks.PROFILE, AccountBadge.accountTargetUrl(signedIn, VALID_COOKIE));
        assertEquals(HostedActivity.ACCOUNT, AccountBadge.accountTargetUrl(signedIn, ""));
        assertEquals(HostedActivity.ACCOUNT, AccountBadge.accountTargetUrl(signedIn, null));
        assertEquals(HostedActivity.ACCOUNT, AccountBadge.accountTargetUrl(AppSession.GUEST, VALID_COOKIE));
        assertEquals(HostedActivity.ACCOUNT, AccountBadge.accountTargetUrl(AppSession.CHECKING, VALID_COOKIE));
        assertEquals(HostedActivity.ACCOUNT, AccountBadge.accountTargetUrl(AppSession.UNVERIFIED, VALID_COOKIE));
        assertEquals(HostedActivity.ACCOUNT, AccountBadge.accountTargetUrl(null, VALID_COOKIE));
    }

    @Test
    public void initialSessionSettledAndLabelHelpersHandleNullAndAllStates() {
        assertEquals(AppSession.UNVERIFIED, AccountBadge.initialSessionForCookie(null));
        assertEquals(AppSession.GUEST, AccountBadge.initialSessionForCookie(""));
        assertEquals(AppSession.CHECKING, AccountBadge.initialSessionForCookie(VALID_COOKIE));

        assertFalse(AccountBadge.isSettled(null));
        assertFalse(AccountBadge.isSettled(AppSession.CHECKING));
        assertTrue(AccountBadge.isSettled(AppSession.GUEST));
        assertTrue(AccountBadge.isSettled(AppSession.UNVERIFIED));
        assertTrue(AccountBadge.isSettled(AppSession.REVOKED));
        assertTrue(AccountBadge.isSettled(signedInSession()));

        assertEquals(AppSession.GUEST.label, AccountBadge.label(AppSession.GUEST));
        assertEquals(AppSession.CHECKING.label, AccountBadge.label(AppSession.CHECKING));
        assertEquals("Alice", AccountBadge.label(signedInSession()));
    }

    @Test
    public void clearSignedInCacheResetsCookieLookup() {
        AccountBadge.clearSignedInCache();
        assertFalse(AccountBadge.wasSignedInForCookie(null));
        assertFalse(AccountBadge.wasSignedInForCookie(""));
        assertFalse(AccountBadge.wasSignedInForCookie(VALID_COOKIE));
    }
}
