package e2e_test

// DIAGNOSTIC ONLY — lane 0640-GV for #16797, NOT FOR MERGE.
//
// TestRestartReportsAServerThatDoesNotComeBack fails deterministically
// alone (0640-FB, run 46325216991): the restart CLI run hits its attach
// timeout, the socket is never created, and the supervisor/daemon writes
// no log output. 0640-GF proved the stop-path defect in this cluster is
// an unreaped zombie that kill(pid, 0) liveness checks cannot see
// (#16312). This test re-runs the restart flow and then dumps everything
// that discriminates the spawn-path hypotheses:
//
//   - daemon info files in the state dir (pid, socket) and whether the
//     recorded pid is alive, a zombie (/proc/<pid>/stat state Z), or gone;
//   - whether the recorded socket path exists;
//   - every file in the env dir, and the tail of any *.log in it;
//   - every process whose cmdline mentions this env dir, with its
//     /proc state and parent pid;
//   - a follow-up `status` attempt and how long it takes.
//
// The job log of the run that executes this test is the evidence; the
// test itself only logs and never asserts the restart behaviour.

import (
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/daemon"
)

func gvProcState(pid int) string {
	b, err := os.ReadFile(fmt.Sprintf("/proc/%d/stat", pid))
	if err != nil {
		return "gone: " + err.Error()
	}
	// Fields after the comm in parens: state is the first of them.
	s := string(b)
	i := strings.LastIndex(s, ")")
	if i < 0 || i+2 >= len(s) {
		return "unparsable"
	}
	fields := strings.Fields(s[i+2:])
	if len(fields) < 2 {
		return "unparsable"
	}
	return "state=" + fields[0] + " ppid=" + fields[1]
}

func gvDumpDir(t *testing.T, root string) {
	t.Helper()
	_ = filepath.Walk(root, func(path string, info os.FileInfo, err error) error {
		if err != nil {
			return nil
		}
		if !info.IsDir() {
			t.Logf("GV-DIAG file %s size=%d", path, info.Size())
		}
		return nil
	})
}

func gvDumpLogs(t *testing.T, root string) {
	t.Helper()
	_ = filepath.Walk(root, func(path string, info os.FileInfo, err error) error {
		if err != nil || info.IsDir() || !strings.HasSuffix(path, ".log") {
			return nil
		}
		b, rerr := os.ReadFile(path)
		if rerr != nil {
			t.Logf("GV-DIAG log %s unreadable: %v", path, rerr)
			return nil
		}
		content := string(b)
		if len(content) > 4000 {
			content = content[len(content)-4000:]
		}
		t.Logf("GV-DIAG log %s tail:\n%s", path, content)
		return nil
	})
}

func gvScanProcs(t *testing.T, needle string) {
	t.Helper()
	entries, err := os.ReadDir("/proc")
	if err != nil {
		t.Logf("GV-DIAG /proc unreadable: %v", err)
		return
	}
	for _, entry := range entries {
		name := entry.Name()
		if len(name) == 0 || name[0] < '0' || name[0] > '9' {
			continue
		}
		var pid int
		if _, serr := fmt.Sscanf(name, "%d", &pid); serr != nil {
			continue
		}
		cmd, rerr := os.ReadFile(filepath.Join("/proc", name, "cmdline"))
		if rerr != nil {
			continue
		}
		cmdline := strings.ReplaceAll(string(cmd), "\x00", " ")
		if strings.Contains(cmdline, needle) || strings.Contains(cmdline, "mcpx") {
			t.Logf("GV-DIAG proc pid=%d %s cmd=%q", pid, gvProcState(pid), cmdline)
		}
	}
}

func TestGVRestartSpawnDiagnostic(t *testing.T) {
	e := newEnv(t, oneServer)
	e.setenv("FAKEMCP_FAIL_START=1")

	start := time.Now()
	out, err := e.try("restart", "demo")
	t.Logf("GV-DIAG restart elapsed=%s err=%v\noutput:\n%s", time.Since(start), err, out)

	stateDir := filepath.Join(e.dir, "state")
	paths := daemon.PathsAt(stateDir, filepath.Join(e.dir, "cache"))
	infos := paths.ListDaemons()
	t.Logf("GV-DIAG daemon info files: %d", len(infos))
	for _, info := range infos {
		t.Logf("GV-DIAG info pid=%d socket=%s endpoint=%s startedAt=%s", info.PID, info.Socket, info.Endpoint, info.StartedAt)
		if info.PID > 0 {
			t.Logf("GV-DIAG info pid=%d proc: %s alive(kill0)=%v", info.PID, gvProcState(info.PID), daemon.ProcessAlive(info.PID))
		}
		if info.Socket != "" {
			if _, serr := os.Stat(info.Socket); serr != nil {
				t.Logf("GV-DIAG socket %s stat: %v", info.Socket, serr)
			} else {
				t.Logf("GV-DIAG socket %s exists", info.Socket)
			}
		}
	}

	gvDumpDir(t, e.dir)
	gvDumpLogs(t, e.dir)
	gvScanProcs(t, e.dir)
	// Children of the daemon, any state: a supervisor that spawned and
	// died unreaped shows here as state Z with an empty cmdline (the
	// cmdline scan above cannot see it); no child at all means the
	// restart path never spawned one (or it was reaped).
	for _, info := range infos {
		if info.PID <= 0 {
			continue
		}
		entries, _ := os.ReadDir("/proc")
		for _, entry := range entries {
			name := entry.Name()
			if len(name) == 0 || name[0] < '0' || name[0] > '9' {
				continue
			}
			b, rerr := os.ReadFile(filepath.Join("/proc", name, "stat"))
			if rerr != nil {
				continue
			}
			s := string(b)
			i := strings.LastIndex(s, ")")
			if i < 0 {
				continue
			}
			comm := s[strings.Index(s, "(")+1 : i]
			fields := strings.Fields(s[i+2:])
			if len(fields) < 2 {
				continue
			}
			var ppid int
			fmt.Sscanf(fields[1], "%d", &ppid)
			if ppid == info.PID {
				cmd, _ := os.ReadFile(filepath.Join("/proc", name, "cmdline"))
				t.Logf("GV-DIAG daemon-child pid=%s comm=%s state=%s cmd=%q", name, comm, fields[0], strings.ReplaceAll(string(cmd), "\x00", " "))
			}
		}
	}

	sstart := time.Now()
	sout, serr := e.try("status")
	t.Logf("GV-DIAG status elapsed=%s err=%v\noutput:\n%s", time.Since(sstart), serr, sout)
	t.Logf("GV-DIAG DONE")
}
