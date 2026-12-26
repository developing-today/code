package today.developing.id.launchpad;

import org.junit.Test;

import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.Consumer;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

public final class PageExit1547zTest {

    private static final class RecordingHost implements PageExit.Host {
        final List<String> scripts = new ArrayList<>();
        final List<Consumer<String>> evalCallbacks = new ArrayList<>();
        final List<Integer> delays = new ArrayList<>();
        final List<Runnable> timers = new ArrayList<>();
        final List<Runnable> confirmLeave = new ArrayList<>();
        final List<Runnable> confirmStay = new ArrayList<>();

        @Override
        public void evaluate(String script, Consumer<String> result) {
            scripts.add(script);
            evalCallbacks.add(result);
        }

        @Override
        public void later(int delayMillis, Runnable task) {
            delays.add(delayMillis);
            timers.add(task);
        }

        @Override
        public void confirm(Runnable leave, Runnable stay) {
            confirmLeave.add(leave);
            confirmStay.add(stay);
        }
    }

    @Test
    public void constantsStaticPredicatesAndScriptBuildersMatchContract() {
        assertEquals(8000, PageExit.FLUSH_TIMEOUT_MS);
        assertEquals(100, PageExit.POLL_INTERVAL_MS);
        assertEquals(80, PageExit.maxPollAttempts());

        assertTrue(PageExit.isCleanResult("1"));
        assertFalse(PageExit.isCleanResult("0"));
        assertFalse(PageExit.isCleanResult(null));

        assertTrue(PageExit.isPendingResult("0"));
        assertFalse(PageExit.isPendingResult("1"));
        assertFalse(PageExit.isPendingResult("-1"));

        assertFalse(PageExit.isDirtyOrErrorResult("1"));
        assertFalse(PageExit.isDirtyOrErrorResult("0"));
        assertTrue(PageExit.isDirtyOrErrorResult("-1"));
        assertTrue(PageExit.isDirtyOrErrorResult("null"));
        assertTrue(PageExit.isDirtyOrErrorResult(null));

        String start = PageExit.buildStartScript(42);
        assertTrue(start.contains("id:42"));
        assertTrue(start.contains("launchpadHasPendingEdits"));
        assertTrue(start.contains("launchpadFlushEdits"));

        String poll = PageExit.buildPollScript(42);
        assertTrue(poll.contains("s.id !== 42"));
        assertTrue(poll.contains("window.__launchpadExit"));

        try {
            new PageExit(null);
            fail("Expected NullPointerException for null host");
        } catch (NullPointerException expected) {
            // expected
        }
    }

    @Test
    public void cleanStartResultCompletesNavigationImmediatelyAndResetsState() {
        RecordingHost host = new RecordingHost();
        PageExit exit = new PageExit(host);
        AtomicInteger leaves = new AtomicInteger();

        assertTrue(exit.isIdle());
        assertTrue(exit.canStartLeave());
        assertFalse(exit.isPending());
        assertFalse(exit.isConfirming());
        assertFalse(exit.isAwaitingFlush());
        assertEquals(0, exit.generation());

        assertTrue(exit.leaveIfIdle(leaves::incrementAndGet));
        assertTrue(exit.isPending());
        assertTrue(exit.isAwaitingFlush());
        assertFalse(exit.isIdle());
        assertFalse(exit.canStartLeave());
        assertEquals(1, exit.generation());
        assertTrue(exit.isCurrentGeneration(1));
        assertFalse(exit.isCurrentGeneration(2));

        // Second leave while pending is ignored.
        assertFalse(exit.leaveIfIdle(leaves::incrementAndGet));
        exit.leave(leaves::incrementAndGet);
        assertEquals(1, host.scripts.size());
        assertEquals(Integer.valueOf(PageExit.FLUSH_TIMEOUT_MS), host.delays.get(0));

        host.evalCallbacks.get(0).accept("1");
        assertEquals(1, leaves.get());
        assertTrue(exit.isIdle());
        assertFalse(exit.isPending());
        assertFalse(exit.isConfirming());
        assertEquals(2, exit.generation());

        // Firing the original timeout after completion must be a no-op.
        host.timers.get(0).run();
        assertEquals(0, host.confirmLeave.size());
        assertEquals(1, leaves.get());
    }

    @Test
    public void pendingResultPollsUntilCleanThenLeavesOnce() {
        RecordingHost host = new RecordingHost();
        PageExit exit = new PageExit(host);
        AtomicInteger leaves = new AtomicInteger();

        exit.leave(leaves::incrementAndGet);
        host.evalCallbacks.get(0).accept("0");
        assertEquals(2, host.delays.size());
        assertEquals(Integer.valueOf(PageExit.POLL_INTERVAL_MS), host.delays.get(1));
        assertTrue(exit.isAwaitingFlush());

        // Execute scheduled poll timer -> triggers poll evaluation.
        host.timers.get(1).run();
        assertEquals(2, host.scripts.size());
        assertTrue(host.scripts.get(1).contains("s.id !== 1"));

        // Still pending once more, then clean.
        host.evalCallbacks.get(1).accept("0");
        assertEquals(3, host.timers.size());
        host.timers.get(2).run();
        assertEquals(3, host.scripts.size());

        host.evalCallbacks.get(2).accept("1");
        assertEquals(1, leaves.get());
        assertTrue(exit.isIdle());
    }

    @Test
    public void dirtyResultAndTimeoutTriggerConfirmationForLeaveOrStay() {
        RecordingHost host = new RecordingHost();
        PageExit exit = new PageExit(host);
        AtomicInteger leaves = new AtomicInteger();

        // Dirty path -> user confirms stay.
        exit.leave(leaves::incrementAndGet);
        host.evalCallbacks.get(0).accept("-1");
        assertTrue(exit.isConfirming());
        assertFalse(exit.isAwaitingFlush());
        assertFalse(exit.isCurrentGeneration(1));
        assertEquals(1, host.confirmStay.size());

        host.confirmStay.get(0).run();
        assertEquals(0, leaves.get());
        assertTrue(exit.isIdle());

        // Timeout path -> user confirms leave.
        exit.leave(leaves::incrementAndGet);
        host.timers.get(1).run();
        assertTrue(exit.isConfirming());
        assertEquals(2, host.confirmLeave.size());

        host.confirmLeave.get(1).run();
        assertEquals(1, leaves.get());
        assertTrue(exit.isIdle());
    }

    @Test
    public void cancelInvalidatesInFlightEvaluationPollAndConfirmCallbacks() {
        RecordingHost host = new RecordingHost();
        PageExit exit = new PageExit(host);
        AtomicInteger leaves = new AtomicInteger();

        assertFalse(exit.leaveIfIdle(null));
        exit.leave(null);
        assertTrue(exit.isIdle());

        exit.leave(leaves::incrementAndGet);
        exit.cancel();
        assertTrue(exit.isIdle());

        // Stale eval & timeout callbacks must not fire confirm or run leave.
        host.evalCallbacks.get(0).accept("1");
        host.timers.get(0).run();
        assertEquals(0, leaves.get());
        assertEquals(0, host.confirmLeave.size());

        // Cancel during confirmation also blocks stale confirmLeave.
        exit.leave(leaves::incrementAndGet);
        host.evalCallbacks.get(1).accept("-1");
        assertEquals(1, host.confirmLeave.size());
        exit.cancel();
        host.confirmLeave.get(0).run();
        assertEquals(0, leaves.get());
        assertTrue(exit.isIdle());
    }
}
