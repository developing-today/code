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
        AppSession first = AppSession.from(new JSONObject().put("id", firstId));
        AppSession second = AppSession.from(new JSONObject().put("id", secondId));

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

    @Test public void contentDescriptionFallsBackToUnverifiedWhenNull() {
        assertEquals(AppSession.GUEST.description + " Open app account",
                AccountBadge.contentDescription(AppSession.GUEST));
        assertEquals(AppSession.UNVERIFIED.description + " Open app account",
                AccountBadge.contentDescription(null));
        assertEquals(false, AccountBadge.offerReturning(null, ""));
    }
}
