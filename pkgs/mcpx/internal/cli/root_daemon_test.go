package cli

import (
	"context"
	"database/sql"
	"errors"
	"io"
	"log"
	"os"
	"path/filepath"
	"sync"
	"testing"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/config"
	"github.com/developing-today/code/pkgs/mcpx/internal/daemon"
	"github.com/developing-today/code/pkgs/mcpx/internal/tasks"
)

func taskStoreDaemon(t *testing.T, dir, socketDir string) *daemon.Server {
	t.Helper()
	paths := daemon.Paths{
		State:  dir,
		Cache:  dir,
		Socket: filepath.Join(socketDir, "daemon.sock"),
		Info:   filepath.Join(dir, "daemon.json"),
	}
	srv, err := daemon.NewServer(daemon.Options{
		Config:  &config.Config{MCPServers: map[string]*config.Server{}},
		Paths:   paths,
		Version: "test",
		Logger:  log.New(io.Discard, "", 0),
	})
	if err != nil {
		t.Fatalf("NewServer: %v", err)
	}
	return srv
}

func startDaemonServe(t *testing.T, srv *daemon.Server) {
	t.Helper()
	ctx, cancel := context.WithCancel(context.Background())
	done := make(chan error, 1)
	go func() { done <- srv.Serve(ctx) }()
	t.Cleanup(func() {
		cancel()
		if err := <-done; err != nil {
			t.Errorf("daemon Serve: %v", err)
		}
	})
}

func durableTaskStatus(t *testing.T, path, id string) string {
	t.Helper()
	db, err := sql.Open("sqlite", path)
	if err != nil {
		t.Fatalf("open task database for readback: %v", err)
	}
	defer func() { _ = db.Close() }()
	var status string
	if err := db.QueryRow("SELECT status FROM tasks WHERE task_id = ?", id).Scan(&status); err != nil {
		t.Fatalf("read task status: %v", err)
	}
	return status
}

func startHeldTask(t *testing.T, store *tasks.Store) (tasks.Task, func()) {
	t.Helper()
	release := make(chan struct{})
	var releaseOnce sync.Once
	task, err := store.Start(tasks.UnboundRequestor, 0, func(context.Context) (any, *tasks.Fault) {
		<-release
		return "done", nil
	})
	if err != nil {
		t.Fatalf("start held task: %v", err)
	}
	return task, func() { releaseOnce.Do(func() { close(release) }) }
}

func waitTaskResult(t *testing.T, store *tasks.Store, id string) {
	t.Helper()
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	if _, fault, err := store.Result(ctx, id); err != nil || fault != nil {
		t.Fatalf("task result: fault=%v err=%v", fault, err)
	}
}

func TestDuplicateDaemonStartDoesNotRecoverTheActiveTaskStore(t *testing.T) {
	dir := t.TempDir()
	socketDir, err := os.MkdirTemp("", "mcpx-")
	if err != nil {
		t.Fatalf("create short socket directory: %v", err)
	}
	t.Cleanup(func() { _ = os.RemoveAll(socketDir) })
	active := taskStoreDaemon(t, dir, socketDir)
	if err := active.Listen(0); err != nil {
		t.Fatalf("active Listen: %v", err)
	}
	startDaemonServe(t, active)
	activeStore := active.TaskStore()
	t.Cleanup(func() { _ = activeStore.Close() })
	task, release := startHeldTask(t, activeStore)
	defer release()
	if got := durableTaskStatus(t, filepath.Join(dir, "tasks.db"), task.TaskID); got != tasks.Working {
		t.Fatalf("initial durable task status = %q, want %q", got, tasks.Working)
	}

	duplicate := taskStoreDaemon(t, dir, socketDir)
	app := &App{}
	err := app.bindDaemonAndOpenTaskStore(duplicate, func() error { return duplicate.Listen(0) })
	if err == nil {
		t.Fatal("duplicate Listen succeeded")
	}
	if app.daemonStore != nil {
		t.Fatal("duplicate daemon opened the shared task store before Listen refused it")
	}
	if got := durableTaskStatus(t, filepath.Join(dir, "tasks.db"), task.TaskID); got != tasks.Working {
		t.Fatalf("duplicate daemon changed durable task status to %q, want %q", got, tasks.Working)
	}

	release()
	waitTaskResult(t, activeStore, task.TaskID)
}

func TestTakeoverOpensTaskStoreAfterPredecessorTaskCompletes(t *testing.T) {
	dir := t.TempDir()
	socketDir, err := os.MkdirTemp("", "mcpx-")
	if err != nil {
		t.Fatalf("create short socket directory: %v", err)
	}
	t.Cleanup(func() { _ = os.RemoveAll(socketDir) })
	predecessor := taskStoreDaemon(t, dir, socketDir)
	if err := predecessor.Listen(0); err != nil {
		t.Fatalf("predecessor Listen: %v", err)
	}
	startDaemonServe(t, predecessor)
	predecessorStore := predecessor.TaskStore()
	t.Cleanup(func() { _ = predecessorStore.Close() })
	task, release := startHeldTask(t, predecessorStore)
	defer release()

	successor := taskStoreDaemon(t, dir, socketDir)
	app := &App{}
	err := app.bindDaemonAndOpenTaskStore(successor, func() error {
		handover, err := successor.TakeOver()
		if err != nil {
			return err
		}
		if app.daemonStore != nil {
			return errors.New("successor task store opened before takeover drain completed")
		}
		// This models a predecessor task finishing at the drain boundary:
		// the successor may not open tasks.db until takeover has returned
		// and the predecessor has been released.
		release()
		ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
		defer cancel()
		if _, fault, err := predecessorStore.Result(ctx, task.TaskID); err != nil || fault != nil {
			return errors.New("predecessor task did not complete during takeover drain")
		}
		return handover.Done()
	})
	if err != nil {
		t.Fatalf("takeover and task-store initialization: %v", err)
	}
	if app.daemonStore == nil {
		t.Fatal("successful takeover did not initialize the shared task store")
	}
	t.Cleanup(func() { _ = app.daemonStore.Close() })
	if got := durableTaskStatus(t, filepath.Join(dir, "tasks.db"), task.TaskID); got != tasks.Completed {
		t.Fatalf("successor read task status %q, want completed", got)
	}
}
