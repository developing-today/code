package today.developing.id.launchpad;

import org.junit.Test;

import java.util.Collections;

import static org.junit.Assert.*;

/**
 * Unit tests for {@link AtlasSearchScreen} display-state transitions (#31062),
 * signed-in readiness, outcome mapping, and non-empty status copy for every state.
 */
public final class AtlasSearchScreen2143zTest {
    private static final String VALID_USER_ID =
            "u-1111111111111111111111111111111111111111111111111111111111111111";

    @Test
    public void initialStatePrioritizesConfigurationThenSessionSettlement() {
        AppSession signedIn = AppSession.fromJson(
                "{\"id\":\"" + VALID_USER_ID + "\",\"name\":\"Drew\"}");
        assertTrue(signedIn.signedIn);

        assertEquals(AtlasSearchScreen.State.NOT_CONFIGURED, AtlasSearchScreen.initial(false, signedIn));
        assertEquals(AtlasSearchScreen.State.NOT_CONFIGURED, AtlasSearchScreen.initial(false, AppSession.CHECKING));
        assertEquals(AtlasSearchScreen.State.CHECKING, AtlasSearchScreen.initial(true, null));
        assertEquals(AtlasSearchScreen.State.CHECKING, AtlasSearchScreen.initial(true, AppSession.CHECKING));
        assertEquals(AtlasSearchScreen.State.SIGNED_OUT, AtlasSearchScreen.initial(true, AppSession.GUEST));
        assertEquals(AtlasSearchScreen.State.SIGNED_OUT, AtlasSearchScreen.initial(true, AppSession.UNVERIFIED));
        assertEquals(AtlasSearchScreen.State.SIGNED_OUT, AtlasSearchScreen.initial(true, AppSession.REVOKED));
        assertEquals(AtlasSearchScreen.State.READY, AtlasSearchScreen.initial(true, signedIn));
    }

    @Test
    public void afterSearchDistinguishesFailedEmptyAndResults() {
        assertEquals(AtlasSearchScreen.State.FAILED, AtlasSearchScreen.afterSearch(null));
        assertEquals(AtlasSearchScreen.State.FAILED,
                AtlasSearchScreen.afterSearch(AtlasSearch.Outcome.fail("scope mismatch")));
        assertEquals(AtlasSearchScreen.State.EMPTY,
                AtlasSearchScreen.afterSearch(AtlasSearch.Outcome.ok(Collections.<AtlasSearch.Result>emptyList())));
        assertEquals(AtlasSearchScreen.State.RESULTS,
                AtlasSearchScreen.afterSearch(AtlasSearch.Outcome.ok(
                        Collections.singletonList(new AtlasSearch.Result("Doc", "snippet", "https://example.invalid")))));
    }

    @Test
    public void everyDisplayStateHasNonEmptyCopyAndScopeNoteDescribesVisibility() {
        for (AtlasSearchScreen.State state : AtlasSearchScreen.State.values()) {
            String msg = AtlasSearchScreen.message(state);
            assertNotNull(msg);
            assertFalse(msg.trim().isEmpty());
        }
        assertTrue(AtlasSearchScreen.SCOPE_NOTE.contains("public and internal"));
        assertTrue(AtlasSearchScreen.SCOPE_NOTE.contains("Group messages are unlisted"));
    }
}
