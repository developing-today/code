package elicit

import (
	"errors"
	"os"
	"path/filepath"
	"testing"
)

// Oracle: the request created in the legacy WAL is visible from Pending both
// after the injected migration failure and after a later public OpenAt.
func TestOpenAtPartialMigrationFailurePreservesPendingRows(t *testing.T) {
	state := t.TempDir()
	legacy := filepath.Join(state, "logs", "elicit.db")
	if err := os.MkdirAll(filepath.Dir(legacy), 0o755); err != nil {
		t.Fatal(err)
	}
	legacyBroker, err := Open(legacy)
	if err != nil {
		t.Fatal(err)
	}
	request, err := legacyBroker.OpenRequest(Request{Session: "s1", Message: "pending question"})
	if err != nil {
		_ = legacyBroker.Close()
		t.Fatal(err)
	}
	if wal, err := os.ReadFile(legacy + "-wal"); err != nil || len(wal) == 0 {
		_ = legacyBroker.Close()
		t.Fatalf("legacy pending row is not in a WAL: err=%v len=%d", err, len(wal))
	}

	dest := StorePath(state)
	if err := os.MkdirAll(filepath.Dir(dest), 0o700); err != nil {
		_ = legacyBroker.Close()
		t.Fatal(err)
	}
	injected := errors.New("injected WAL copy failure")
	fallback, err := openAtWithMigration(dest, legacy, func(src, dst string) error {
		if err := copyFile(src, dst); err != nil {
			return err
		}
		return injected // main DB copied, WAL not copied
	})
	if err != nil {
		_ = legacyBroker.Close()
		t.Fatal(err)
	}
	if err := pendingContains(fallback, request.ID); err != nil {
		_ = fallback.Close()
		_ = legacyBroker.Close()
		t.Fatal(err)
	}
	if err := fallback.Close(); err != nil {
		_ = legacyBroker.Close()
		t.Fatal(err)
	}
	if _, err := os.Stat(dest); !os.IsNotExist(err) {
		_ = legacyBroker.Close()
		t.Fatalf("partial destination remains after fallback; err=%v", err)
	}
	if err := legacyBroker.Close(); err != nil {
		t.Fatal(err)
	}

	reopened, err := OpenAt(state, legacy)
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = reopened.Close() }()
	if err := pendingContains(reopened, request.ID); err != nil {
		t.Fatalf("pending row did not survive reopening after migration failure: %v", err)
	}
}

func pendingContains(b *Broker, id string) error {
	pending, err := b.Pending(Filter{})
	if err != nil {
		return err
	}
	for _, request := range pending {
		if request.ID == id {
			return nil
		}
	}
	return errors.New("pending request " + id + " was not recoverable")
}
