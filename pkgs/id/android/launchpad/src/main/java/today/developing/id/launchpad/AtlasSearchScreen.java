package today.developing.id.launchpad;

/**
 * The Atlas search surface's display states (#31062): a pure
 * mapping from (build configuration, sign-in session, search
 * outcome) to what the screen shows, so the state logic is
 * unit-testable off-device.
 *
 * The non-result states are states, not errors: an unconfigured
 * build, a signed-out user, and an answer the client refused
 * (scope echo mismatch, a failed Atlas group) each render as
 * their own message. Enforcement lives in the Atlas search path
 * and at the door; this class only decides what the surface says
 * about the outcome it was handed.
 */
final class AtlasSearchScreen {
    enum State {
        NOT_CONFIGURED,
        CHECKING,
        SIGNED_OUT,
        UNVERIFIED,
        READY,
        SEARCHING,
        RESULTS,
        EMPTY,
        FAILED
    }

    private AtlasSearchScreen() {}

    /**
     * The state before any search: configuration first (an
     * unconfigured build never calls out, whatever the session),
     * then the session — still checking, signed out, or ready.
     */
    static State initial(boolean configured, AppSession session) {
        if (!configured) return State.NOT_CONFIGURED;
        if (session == null || !session.isSettled()) return State.CHECKING;
        if (session.isUnverified()) return State.UNVERIFIED;
        return session.signedIn ? State.READY : State.SIGNED_OUT;
    }

    /** A result can outlive its session while waiting on the main thread. */
    static AtlasSearch.Outcome forDisplay(AtlasSearch.Outcome answer, String submitted, String current) {
        return AppSession.isValidSessionToken(submitted) && submitted.equals(current)
                ? answer : AtlasSearch.Outcome.signedOut();
    }

    /** The state after a search outcome lands. */
    static State afterSearch(AtlasSearch.Outcome outcome) {
        if (outcome == null) return State.FAILED;
        if (outcome.failure == AtlasSearch.Outcome.Failure.SIGNED_OUT) return State.SIGNED_OUT;
        if (outcome.failure == AtlasSearch.Outcome.Failure.UNVERIFIED) return State.UNVERIFIED;
        if (!outcome.isOk()) return State.FAILED;
        return outcome.results.isEmpty() ? State.EMPTY : State.RESULTS;
    }

    /** The standing scope note shown with the search box: what a
     * Launchpad answer may contain, in the visibility model's own
     * terms (Drew, 2026-12-24: nearly everything is public; group
     * comms and messages are unlisted for non-admins). */
    static final String SCOPE_NOTE =
            "Scoped to your sign-in: public and internal graph content, plus your own. "
                    + "Group messages are unlisted for non-admins.";

    /** The status line for a state. FAILED and EMPTY compose
     * theirs at the call site (the refusal reason, the query). */
    static String message(State state) {
        switch (state) {
            case NOT_CONFIGURED:
                return "Atlas search isn't enabled in this build yet.";
            case CHECKING:
                return "Checking your sign-in…";
            case SIGNED_OUT:
                return "Sign in to search Atlas.";
            case UNVERIFIED:
                return "Couldn’t verify your sign-in. Tap Search Atlas to retry.";
            case READY:
                return "Search Atlas across the graph.";
            case SEARCHING:
                return "Searching Atlas…";
            case RESULTS:
                return "Atlas results";
            case EMPTY:
                return "No Atlas results.";
            case FAILED:
            default:
                return "Atlas search failed.";
        }
    }
}
