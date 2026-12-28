package today.developing.id.launchpad;

import org.junit.Test;

import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.Consumer;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

/**
 * Pure JVM unit tests for PageExit flush polling, confirmation gating,
 * cancellation generation guards, and script builders.
 */
public final class PageExit1926zTest {
    private static final class FakeHost implements PageExit.Host {
        final List<String> scripts = new ArrayList<>();
        final List<Consumer<String>> callbacks = new ArrayList<>();
        final List<Runnable> delayed = new ArrayList<>();
        Runnable confirmLeave;
        Runnable confirmStay;

        @Override
        public void evaluate(String script, Consumer<String> result) {
            scripts.add(script);
            callbacks.add(result);
        }

        @Override
        public void later(int delayMillis, Runnable task) {
            delayed.add(task);
        }

        @Override
        public void confirm(Runnable leave, Runnable stay) {
            confirmLeave = leave;
            confirmStay = stay;
        }
    }

    @Test
    public void resultPredicatesAndScriptBuildersFollowExitContract() {
        assertTrue(PageExit.isCleanResult("1"));
        assertFalse(PageExit.isCleanResult("0"));
        assertTrue(PageExit.isPendingResult("0"));
        assertTrue(PageExit.isDirtyOrErrorResult("-1"));
        assertTrue(PageExit.isDirtyOrErrorResult(null));
        assertFalse(PageExit.isDirtyOrErrorResult("1"));
        assertEquals(80, PageExit.maxPollAttempts());

        assertTrue(PageExit.buildStartScript(9).contains("id:9"));
        assertTrue(PageExit.buildPollScript(9).contains("s.id !== 9"));
    }

    @Test
    public void cleanFlushCompletesNavigationAndResetsIdleState() {
        FakeHost host = new FakeHost();
        PageExit exit = new PageExit(host);
        AtomicInteger leaves = new AtomicInteger();

        assertTrue(exit.isIdle());
        assertTrue(exit.canStartLeave());
        assertTrue(exit.leaveIfIdle(leaves::incrementAndGet));
        assertFalse(exit.leaveIfIdle(leaves::incrementAndGet));
        assertTrue(exit.isPending());
        assertTrue(exit.isAwaitingFlush());
        assertTrue(exit.isCurrentGeneration(exit.generation()));

        // Pending ("0") schedules a poll; then clean ("1") runs the leave action.
        host.callbacks.get(0).accept("0");
        assertEquals(2, host.delayed.size());
        host.delayed.get(1).run();
        assertEquals(2, host.scripts.size());
        host.callbacks.get(1).accept("1");

        assertEquals(1, leaves.get());
        assertTrue(exit.isIdle());
    }

    @Test
    public void dirtyResultOpensConfirmationAndStaleCallbacksAfterCancelAreIgnored() {
        FakeHost host = new FakeHost();
        PageExit exit = new PageExit(host);
        AtomicInteger leaves = new AtomicInteger();

        exit.leave(leaves::incrementAndGet);
        host.callbacks.get(0).accept("-1");
        assertTrue(exit.isConfirming());
        assertFalse(exit.isAwaitingFlush());

        // Choosing stay cancels without running the leave action.
        host.confirmStay.run();
        assertEquals(0, leaves.get());
        assertTrue(exit.isIdle());

        // Start a second leave, then cancel before callback arrives.
        exit.leave(leaves::incrementAndGet);
        Consumer<String> stale = host.callbacks.get(1);
        exit.cancel();
        stale.accept("1");
        assertEquals(0, leaves.get());
        assertTrue(exit.isIdle());
    }
}
