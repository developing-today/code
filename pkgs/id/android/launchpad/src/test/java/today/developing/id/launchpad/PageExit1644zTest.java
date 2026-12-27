package today.developing.id.launchpad;

import org.junit.Test;

import java.util.ArrayList;
import java.util.List;
import java.util.function.Consumer;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

/**
 * Pure-JVM JUnit 4 unit tests for {@link PageExit} single-flight flush polling,
 * timeout confirmation, cancel isolation, and script generation (Refs #5199).
 */
public final class PageExit1644zTest {

    private static final class RecordingHost implements PageExit.Host {
        final List<String> scripts = new ArrayList<String>();
        final List<Consumer<String>> callbacks = new ArrayList<Consumer<String>>();
        final List<Integer> delays = new ArrayList<Integer>();
        final List<Runnable> timers = new ArrayList<Runnable>();
        Runnable confirmLeave;
        Runnable confirmStay;
        int confirmCalls;

        @Override
        public void evaluate(String script, Consumer<String> result) {
            scripts.add(script);
            callbacks.add(result);
        }

        @Override
        public void later(int delayMillis, Runnable task) {
            delays.add(delayMillis);
            timers.add(task);
        }

        @Override
        public void confirm(Runnable leave, Runnable stay) {
            confirmCalls++;
            confirmLeave = leave;
            confirmStay = stay;
        }
    }

    @Test
    public void resultClassificationAndScriptsMatchContract() {
        assertEquals(8000, PageExit.FLUSH_TIMEOUT_MS);
        assertEquals(100, PageExit.POLL_INTERVAL_MS);
        assertEquals(80, PageExit.maxPollAttempts());

        assertTrue(PageExit.isCleanResult("1"));
        assertFalse(PageExit.isCleanResult("0"));
        assertTrue(PageExit.isPendingResult("0"));
        assertFalse(PageExit.isPendingResult("1"));
        assertTrue(PageExit.isDirtyOrErrorResult("-1"));
        assertTrue(PageExit.isDirtyOrErrorResult(null));
        assertFalse(PageExit.isDirtyOrErrorResult("1"));
        assertFalse(PageExit.isDirtyOrErrorResult("0"));

        assertTrue(PageExit.buildStartScript(7).contains("id:7"));
        assertTrue(PageExit.buildPollScript(7).contains("s.id !== 7"));
    }

    @Test
    public void pendingFlushPollsUntilCleanAndPreventsReentry() {
        RecordingHost host = new RecordingHost();
        PageExit exit = new PageExit(host);
        int[] left = new int[] {0};

        assertTrue(exit.isIdle());
        assertTrue(exit.canStartLeave());
        assertTrue(exit.leaveIfIdle(() -> left[0]++));
        assertFalse(exit.leaveIfIdle(() -> left[0] += 100));
        assertTrue(exit.isPending());
        assertTrue(exit.isAwaitingFlush());
        assertTrue(exit.isCurrentGeneration(1));
        assertEquals(Integer.valueOf(PageExit.FLUSH_TIMEOUT_MS), host.delays.get(0));

        // First eval answers "0" (flush pending) -> schedules poll timer.
        host.callbacks.get(0).accept("0");
        assertEquals(2, host.timers.size());
        assertEquals(Integer.valueOf(PageExit.POLL_INTERVAL_MS), host.delays.get(1));

        // Fire poll timer -> poll eval answers "1" (clean) -> action executes once.
        host.timers.get(1).run();
        host.callbacks.get(1).accept("1");
        assertEquals(1, left[0]);
        assertTrue(exit.isIdle());
        assertEquals(0, host.confirmCalls);

        // Late timeout timer from generation 1 must be ignored.
        host.timers.get(0).run();
        assertEquals(0, host.confirmCalls);
        assertEquals(1, left[0]);
    }

    @Test
    public void timeoutAndDirtyResultsRequireExplicitConfirmationAndRespectCancel() {
        RecordingHost host = new RecordingHost();
        PageExit exit = new PageExit(host);
        int[] left = new int[] {0};

        exit.leave(() -> left[0]++);
        // Trigger flush timeout -> opens confirmation dialog.
        host.timers.get(0).run();
        assertTrue(exit.isConfirming());
        assertFalse(exit.isAwaitingFlush());
        assertEquals(1, host.confirmCalls);

        // Choosing "stay" returns to idle without invoking the leave action.
        host.confirmStay.run();
        assertTrue(exit.isIdle());
        assertEquals(0, left[0]);

        // Dirty error opens confirmation; choosing "leave" executes the action.
        exit.leave(() -> left[0]++);
        host.callbacks.get(1).accept("-1");
        assertEquals(2, host.confirmCalls);
        host.confirmLeave.run();
        assertEquals(1, left[0]);
        assertTrue(exit.isIdle());

        // Cancelling mid-flight invalidates pending callbacks.
        exit.leave(() -> left[0]++);
        int genBeforeCancel = exit.generation();
        exit.cancel();
        assertEquals(genBeforeCancel + 1, exit.generation());
        host.callbacks.get(2).accept("1");
        assertEquals(1, left[0]);
    }
}
