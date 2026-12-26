package today.developing.id.launchpad;

import org.junit.Test;

import java.util.List;

import static org.junit.Assert.*;

public class AtlasSearchScreen2253zTest {
    private static AppSession signedInSession() {
        return AppSession.signedInForUserId("u-" + "a".repeat(64));
    }

    @Test public void unconfiguredBuildOverridesSignedInSession() {
        assertEquals(AtlasSearchScreen.State.NOT_CONFIGURED,
                AtlasSearchScreen.initial(false, signedInSession()));
        assertEquals(AtlasSearchScreen.State.NOT_CONFIGURED,
                AtlasSearchScreen.initial(false, AppSession.CHECKING));
        assertEquals(AtlasSearchScreen.State.NOT_CONFIGURED,
                AtlasSearchScreen.initial(false, AppSession.UNVERIFIED));
    }

    @Test public void configuredBuildMapsSessionStatesToInitialScreenState() {
        // UNVERIFIED is settled: the sign-in check finished without a session.
        assertEquals(AtlasSearchScreen.State.SIGNED_OUT,
                AtlasSearchScreen.initial(true, AppSession.UNVERIFIED));
        assertEquals(AtlasSearchScreen.State.CHECKING,
                AtlasSearchScreen.initial(true, AppSession.CHECKING));
        assertEquals(AtlasSearchScreen.State.READY,
                AtlasSearchScreen.initial(true, signedInSession()));
        assertEquals(AtlasSearchScreen.State.SIGNED_OUT,
                AtlasSearchScreen.initial(true, AppSession.GUEST));
        assertEquals(AtlasSearchScreen.State.SIGNED_OUT,
                AtlasSearchScreen.initial(true, AppSession.REVOKED));
    }

    @Test public void afterSearchHandlesMultiResultEmptyAndFailureOutcomes() {
        List<AtlasSearch.Result> two = List.of(
                new AtlasSearch.Result("First", "snippet-1", "https://example.invalid/1"),
                new AtlasSearch.Result("Second", "snippet-2", "https://example.invalid/2"));
        assertEquals(AtlasSearchScreen.State.RESULTS,
                AtlasSearchScreen.afterSearch(AtlasSearch.Outcome.ok(two)));
        assertEquals(AtlasSearchScreen.State.EMPTY,
                AtlasSearchScreen.afterSearch(AtlasSearch.Outcome.ok(List.of())));
        assertEquals(AtlasSearchScreen.State.FAILED,
                AtlasSearchScreen.afterSearch(AtlasSearch.Outcome.fail("scope mismatch")));
        assertEquals(AtlasSearchScreen.State.FAILED,
                AtlasSearchScreen.afterSearch(null));
    }

    @Test public void everyStateHasNonEmptyMessage() {
        for (AtlasSearchScreen.State state : AtlasSearchScreen.State.values()) {
            String msg = AtlasSearchScreen.message(state);
            assertNotNull("message should not be null for " + state, msg);
            assertFalse("message should not be blank for " + state, msg.trim().isEmpty());
        }
        assertTrue(AtlasSearchScreen.message(AtlasSearchScreen.State.READY).contains("Search Atlas"));
        assertTrue(AtlasSearchScreen.message(AtlasSearchScreen.State.SEARCHING).contains("Searching"));
        assertTrue(AtlasSearchScreen.message(AtlasSearchScreen.State.RESULTS).contains("results"));
        assertTrue(AtlasSearchScreen.message(AtlasSearchScreen.State.EMPTY).contains("No Atlas"));
        assertTrue(AtlasSearchScreen.message(AtlasSearchScreen.State.FAILED).contains("failed"));
    }
}
