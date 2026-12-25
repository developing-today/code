package today.developing.id.launchpad;

import android.view.View;
import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.assertEquals;

public final class AccountBadgeTest {
    // Oracle: only a settled guest without any current cookie can see
    // the returning-account sheet. A cookie change must win the race.
    @Test public void onlyConfirmedGuestsCanRequestReturningAccounts() throws Exception {
        AppSession account = AppSession.from(new JSONObject().put("id", "u-" + "b".repeat(64)));
        for (AppSession session : new AppSession[]{AppSession.CHECKING, AppSession.UNVERIFIED,
                AppSession.GUEST, account}) {
            assertEquals(false, AccountBadge.offerReturning(session, null));
            assertEquals(false, AccountBadge.offerReturning(session, "a".repeat(64)));
            assertEquals(session == AppSession.GUEST, AccountBadge.offerReturning(session, ""));
        }
    }

    @Test public void onlyChangedSettledSessionsAreAnnounced() throws Exception {
        String firstId = "u-" + "a".repeat(64);
        String secondId = "u-" + "b".repeat(64);
        AppSession first = AppSession.from(new JSONObject().put("id", firstId).put("name", "Pine"));
        AppSession second = AppSession.from(new JSONObject().put("id", secondId).put("name", "Finch"));

        assertEquals(View.ACCESSIBILITY_LIVE_REGION_NONE,
                AccountBadge.announcementMode(AppSession.CHECKING, first.description));
        assertEquals(View.ACCESSIBILITY_LIVE_REGION_NONE,
                AccountBadge.announcementMode(first, first.description));
        assertEquals(View.ACCESSIBILITY_LIVE_REGION_POLITE,
                AccountBadge.announcementMode(second, first.description));
        assertEquals(View.ACCESSIBILITY_LIVE_REGION_POLITE,
                AccountBadge.announcementMode(AppSession.GUEST, second.description));
        assertEquals(View.ACCESSIBILITY_LIVE_REGION_NONE,
                AccountBadge.announcementMode(AppSession.GUEST, AppSession.GUEST.description));
        assertEquals(View.ACCESSIBILITY_LIVE_REGION_NONE,
                AccountBadge.announcementMode(null, first.description));
        assertEquals(View.ACCESSIBILITY_LIVE_REGION_POLITE,
                AccountBadge.announcementMode(AppSession.GUEST, null));
    }

    @Test public void contentDescriptionFallsBackToUnverifiedWhenNull() throws Exception {
        assertEquals(AppSession.GUEST.description + " Open app account",
                AccountBadge.contentDescription(AppSession.GUEST));
        assertEquals(AppSession.UNVERIFIED.description + " Open app account",
                AccountBadge.contentDescription(null));
        assertEquals(false, AccountBadge.offerReturning(null, ""));

        AppSession signedIn = AppSession.from(new JSONObject()
                .put("id", "u-" + "c".repeat(64)).put("name", "Cedar"));
        assertEquals(signedIn.description + " Open profile",
                AccountBadge.contentDescription(signedIn));
        assertEquals(HostedLinks.PROFILE,
                AccountBadge.accountTargetUrl(signedIn, "d".repeat(64)));
        assertEquals(HostedActivity.ACCOUNT,
                AccountBadge.accountTargetUrl(signedIn, ""));
        assertEquals(HostedActivity.ACCOUNT,
                AccountBadge.accountTargetUrl(signedIn, null));
        assertEquals(HostedActivity.ACCOUNT,
                AccountBadge.accountTargetUrl(AppSession.GUEST, "d".repeat(64)));
        assertEquals(HostedActivity.ACCOUNT,
                AccountBadge.accountTargetUrl(null, "d".repeat(64)));
        AccountBadge.clearSignedInCache();
        assertEquals(false, AccountBadge.wasSignedInForCookie("d".repeat(64)));
        assertEquals(false, AccountBadge.wasSignedInForCookie(""));
        assertEquals(false, AccountBadge.wasSignedInForCookie(null));
    }

    @Test public void cookieSessionMappingAndLifecycleNullGuardsAreSafe() {
        assertEquals(AppSession.UNVERIFIED, AccountBadge.initialSessionForCookie(null));
        assertEquals(AppSession.GUEST, AccountBadge.initialSessionForCookie(""));
        assertEquals(AppSession.CHECKING, AccountBadge.initialSessionForCookie("token-123"));

        assertEquals(false, AccountBadge.isSettled(null));
        assertEquals(false, AccountBadge.isSettled(AppSession.CHECKING));
        assertEquals(true, AccountBadge.isSettled(AppSession.GUEST));
        assertEquals(true, AccountBadge.isSettled(AppSession.UNVERIFIED));

        assertEquals(AppSession.GUEST.label, AccountBadge.label(AppSession.GUEST));
        assertEquals(AppSession.UNVERIFIED.label, AccountBadge.label(null));

        AccountBadge detached = new AccountBadge(null, null);
        detached.resume();
        detached.refresh();
        detached.openAccount();
        detached.pause();
        detached.close();
        assertEquals(AppSession.CHECKING.description, detached.description());
    }

    @Test public void signedInCachePreservesTransientUnverifiedAndClearsOnRevokedGuestOrEmptyCookie() throws Exception {
        AppSession signedIn = AppSession.from(new JSONObject().put("id", "u-" + "d".repeat(64)));
        assertEquals(true, AppSession.GUEST.confirmedSignedOut);
        assertEquals(true, AppSession.REVOKED.confirmedSignedOut);
        assertEquals(true, AppSession.REVOKED.isRevoked());
        assertEquals(false, AppSession.REVOKED.isGuest());
        assertEquals(false, AppSession.REVOKED.isUnverified());
        assertEquals(true, AppSession.REVOKED.isSettled());
        assertEquals(false, AppSession.UNVERIFIED.confirmedSignedOut);
        assertEquals(false, AppSession.CHECKING.confirmedSignedOut);
        assertEquals(false, signedIn.confirmedSignedOut);

        assertEquals(true, AccountBadge.shouldClearSignedInCache(AppSession.CHECKING, null));
        assertEquals(false, AccountBadge.shouldClearSignedInCache(AppSession.CHECKING, "tok"));
        assertEquals(true, AccountBadge.shouldClearSignedInCache(AppSession.CHECKING, ""));
        assertEquals(true, AccountBadge.shouldClearSignedInCache(AppSession.GUEST, "tok"));
        assertEquals(true, AccountBadge.shouldClearSignedInCache(AppSession.REVOKED, "tok"));
        assertEquals(false, AccountBadge.shouldClearSignedInCache(AppSession.UNVERIFIED, "tok"));
        assertEquals(true, AccountBadge.shouldClearSignedInCache(AppSession.UNVERIFIED, null));
        assertEquals(true, AccountBadge.shouldClearSignedInCache(AppSession.UNVERIFIED, ""));
        assertEquals(false, AccountBadge.shouldClearSignedInCache(signedIn, "tok"));
    }
}
