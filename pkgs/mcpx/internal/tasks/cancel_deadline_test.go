package tasks

import (
	"context"
	"testing"
	"time"
)

func TestFinishAfterCancelDeadlineRecordsCancelledBeforeTimerCallback(t *testing.T) {
	st := New()
	st.CancelGrace = time.Hour
	release := make(chan struct{})
	task, err := st.Start(Caller("tester"), 0, func(context.Context) (any, *Fault) {
		<-release
		return "late result", nil
	})
	if err != nil {
		t.Fatal(err)
	}
	defer func() {
		select {
		case <-release:
		default:
			close(release)
		}
	}()
	if _, ok := st.CancelWithReason(task.TaskID, "grace deadline passed"); !ok {
		t.Fatal("cancel lost the task")
	}

	// Model a delayed timer callback: the deadline has elapsed, but the
	// worker completion gets the store lock before the callback does.
	st.mu.Lock()
	current := st.tasks[task.TaskID]
	if current.cancelTimer == nil || !current.cancelTimer.Stop() {
		st.mu.Unlock()
		t.Fatal("cancel grace timer was not pending")
	}
	current.cancelDeadline = time.Now().Add(-time.Second)
	st.mu.Unlock()

	close(release)
	select {
	case <-task.done:
	case <-time.After(time.Second):
		t.Fatal("task completion did not finish")
	}
	got, ok := st.Get(task.TaskID)
	if !ok || got.Status != Cancelled {
		t.Fatalf("status = %q, want %q", got.Status, Cancelled)
	}
	if got.StatusMessage != "grace deadline passed" {
		t.Fatalf("status message = %q, want cancellation reason", got.StatusMessage)
	}
}
