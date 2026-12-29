package today.developing.id.launchpad;

import org.junit.Test;

import java.util.ArrayList;
import java.util.List;
import java.util.function.Consumer;

import static org.junit.Assert.*;

public class PageExit0048zTest {
    private static final class FakeHost implements PageExit.Host {
        final List<String> scripts = new ArrayList<>();
        final List<Consumer<String>> evalCallbacks = new ArrayList<>();
        final List<Integer> delays = new ArrayList<>();
        final List<Runnable> timers = new ArrayList<>();
        Runnable confirmLeave;
        Runnable confirmStay;
        int confirmCalls;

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
            confirmCalls++;
            confirmLeave = leave;
            confirmStay = stay;
        }
    }

    @Test
    public void classifiesResultsAndBuildsGenerationTaggedScripts() {
        assertEquals(8000, PageExit.FLUSH_TIMEOUT_MS);
        assertEquals(100, PageExit.POLL_INTERVAL_MS);
        assertEquals(80, PageExit.maxPollAttempts());

        assertTrue(PageExit.isCleanResult("1"));
        assertFalse(PageExit.isCleanResult("0"));
        assertTrue(PageExit.isPendingResult("0"));
        assertFalse(PageExit.isPendingResult("1"));
        assertTrue(PageExit.isDirtyOrErrorResult("-1"));
        assertTrue(PageExit.isDirtyOrErrorResult("null"));
        assertTrue(PageExit.isDirtyOrErrorResult(null));
        assertFalse(PageExit.isDirtyOrErrorResult("1"));
        assertFalse(PageExit.isDirtyOrErrorResult("0"));

        assertTrue(PageExit.buildStartScript(7).contains("id:7"));
        assertTrue(PageExit.buildPollScript(7).contains("s.id !== 7"));
        assertThrows(NullPointerException.class, () -> new PageExit(null));
    }

    @Test
    public void cleanFlushPollsThenExecutesActionOnceAndIgnoresDuplicateLeave() {
        FakeHost host = new FakeHost();
        PageExit exit = new PageExit(host);
        int[] left = new int[]{0};

        assertTrue(exit.isIdle());
        assertTrue(exit.canStartLeave());
        assertFalse(exit.leaveIfIdle(null));
        assertTrue(exit.leaveIfIdle(() -> left[0]++));
        assertFalse(exit.leaveIfIdle(() -> left[0]++));

        assertTrue(exit.isPending());
        assertTrue(exit.isAwaitingFlush());
        assertFalse(exit.isConfirming());
        assertTrue(exit.isCurrentGeneration(exit.generation()));
        assertEquals(1, host.scripts.size());
        assertEquals(Integer.valueOf(PageExit.FLUSH_TIMEOUT_MS), host.delays.get(0));

        // Initial check returns pending ("0") -> schedules a 100ms poll.
        host.evalCallbacks.get(0).accept("0");
        assertEquals(2, host.timers.size());
        assertEquals(Integer.valueOf(PageExit.POLL_INTERVAL_MS), host.delays.get(1));
        assertEquals(0, left[0]);

        // Run poll timer -> evaluates poll script -> returns clean ("1") -> runs action.
        host.timers.get(1).run();
        assertEquals(2, host.scripts.size());
        host.evalCallbacks.get(1).accept("1");
        assertEquals(1, left[0]);
        assertTrue(exit.isIdle());

        // Late timeout firing from the completed generation is ignored.
        host.timers.get(0).run();
        assertEquals(0, host.confirmCalls);
        assertEquals(1, left[0]);
    }

    @Test
    public void timeoutTriggersConfirmationAndStayCancelsLeave() {
        FakeHost host = new FakeHost();
        PageExit exit = new PageExit(host);
        int[] left = new int[]{0};

        exit.leave(() -> left[0]++);
        host.timers.get(0).run();
        assertEquals(1, host.confirmCalls);
        assertTrue(exit.isConfirming());
        assertFalse(exit.isAwaitingFlush());

        // User chooses to stay -> returns to idle without running action.
        host.confirmStay.run();
        assertEquals(0, left[0]);
        assertTrue(exit.isIdle());
    }
}
