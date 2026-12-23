package today.developing.id.launchpad;

import org.junit.Test;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/** Oracle: a deterministic scheduler advances the same delayed action the UI posts. */
public final class ViewerControlsVisibilityTest {
    private static final class FakeScheduler implements ViewerControlsVisibility.Scheduler {
        private Runnable pending;
        private long delay;

        @Override public void postDelayed(Runnable action, long delayMillis) {
            pending = action;
            delay = delayMillis;
        }

        @Override public void removeCallbacks(Runnable action) {
            if (pending == action) pending = null;
        }

        void advanceToTimeout() {
            assertEquals(ViewerControlsVisibility.AUTO_HIDE_DELAY_MS, delay);
            Runnable action = pending;
            pending = null;
            assertTrue("expected a scheduled hide", action != null);
            action.run();
        }
    }

    private static final class Fixture {
        final FakeScheduler scheduler = new FakeScheduler();
        final List<Boolean> changes = new ArrayList<>();
        final ViewerControlsVisibility controls = new ViewerControlsVisibility(
                scheduler, changes::add);
    }

    @Test public void controlsAreVisibleOnEntryAndHideAfterTheIdleInterval() {
        Fixture f = new Fixture();
        assertTrue(f.controls.isVisible());

        f.controls.enterFullScreen();
        assertTrue(f.controls.isVisible());
        f.scheduler.advanceToTimeout();

        assertFalse(f.controls.isVisible());
        assertEquals(Arrays.asList(false), f.changes);
    }

    @Test public void tappingTogglesHiddenControlsAndRestartsTheIdleInterval() {
        Fixture f = new Fixture();
        f.controls.enterFullScreen();
        f.scheduler.advanceToTimeout();

        f.controls.toggleFromTap();
        assertTrue(f.controls.isVisible());
        f.scheduler.advanceToTimeout();
        assertFalse(f.controls.isVisible());
        assertEquals(Arrays.asList(false, true, false), f.changes);
    }

    @Test public void anOpenMenuSuspendsAutoHideUntilTheMenuCloses() {
        Fixture f = new Fixture();
        f.controls.enterFullScreen();
        f.controls.menuOpened();
        assertTrue(f.controls.isVisible());
        assertNull(f.scheduler.pending);
        f.controls.menuClosed();
        f.scheduler.advanceToTimeout();
        assertFalse(f.controls.isVisible());
    }

    @Test public void exitingFullscreenRestoresControlsAndCancelsTheTimer() {
        Fixture f = new Fixture();
        f.controls.enterFullScreen();
        f.scheduler.advanceToTimeout();
        f.controls.exitFullScreen();

        assertTrue(f.controls.isVisible());
        assertNull(f.scheduler.pending);
    }

    @Test public void controlsStartVisibleOutsideFullscreenAndDoNotScheduleHiding() {
        Fixture f = new Fixture();
        f.controls.toggleFromTap();

        assertTrue(f.controls.isVisible());
        assertFalse(f.controls.isFullScreen());
        assertFalse(f.controls.hasOpenMenu());
        assertEquals(0, f.controls.openMenuCount());
        assertEquals(0, f.changes.size());
        assertNull(f.scheduler.pending);
    }

    @Test public void userInteractionReschedulesAndCloseCancelsPendingHide() {
        Fixture f = new Fixture();
        f.controls.enterFullScreen();
        assertTrue(f.controls.isFullScreen());
        f.controls.menuOpened();
        assertTrue(f.controls.hasOpenMenu());
        assertEquals(1, f.controls.openMenuCount());
        f.controls.menuClosed();
        assertFalse(f.controls.hasOpenMenu());

        f.controls.userInteraction();
        assertTrue(f.scheduler.pending != null);
        f.controls.close();
        assertNull(f.scheduler.pending);
        assertTrue(f.controls.isVisible());
    }

    @Test public void constructorRejectsNullDependencies() {
        Fixture f = new Fixture();
        try {
            new ViewerControlsVisibility(null, f.changes::add);
            throw new AssertionError("expected NullPointerException for null scheduler");
        } catch (NullPointerException expected) {
            // expected
        }
        try {
            new ViewerControlsVisibility(f.scheduler, null);
            throw new AssertionError("expected NullPointerException for null listener");
        } catch (NullPointerException expected) {
            // expected
        }
    }
}
