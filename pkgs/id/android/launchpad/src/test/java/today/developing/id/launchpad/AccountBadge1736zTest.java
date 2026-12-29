package today.developing.id.launchpad;

import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

public final class AccountBadge1736zTest {
    @Test public void refreshDedupSkipsOnlyMatchingNonNullPendingCookies() {
        assertTrue(AccountBadge.shouldSkipRefresh("tok-1", "tok-1"));
        assertFalse(AccountBadge.shouldSkipRefresh("tok-1", "tok-2"));
        assertFalse(AccountBadge.shouldSkipRefresh("tok-1", null));
        assertFalse(AccountBadge.shouldSkipRefresh(null, null));
        assertFalse(AccountBadge.shouldSkipRefresh(null, "tok-1"));
    }

    @Test public void portraitIconSizingHandlesInvalidAndScaledDensities() {
        assertEquals(0, AccountBadge.portraitIconSizePx(0f));
        assertEquals(0, AccountBadge.portraitIconSizePx(-2f));
        assertEquals(0, AccountBadge.portraitIconSizePx(Float.NaN));
        assertEquals(0, AccountBadge.portraitIconSizePx(Float.POSITIVE_INFINITY));
        assertEquals(22, AccountBadge.portraitIconSizePx(1.0f));
        assertEquals(3, AccountBadge.portraitPaddingPx(1.0f));
        assertEquals(66, AccountBadge.portraitIconSizePx(3.0f));
        assertEquals(11, AccountBadge.portraitPaddingPx(3.0f));
    }

    @Test public void portraitPayloadDetectionMatchesRgbAndSvgContracts() throws Exception {
        assertFalse(AccountBadge.hasPortraitPayload(null));
        assertFalse(AccountBadge.hasPortraitPayload(AppSession.GUEST));
        AppSession svgSession = AppSession.from(new JSONObject()
                .put("id", "u-" + "a".repeat(64))
                .put("svg", "<svg viewBox='0 0 1 1'></svg>"));
        assertTrue(AccountBadge.hasPortraitPayload(svgSession));
    }
}
