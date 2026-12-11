package preflight_test

import (
	"context"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/preflight"
)

// fakeSyntaxRuntime writes an executable standing in for a runtime's
// parser. It is the oracle for these tests: it records its arguments and
// stdin, and answers from the program's contents. A program containing
// BAD is a syntax error (with the stack frames and version footer a real
// Node prints), OLD makes it answer the "cannot strip types" status, and
// SLOW makes it outlive any short timeout. Anything else parses.
func fakeSyntaxRuntime(t *testing.T, dir, name string) (bin, argsFile, stdinFile string) {
	t.Helper()
	bin = filepath.Join(dir, name)
	argsFile = filepath.Join(dir, name+".args")
	stdinFile = filepath.Join(dir, name+".stdin")
	script := "#!/bin/sh\n" +
		"printf '%s\\n' \"$@\" > '" + argsFile + "'\n" +
		"for a in \"$@\"; do last=\"$a\"; done\n" +
		"if [ \"$last\" = - ]; then cat > '" + stdinFile + "'; src='" + stdinFile + "'; else src=\"$last\"; fi\n" +
		"if grep -q SLOW \"$src\"; then sleep 5; fi\n" +
		"if grep -q OLD \"$src\"; then echo 'cannot strip' >&2; exit 3; fi\n" +
		"if grep -q BAD \"$src\"; then\n" +
		"  printf '%s:1\\nconst BAD = ;\\n      ^\\n\\nSyntaxError: Unexpected token\\n    at wrapSafe (node:internal/x:1:1)\\n\\nNode.js v99.0.0\\n' \"$src\" >&2\n" +
		"  exit 1\n" +
		"fi\n" +
		"exit 0\n"
	if err := os.WriteFile(bin, []byte(script), 0o755); err != nil {
		t.Fatal(err)
	}
	return bin, argsFile, stdinFile
}

func writeProgram(t *testing.T, dir, name, body string) string {
	t.Helper()
	p := filepath.Join(dir, name)
	if err := os.WriteFile(p, []byte(body), 0o644); err != nil {
		t.Fatal(err)
	}
	return p
}

func TestSyntaxCheckAsksEachRuntimesOwnParser(t *testing.T) {
	dir := t.TempDir()
	entry := writeProgram(t, dir, "main.ts", "export {};\n")
	for _, tc := range []struct {
		kind      string
		wantFirst []string
		stdin     bool
	}{
		{"node", []string{"--no-warnings", "--experimental-vm-modules", "-e"}, false},
		{"bun", []string{"build", "--no-bundle", entry}, false},
		{"deno", []string{"fmt", "--no-config", "--ext", "ts", "-"}, true},
	} {
		t.Run(tc.kind, func(t *testing.T) {
			bin, argsFile, stdinFile := fakeSyntaxRuntime(t, dir, "fake-"+tc.kind)
			rep := preflight.SyntaxCheck(context.Background(), preflight.SyntaxRuntime{Kind: tc.kind, Bin: bin},
				entry, 0, dir, "fail", "warn", true)
			if len(rep.Problems) != 0 {
				t.Fatalf("a program that parses should pass: %v", rep.Problems)
			}
			got, err := os.ReadFile(argsFile)
			if err != nil {
				t.Fatal(err)
			}
			args := strings.Split(strings.TrimSpace(string(got)), "\n")
			if len(args) < len(tc.wantFirst) || strings.Join(args[:len(tc.wantFirst)], " ") != strings.Join(tc.wantFirst, " ") {
				t.Errorf("arguments = %q, want them to start %q", args, tc.wantFirst)
			}
			if tc.kind == "node" && args[len(args)-1] != entry {
				t.Errorf("node's oracle should be handed the program as its argument, got %q", args)
			}
			if tc.stdin {
				b, err := os.ReadFile(stdinFile)
				if err != nil || string(b) != "export {};\n" {
					t.Errorf("deno should parse the program from stdin, got %q (%v)", b, err)
				}
			}
		})
	}
}

// TestCompilePolicyUsesNodeCapabilityOnlyForAuto: the runtime oracle is
// decisive—Node's unsupported status requests compilation, while a parse
// error does not; off and always ignore the probe. The file extension oracle
// keeps JavaScript on the direct path in auto mode.
func TestCompilePolicyUsesNodeCapabilityOnlyForAuto(t *testing.T) {
	dir := t.TempDir()
	bin, _, _ := fakeSyntaxRuntime(t, dir, "fake-node")
	unsupported := writeProgram(t, dir, "old.ts", "OLD\n")
	nativeEnum := writeProgram(t, dir, "native-enum.ts", "enum Flavor { Vanilla };\n")
	broken := writeProgram(t, dir, "bad.ts", "BAD\n")
	plainJS := writeProgram(t, dir, "plain.js", "OLD\n")
	for _, tc := range []struct {
		name  string
		mode  string
		entry string
		want  bool
	}{
		{"auto unsupported TypeScript", "auto", unsupported, true},
		{"auto native non-erasable TypeScript", "auto", nativeEnum, false},
		{"auto syntax error", "auto", broken, false},
		{"auto JavaScript", "auto", plainJS, false},
		{"off unsupported TypeScript", "off", unsupported, false},
		{"always JavaScript", "always", plainJS, true},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got, err := preflight.ShouldCompile(context.Background(), tc.mode,
				preflight.SyntaxRuntime{Kind: "node", Bin: bin}, tc.entry)
			if err != nil || got != tc.want {
				t.Fatalf("ShouldCompile(%q) = %t, %v; want %t, nil", tc.mode, got, err, tc.want)
			}
		})
	}
	for _, kind := range []string{"bun", "deno"} {
		got, err := preflight.ShouldCompile(context.Background(), "auto",
			preflight.SyntaxRuntime{Kind: kind, Bin: bin}, unsupported)
		if err != nil || got {
			t.Fatalf("auto should keep %s on its direct TypeScript path: got %t, %v", kind, got, err)
		}
	}
}

// TestCompileWritesTheBundledArtifact: the fake Deno compiler records its
// output path and writes the artifact there; that file is the oracle for
// Compile's WorkRoot destination contract.
func TestCompileWritesTheBundledArtifact(t *testing.T) {
	dir := t.TempDir()
	entry := writeProgram(t, dir, "main.ts", "export const answer: number = 42;\n")
	bin := filepath.Join(dir, "deno")
	if err := os.WriteFile(bin, []byte("#!/bin/sh\n"+
		"while [ $# -gt 0 ]; do\n"+
		"  if [ \"$1\" = --output ]; then shift; out=\"$1\"; fi\n"+
		"  shift\n"+
		"done\n"+
		"printf 'bundled' > \"$out\"\n"), 0o755); err != nil {
		t.Fatal(err)
	}
	workRoot := filepath.Join(dir, "exec", "catalogue-hash")
	if err := os.MkdirAll(workRoot, 0o700); err != nil {
		t.Fatal(err)
	}
	out := filepath.Join(workRoot, "compiled.mjs")
	if err := preflight.Compile(context.Background(), bin, entry, out); err != nil {
		t.Fatal(err)
	}
	got, err := os.ReadFile(out)
	if err != nil || string(got) != "bundled" {
		t.Fatalf("compiled artifact = %q, %v; want WorkRoot artifact", got, err)
	}
}

func TestSyntaxErrorPoliciesNameTheRuntimeAndDoNotClaimATypeCheck(t *testing.T) {
	dir := t.TempDir()
	bin, _, _ := fakeSyntaxRuntime(t, dir, "fake-node")
	entry := writeProgram(t, dir, "bad.ts", "const BAD = ;\n")
	rt := preflight.SyntaxRuntime{Kind: "node", Bin: bin}

	rep := preflight.SyntaxCheck(context.Background(), rt, entry, 0, dir, "fail", "warn", true)
	err := rep.Err()
	if err == nil {
		t.Fatal("fail should make a syntax error fatal")
	}
	msg := err.Error()
	for _, want := range []string{"node cannot parse the program", "types were not checked", "Unexpected token", "--runtime deno"} {
		if !strings.Contains(msg, want) {
			t.Errorf("the refusal should contain %q:\n%s", want, msg)
		}
	}
	for _, unwanted := range []string{"does not type check", "wrapSafe", "Node.js v99"} {
		if strings.Contains(msg, unwanted) {
			t.Errorf("the refusal should not contain %q:\n%s", unwanted, msg)
		}
	}

	rep = preflight.SyntaxCheck(context.Background(), rt, entry, 0, dir, "warn", "warn", true)
	if rep.Err() != nil || len(rep.Warnings()) != 1 {
		t.Errorf("warn should report the syntax error without stopping: %v", rep.Problems)
	}
	rep = preflight.SyntaxCheck(context.Background(), rt, entry, 0, dir, "run", "warn", true)
	if len(rep.Problems) != 0 {
		t.Errorf("run should stay quiet: %v", rep.Problems)
	}
}

func TestSyntaxCheckTimeoutFollowsTheErrorPolicy(t *testing.T) {
	dir := t.TempDir()
	bin, _, _ := fakeSyntaxRuntime(t, dir, "fake-bun")
	entry := writeProgram(t, dir, "slow.ts", "// SLOW\n")
	rep := preflight.SyntaxCheck(context.Background(), preflight.SyntaxRuntime{Kind: "bun", Bin: bin},
		entry, 200*time.Millisecond, dir, "fail", "warn", true)
	if err := rep.Err(); err == nil || !strings.Contains(err.Error(), "did not finish") {
		t.Fatalf("a syntax check past its timeout should refuse under fail, got %v", rep.Problems)
	}
}

func TestSyntaxCheckUnsupportedPolicies(t *testing.T) {
	dir := t.TempDir()
	node, _, _ := fakeSyntaxRuntime(t, dir, "fake-node")
	old := writeProgram(t, dir, "old.ts", "// OLD\n")
	ok := writeProgram(t, dir, "ok.ts", "export {};\n")
	unknown := preflight.SyntaxRuntime{Kind: "", Bin: "/opt/js/qjs"}
	missing := preflight.SyntaxRuntime{Kind: "node", Bin: filepath.Join(dir, "not-installed-node")}
	oldNode := preflight.SyntaxRuntime{Kind: "node", Bin: node}

	for name, tc := range map[string]struct {
		rt    preflight.SyntaxRuntime
		entry string
	}{
		"unknown runtime":                   {unknown, ok},
		"checker not on this PATH":          {missing, ok},
		"node without stripTypeScriptTypes": {oldNode, old},
	} {
		t.Run(name, func(t *testing.T) {
			if rep := preflight.SyntaxCheck(context.Background(), tc.rt, tc.entry, 0, dir, "fail", "skip", true); len(rep.Problems) != 0 {
				t.Errorf("skip should omit the check: %v", rep.Problems)
			}
			rep := preflight.SyntaxCheck(context.Background(), tc.rt, tc.entry, 0, dir, "fail", "warn", true)
			if rep.Err() != nil || len(rep.Warnings()) != 1 || !strings.Contains(rep.Warnings()[0].What, "runs unchecked") {
				t.Errorf("warn should say the program runs unchecked, not refuse it: %v", rep.Problems)
			}
			if rep := preflight.SyntaxCheck(context.Background(), tc.rt, tc.entry, 0, dir, "fail", "warn", false); len(rep.Problems) != 0 {
				t.Errorf("a check nobody asked for should be quiet under warn: %v", rep.Problems)
			}
		})
	}

	t.Run("switch borrows deno as the parser", func(t *testing.T) {
		bin := t.TempDir()
		_, argsFile, _ := fakeSyntaxRuntime(t, bin, "deno")
		// First on PATH, ahead of any real deno; the rest of PATH stays,
		// because the fake itself needs grep and cat.
		t.Setenv("PATH", bin+string(os.PathListSeparator)+os.Getenv("PATH"))
		bad := writeProgram(t, dir, "bad.ts", "const BAD = ;\n")
		rep := preflight.SyntaxCheck(context.Background(), unknown, bad, 0, dir, "fail", "switch", true)
		err := rep.Err()
		if err == nil || !strings.Contains(err.Error(), "deno (checking for qjs) cannot parse") {
			t.Fatalf("switch should parse with deno and report it: %v", rep.Problems)
		}
		if got, _ := os.ReadFile(argsFile); !strings.HasPrefix(string(got), "fmt\n") {
			t.Errorf("switch should run deno's parser, got %q", got)
		}
	})

	t.Run("switch without deno refuses", func(t *testing.T) {
		t.Setenv("PATH", t.TempDir())
		rep := preflight.SyntaxCheck(context.Background(), unknown, ok, 0, dir, "fail", "switch", true)
		if err := rep.Err(); err == nil || !strings.Contains(err.Error(), "deno is not on PATH") {
			t.Errorf("switch with no deno should refuse: %v", rep.Problems)
		}
	})
}

func TestTypeCheckWithSyntaxModeDelegatesToTheSyntaxCheck(t *testing.T) {
	dir := t.TempDir()
	bin, argsFile, _ := fakeSyntaxRuntime(t, dir, "deno-stub")
	entry := writeProgram(t, dir, "bad.ts", "const BAD = ;\n")
	rep := preflight.TypeCheckResolved(context.Background(), bin, entry, preflight.TypeCheckSyntax, 0, nil, dir)
	if err := rep.Err(); err == nil || !strings.Contains(err.Error(), "cannot parse the program") {
		t.Fatalf("syntax mode should run the syntax check, got %v", rep.Problems)
	}
	if got, _ := os.ReadFile(argsFile); strings.HasPrefix(string(got), "check") {
		t.Errorf("syntax mode must not run deno check: %q", got)
	}
}

// TestSyntaxCheckOnTheRealRuntimes runs each installed runtime's oracle on
// programs whose answer is known: an enum and a parameter property parse
// under all three (Node transforms them), a stray token parses under none,
// and a decorator is Node's alone to refuse.
func TestSyntaxCheckOnTheRealRuntimes(t *testing.T) {
	dir := t.TempDir()
	good := writeProgram(t, dir, "good.ts", "enum Color { Red }\n"+
		"class P { constructor(private x: number) {} }\n"+
		"const n: number = \"a type error is not a syntax error\";\n"+
		"await Promise.resolve();\nexport default () => [Color.Red, new P(1), n];\n")
	bad := writeProgram(t, dir, "bad.ts", "const n: number = ;\n")
	deco := writeProgram(t, dir, "deco.ts", "function dec(c: any) { return c; }\n@dec class C {}\nexport default C;\n")
	ran := 0
	for _, kind := range []string{"node", "bun", "deno"} {
		bin, err := exec.LookPath(kind)
		if err != nil {
			continue
		}
		ran++
		t.Run(kind, func(t *testing.T) {
			check := func(entry string) *preflight.Report {
				return preflight.SyntaxCheck(context.Background(), preflight.SyntaxRuntime{Kind: kind, Bin: bin},
					entry, 30*time.Second, dir, "fail", "warn", true)
			}
			if rep := check(good); len(rep.Problems) != 0 {
				if kind == "node" && len(rep.Warnings()) == 1 && strings.Contains(rep.Warnings()[0].What, "runs unchecked") {
					t.Skipf("this node cannot strip types without running: %v", rep.Problems)
				}
				t.Errorf("a program with a type error but valid syntax should parse: %v", rep.Problems)
			}
			if rep := check(bad); rep.Err() == nil {
				t.Errorf("a stray token should not parse: %v", rep.Problems)
			}
			rep := check(deco)
			if kind == "node" && rep.Err() == nil {
				t.Errorf("node cannot run a decorator, so its parser should refuse it: %v", rep.Problems)
			}
			if kind != "node" && len(rep.Problems) != 0 {
				t.Errorf("%s runs decorators, so it should parse them: %v", kind, rep.Problems)
			}
		})
	}
	if ran == 0 {
		t.Skip("no script runtime is installed")
	}
}
