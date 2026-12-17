package preflight

import (
	"bytes"
	"context"
	"errors"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"time"
)

// SyntaxRuntime is the runtime a syntax check asks: its kind ("deno",
// "bun" or "node"; anything else cannot be asked) and its executable.
type SyntaxRuntime struct {
	Kind string
	Bin  string
}

// RuntimeKindOf guesses a runtime's kind from its executable's name, for
// callers that hold only a binary. The runner passes the declared kind
// instead, so {"kind":"deno","bin":"/opt/js"} is still Deno.
func RuntimeKindOf(bin string) string {
	base := strings.ToLower(filepath.Base(bin))
	for _, k := range []string{"deno", "bun", "node"} {
		if strings.Contains(base, k) {
			return k
		}
	}
	return ""
}

// syntaxUnsupported is the exit status the Node oracle uses to say it
// cannot parse TypeScript without running it (no module.stripTypeScriptTypes),
// as opposed to having found a syntax error.
const syntaxUnsupported = 3

// ShouldCompile reports whether a compile policy asks for a bundled
// JavaScript artifact. Auto only compiles TypeScript when Node's own syntax
// oracle says its native TypeScript support is unavailable; Bun and Deno
// already execute TypeScript directly.
func ShouldCompile(ctx context.Context, mode string, rt SyntaxRuntime, entry string) (bool, error) {
	switch mode {
	case "", "off":
		return false, nil
	case "always":
		return true, nil
	case "auto":
		switch strings.ToLower(filepath.Ext(entry)) {
		case ".ts", ".mts", ".cts", ".tsx":
		default:
			return false, nil
		}
		if rt.Kind != "node" || rt.Bin == "" {
			return false, nil
		}
		cmd := exec.CommandContext(ctx, rt.Bin, "--no-warnings", "--experimental-vm-modules", "-e", nodeSyntaxOracle, entry)
		_, err := cmd.CombinedOutput()
		if err == nil {
			return false, nil
		}
		var exitErr *exec.ExitError
		if errors.As(err, &exitErr) && exitErr.ExitCode() == syntaxUnsupported {
			return true, nil
		}
		if ctx.Err() != nil {
			return false, ctx.Err()
		}
		// A parse error is the script's own error, not a signal to compile.
		if errors.As(err, &exitErr) {
			return false, nil
		}
		return false, fmt.Errorf("probe Node TypeScript support: %w", err)
	default:
		return false, fmt.Errorf("script.compile must be off, auto or always; got %q", mode)
	}
}

// Compile bundles the already checked script into output. The destination
// belongs to the caller's existing content-addressed WorkRoot; Deno resolves
// and bundles the module graph so the selected runtime sees a self-contained
// JavaScript module.
func Compile(ctx context.Context, denoBin, entry, output string) error {
	if denoBin == "" {
		var err error
		denoBin, err = exec.LookPath("deno")
		if err != nil {
			return fmt.Errorf("script.compile needs Deno on PATH to emit JavaScript: %w", err)
		}
	}
	cmd := exec.CommandContext(ctx, denoBin, "bundle", "--platform=deno", "--output", output, entry)
	if out, err := cmd.CombinedOutput(); err != nil {
		return fmt.Errorf("compile script into WorkRoot: %w: %s", err, strings.TrimSpace(string(out)))
	}
	return nil
}

// nodeSyntaxOracle parses the program the way `node
// --experimental-transform-types` will, without running it:
// module.stripTypeScriptTypes in transform mode for a TypeScript file,
// then a vm.SourceTextModule (or, for .cjs/.cts, vm.compileFunction),
// whose construction parses and stops. `node --check` cannot be used: it
// does not strip types, so it rejects valid TypeScript.
const nodeSyntaxOracle = `const fs=require("node:fs"),m=require("node:module"),vm=require("node:vm");` +
	`const f=process.argv[1];let s=fs.readFileSync(f,"utf8");` +
	`if(/\.[cm]?tsx?$/i.test(f)){if(typeof m.stripTypeScriptTypes!=="function"){` +
	`process.stderr.write("this node cannot strip TypeScript types without running the program\n");process.exit(3)}` +
	`s=m.stripTypeScriptTypes(s,{mode:"transform",sourceUrl:f})}` +
	`if(/\.c[jt]s$/i.test(f)){vm.compileFunction(s,["exports","require","module","__filename","__dirname"],{filename:f})}` +
	`else{new vm.SourceTextModule(s,{identifier:f})}`

// syntaxCommand is the oracle for one runtime kind: a command that parses
// entry and neither runs it nor resolves its imports.
//
//   - node: nodeSyntaxOracle under --experimental-vm-modules.
//   - bun: `bun build --no-bundle`, which transpiles the one file to
//     stdout and fails on a parse error.
//   - deno: `deno fmt --no-config --ext <ext> -` with the program on
//     stdin: Deno's parser, no type checking, no network, no file
//     written. Formatting differences do not fail it; only a parse
//     error does.
//
// ok is false for a kind there is no oracle for.
func syntaxCommand(ctx context.Context, kind, bin, entry string) (cmd *exec.Cmd, stdin bool, ok bool) {
	switch kind {
	case "node":
		return exec.CommandContext(ctx, bin, "--no-warnings", "--experimental-vm-modules", "-e", nodeSyntaxOracle, entry), false, true
	case "bun":
		return exec.CommandContext(ctx, bin, "build", "--no-bundle", entry), false, true
	case "deno":
		return exec.CommandContext(ctx, bin, "fmt", "--no-config", "--ext", denoExt(entry), "-"), true, true
	}
	return nil, false, false
}

// denoExt maps an entry's extension onto one `deno fmt --ext` accepts.
func denoExt(entry string) string {
	switch strings.ToLower(filepath.Ext(entry)) {
	case ".js", ".mjs", ".cjs":
		return "js"
	case ".jsx":
		return "jsx"
	case ".tsx":
		return "tsx"
	}
	return "ts"
}

// SyntaxCheck asks the selected runtime's own parser whether it accepts
// the program, before anything runs (#1911 slice 3). It is the cheap end
// of script.check: no import is resolved and no type is checked, so it
// says nothing about whether the program type checks.
//
// The policies are script.check's: onError decides what a syntax error
// does (fail stops the run, warn reports it and runs, run stays quiet),
// and onUnsupported decides what happens on a runtime this check cannot
// ask (skip, warn, or switch, which parses with Deno while the selected
// runtime still runs the program). explicit is false only for a check a
// per-command default switched on; it silences the unsupported notice
// under warn, as it does for type checking.
func SyntaxCheck(ctx context.Context, rt SyntaxRuntime, entry string, timeout time.Duration, execDir, onError, onUnsupported string, explicit bool) *Report {
	r := &Report{}
	cctx := ctx
	if timeout > 0 {
		var cancel context.CancelFunc
		cctx, cancel = context.WithTimeout(ctx, timeout)
		defer cancel()
	}
	kind, bin := rt.Kind, rt.Bin
	name := kind
	if name == "" {
		name = filepath.Base(bin)
	}
	for attempt := 0; attempt < 2; attempt++ {
		cmd, stdin, ok := syntaxCommand(cctx, kind, bin, entry)
		var out []byte
		var err error
		unsupported := !ok
		if ok {
			cmd.Dir = execDir
			if stdin {
				src, rerr := os.ReadFile(entry)
				if rerr != nil {
					r.Add(Problem{What: "cannot read the program to check its syntax: " + rerr.Error(), Where: "script.check", Fatal: true})
					return r
				}
				cmd.Stdin = bytes.NewReader(src)
			}
			out, err = cmd.CombinedOutput()
			var exitErr *exec.ExitError
			switch {
			case err == nil || cctx.Err() != nil:
			case !errors.As(err, &exitErr):
				// The checker never ran (not on this PATH, as with a
				// runtime a devshell will supply): that is a runtime
				// this check cannot ask, not a syntax error.
				unsupported = true
			case kind == "node" && exitErr.ExitCode() == syntaxUnsupported:
				unsupported = true
			}
		}
		if unsupported {
			switch onUnsupported {
			case "skip":
				return r
			case "switch":
				if kind == "deno" {
					return r
				}
				deno, lerr := exec.LookPath("deno")
				if lerr != nil {
					r.Add(Problem{What: "cannot use Deno to check this script's syntax because deno is not on PATH", Where: "script.checkOnUnsupported", Fatal: true})
					return r
				}
				kind, bin, name = "deno", deno, "deno (checking for "+name+")"
				continue
			default:
				if explicit {
					r.Add(Problem{
						What:  "syntax checking cannot ask " + name + " without running the program, so it runs unchecked",
						Where: "script.check",
						Fix:   "run under deno, bun or a node with module.stripTypeScriptTypes, or set script.checkOnUnsupported to switch",
					})
				}
				return r
			}
		}
		if err == nil {
			return r
		}
		if cctx.Err() != nil {
			problem := Problem{What: "syntax checking under " + name + " did not finish within " + timeout.String(), Where: "script.check", Fix: "raise the timeout, or set script.check off"}
			problem.Fatal = onError == "" || onError == "fail"
			if onError != "run" {
				r.Add(problem)
			}
			return r
		}
		if onError == "run" {
			return r
		}
		problem := Problem{
			What:  name + " cannot parse the program (a syntax check only; types were not checked):\n" + indent(trimRuntimeNoise(string(out))),
			Where: "script.check",
			Fatal: onError == "" || onError == "fail",
		}
		if kind == "node" {
			problem.Fix = "fix the syntax, or run it under a runtime that accepts it (--runtime deno)"
		}
		r.Add(problem)
		return r
	}
	return r
}

// trimRuntimeNoise drops what a parse error carries that is about the
// checker, not the program: stack frames inside the runtime and Node's
// version footer. What is left is the location, the caret and the message.
func trimRuntimeNoise(out string) string {
	var keep []string
	for _, l := range strings.Split(strings.TrimSpace(out), "\n") {
		t := strings.TrimSpace(l)
		if strings.HasPrefix(t, "at ") || strings.HasPrefix(t, "Node.js v") {
			continue
		}
		keep = append(keep, l)
	}
	return strings.TrimSpace(strings.Join(keep, "\n"))
}
