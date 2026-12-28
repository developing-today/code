package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Deque;
import java.util.List;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.Consumer;

public final class PageExit1040zTest {

    private static final class FakeHost implements PageExit.Host {
        final List<String> scripts = new ArrayList<>();
        final Deque<Consumer<String>> evalCallbacks = new ArrayDeque<>();
        final Deque<Runnable> delayedTasks = new ArrayDeque<>();
        final List<Integer> delays = new ArrayList<>();
        Runnable confirmLeave;
        Runnable confirmStay;
        int confirmCalls;

        @Override
        public void evaluate(String script, Consumer<String> result) {
            scripts.add(script);
            evalCallbacks.addLast(result);
        }

        @Override
        public void later(int delayMillis, Runnable task) {
            delays.add(delayMillis);
            delayedTasks.addLast(task);
        }

        @Override
        public void confirm(Runnable leave, Runnable stay) {
            confirmCalls++;
            confirmLeave = leave;
            confirmStay = stay;
        }
    }

    @Test
    public void staticPredicatesAndScriptsReflectProtocol() {
        assertTrue(PageExit.isCleanResult("1"));
        assertFalse(PageExit.isCleanResult("0"));
        assertTrue(PageExit.isPendingResult("0"));
        assertFalse(PageExit.isPendingResult("-1"));
        assertTrue(PageExit.isDirtyOrErrorResult("-1"));
        assertTrue(PageExit.isDirtyOrErrorResult(null));
        assertFalse(PageExit.isDirtyOrErrorResult("1"));
        assertFalse(PageExit.isDirtyOrErrorResult("0"));

        assertEquals(PageExit.FLUSH_TIMEOUT_MS / PageExit.POLL_INTERVAL_MS, PageExit.maxPollAttempts());
        assertTrue(PageExit.buildStartScript(7).contains("id:7"));
        assertTrue(PageExit.buildPollScript(7).contains("s.id !== 7"));
    }

    @Test
    public void cleanResultLeavesImmediatelyAndResetsToIdle() {
        FakeHost host = new FakeHost();
        PageExit exit = new PageExit(host);
        AtomicInteger leaves = new AtomicInteger();

        assertTrue(exit.isIdle());
        assertTrue(exit.canStartLeave());
        assertTrue(exit.leaveIfIdle(leaves::incrementAndGet));
        assertFalse(exit.leaveIfIdle(leaves::incrementAndGet));
        assertTrue(exit.isPending());
        assertTrue(exit.isAwaitingFlush());
        assertTrue(exit.isCurrentGeneration(1));

        host.evalCallbacks.removeFirst().accept("1");
        assertEquals(1, leaves.get());
        assertTrue(exit.isIdle());
        assertEquals(0, host.confirmCalls);

        // Late timeout callback from generation 1 must be ignored.
        host.delayedTasks.removeFirst().run();
        assertEquals(1, leaves.get());
        assertEquals(0, host.confirmCalls);
    }

    @Test
    public void pendingResultPollsUntilCleanAndHonorsCancel() {
        FakeHost host = new FakeHost();
        PageExit exit = new PageExit(host);
        AtomicInteger leaves = new AtomicInteger();

        exit.leave(leaves::incrementAndGet);
        assertEquals(Integer.valueOf(PageExit.FLUSH_TIMEOUT_MS), host.delays.get(0));

        // Initial check returns pending ("0"), scheduling a 100ms poll.
        host.evalCallbacks.removeFirst().accept("0");
        assertEquals(Integer.valueOf(PageExit.POLL_INTERVAL_MS), host.delays.get(1));
        assertTrue(exit.isAwaitingFlush());

        // Trigger the poll task and return clean ("1").
        Runnable timeoutTask = host.delayedTasks.removeFirst();
        Runnable pollTask = host.delayedTasks.removeFirst();
        pollTask.run();
        assertEquals(2, host.scripts.size());
        host.evalCallbacks.removeFirst().accept("1");

        assertEquals(1, leaves.get());
        assertTrue(exit.isIdle());
        timeoutTask.run();
        assertEquals(0, host.confirmCalls);
    }

    @Test
    public void dirtyResultPromptsConfirmationAndSupportsStayOrLeave() {
        FakeHost host = new FakeHost();
        PageExit exit = new PageExit(host);
        AtomicInteger leaves = new AtomicInteger();

        exit.leave(leaves::incrementAndGet);
        host.evalCallbacks.removeFirst().accept("-1");
        assertEquals(1, host.confirmCalls);
        assertTrue(exit.isConfirming());
        assertFalse(exit.isAwaitingFlush());

        // Choosing "stay" returns to idle without invoking the leave action.
        host.confirmStay.run();
        assertEquals(0, leaves.get());
        assertTrue(exit.isIdle());

        // A new attempt can confirm and leave.
        assertTrue(exit.leaveIfIdle(leaves::incrementAndGet));
        host.evalCallbacks.removeFirst().accept("null");
        assertEquals(2, host.confirmCalls);
        host.confirmLeave.run();
        assertEquals(1, leaves.get());
        assertTrue(exit.isIdle());
    }

    @Test
    public void cancelInvalidatesInFlightGeneration() {
        FakeHost host = new FakeHost();
        PageExit exit = new PageExit(host);
        AtomicInteger leaves = new AtomicInteger();

        exit.leave(leaves::incrementAndGet);
        int gen = exit.generation();
        assertTrue(exit.isCurrentGeneration(gen));

        exit.cancel();
        assertTrue(exit.isIdle());
        assertFalse(exit.isCurrentGeneration(gen));

        host.evalCallbacks.removeFirst().accept("1");
        assertEquals(0, leaves.get());
    }
}
