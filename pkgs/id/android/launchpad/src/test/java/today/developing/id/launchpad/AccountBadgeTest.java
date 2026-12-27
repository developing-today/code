package today.developing.id.launchpad;

import android.view.View;
import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.assertEquals;

public final class AccountBadgeTest {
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
    }
}
