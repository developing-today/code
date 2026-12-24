package wasmtools

import (
	"context"
	_ "embed"
	"encoding/json"
	"errors"
	"strings"
	"testing"
	"time"

	"github.com/tetratelabs/wazero/api"
)

//go:embed testdata/echo.wasm
var echoWasm []byte

//go:embed testdata/greedy.wasm
var greedyWasm []byte

func TestGuestExecutionStopsOnContextCancellation(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	src, err := Load(ctx, infiniteLoopGuest(), GrantLog)
	if err != nil {
		t.Fatalf("load infinite-loop guest: %v", err)
	}

	result := make(chan error, 1)
	go func() {
		_, err := src.ListTools(ctx)
		result <- err
	}()

	// The guest logs from inside mcpx_list_tools before it enters the loop,
	// so cancellation always races a running guest rather than a pending call.
	deadline := time.After(time.Second)
	ticker := time.NewTicker(time.Millisecond)
	defer ticker.Stop()
	for len(src.Logs()) == 0 {
		select {
		case <-deadline:
			t.Fatal("guest did not enter mcpx_list_tools")
		case <-ticker.C:
		}
	}
	cancel()

	select {
	case err := <-result:
		if !errors.Is(err, context.Canceled) {
			t.Fatalf("ListTools error = %v, want context.Canceled", err)
		}
		if err := src.Close(context.Background()); err != nil {
			t.Errorf("close source: %v", err)
		}
	case <-time.After(time.Second):
		// Do not close the runtime here: before the fix, closing it cannot
		// interrupt the guest and could keep the failing test process alive.
		t.Fatal("ListTools did not stop promptly after cancellation")
	}
}

// infiniteLoopGuest logs once from mcpx_list_tools, then loops forever. The
// test uses the host log as an oracle that execution reached the loop before
// cancelling its context.
func infiniteLoopGuest() []byte {
	module := []byte{0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00}
	appendSection := func(id byte, payload []byte) {
		module = append(module, id)
		module = appendWasmU32(module, uint32(len(payload)))
		module = append(module, payload...)
	}
	appendName := func(dst []byte, name string) []byte {
		dst = appendWasmU32(dst, uint32(len(name)))
		return append(dst, name...)
	}

	// mcpx.log: (i32, i32) -> (); tool functions return i32.
	appendSection(1, []byte{
		3,
		0x60, 2, 0x7f, 0x7f, 0,
		0x60, 0, 1, 0x7f,
		0x60, 2, 0x7f, 0x7f, 1, 0x7f,
	})
	imports := []byte{1}
	imports = appendName(imports, "mcpx")
	imports = appendName(imports, "log")
	imports = append(imports, 0, 0) // function, type 0
	appendSection(2, imports)
	appendSection(3, []byte{4, 1, 1, 1, 2})
	appendSection(5, []byte{1, 0, 1}) // one memory, minimum one page

	exports := []byte{5}
	exports = appendName(exports, "memory")
	exports = append(exports, 2, 0)
	for i, name := range []string{"mcpx_input_ptr", "mcpx_output_ptr", "mcpx_list_tools", "mcpx_call_tool"} {
		exports = appendName(exports, name)
		exports = append(exports, 0, byte(i+1)) // index 0 is the imported log function
	}
	appendSection(7, exports)

	body := func(instructions ...byte) []byte {
		out := []byte{0} // no locals
		out = append(out, instructions...)
		return out
	}
	loop := body(0x41, 0, 0x41, 0, 0x10, 0, 0x03, 0x40, 0x0c, 0, 0x0b, 0x41, 0, 0x0b)
	returnZero := body(0x41, 0, 0x0b)
	codes := [][]byte{returnZero, returnZero, loop, returnZero}
	code := []byte{byte(len(codes))}
	for _, function := range codes {
		code = appendWasmU32(code, uint32(len(function)))
		code = append(code, function...)
	}
	appendSection(10, code)
	return module
}

func TestListAndCallWithGrantedLog(t *testing.T) {
	ctx := context.Background()
	src, err := Load(ctx, echoWasm, GrantLog)
	if err != nil {
		t.Fatalf("load echo with log grant: %v", err)
	}
	defer func() { _ = src.Close(ctx) }()

	tools, err := src.ListTools(ctx)
	if err != nil {
		t.Fatalf("list: %v", err)
	}
	if len(tools) != 1 || tools[0].Name != "echo" {
		t.Fatalf("tools = %+v", tools)
	}

	out, err := src.CallTool(ctx, "echo", map[string]any{"hello": "world"})
	if err != nil {
		t.Fatalf("call: %v", err)
	}
	var got struct {
		Tool      string          `json:"tool"`
		Arguments json.RawMessage `json:"arguments"`
	}
	if err := json.Unmarshal(out, &got); err != nil {
		t.Fatalf("parse result %s: %v", out, err)
	}
	if got.Tool != "echo" || !strings.Contains(string(got.Arguments), "world") {
		t.Fatalf("result = %s", out)
	}
	// The granted import worked: the guest logged the call via the host.
	if logs := src.Logs(); len(logs) != 1 || logs[0] != "echo" {
		t.Fatalf("logs = %v", logs)
	}
}

func TestSameModuleWithoutGrantIsDenied(t *testing.T) {
	ctx := context.Background()
	// echo.wasm imports mcpx.log; with no grant the loader must refuse it.
	if _, err := Load(ctx, echoWasm); err == nil {
		t.Fatal("echo.wasm loaded without the log grant; want instantiation failure")
	}
}

func TestLoadRejectsInvalidRequiredGuestSignatures(t *testing.T) {
	for _, expected := range requiredGuestFunctionSignatures {
		expected := expected
		cases := []struct {
			name   string
			mutate func(*testWasmSignature)
		}{
			{
				name: "wrong parameter count",
				mutate: func(sig *testWasmSignature) {
					if len(sig.params) == 0 {
						sig.params = []api.ValueType{api.ValueTypeI32}
					} else {
						sig.params = sig.params[:len(sig.params)-1]
					}
				},
			},
			{
				name: "wrong result count",
				mutate: func(sig *testWasmSignature) {
					if len(sig.results) == 0 {
						sig.results = []api.ValueType{api.ValueTypeI32}
					} else {
						sig.results = sig.results[:len(sig.results)-1]
					}
				},
			},
		}
		if len(expected.params) > 0 {
			cases = append(cases, struct {
				name   string
				mutate func(*testWasmSignature)
			}{
				name: "wrong parameter type",
				mutate: func(sig *testWasmSignature) {
					sig.params[0] = api.ValueTypeI64
				},
			})
		}
		if len(expected.results) > 0 {
			cases = append(cases, struct {
				name   string
				mutate func(*testWasmSignature)
			}{
				name: "wrong result type",
				mutate: func(sig *testWasmSignature) {
					sig.results[0] = api.ValueTypeI64
				},
			})
		}

		for _, tc := range cases {
			tc := tc
			t.Run(expected.name+"/"+tc.name, func(t *testing.T) {
				signatures := validTestWasmSignatures()
				invalid := signatures[expected.name]
				tc.mutate(&invalid)
				signatures[expected.name] = invalid

				_, err := Load(context.Background(), guestWithSignatures(signatures))
				var signatureErr *GuestSignatureError
				if !errors.As(err, &signatureErr) {
					t.Fatalf("Load error = %v, want GuestSignatureError", err)
				}
				if signatureErr.Function != expected.name {
					t.Fatalf("signature error function = %q, want %q", signatureErr.Function, expected.name)
				}
				if !sameValueTypes(signatureErr.WantParams, expected.params) || !sameValueTypes(signatureErr.WantResults, expected.results) {
					t.Fatalf("signature error wants params=%v results=%v, want params=%v results=%v", signatureErr.WantParams, signatureErr.WantResults, expected.params, expected.results)
				}
			})
		}
	}
}

func TestLoadRejectsGuestWithoutExportedMemory(t *testing.T) {
	_, err := Load(context.Background(), noMemoryGuest(false))
	if err == nil || !strings.Contains(err.Error(), "guest does not export memory") {
		t.Fatalf("Load error = %v, want an error naming missing memory", err)
	}
}

func TestLoadRejectsGuestWithoutExportedMemoryWhenStartCallsGrantedLog(t *testing.T) {
	_, err := Load(context.Background(), noMemoryGuest(true), GrantLog)
	if err == nil || !strings.Contains(err.Error(), "guest does not export memory") {
		t.Fatalf("Load error = %v, want an error naming missing memory", err)
	}
}

// noMemoryGuest is a tiny test fixture equivalent to a core-WASM module with
// the four required mcpx functions but no exported memory. In the second form,
// the guest imports mcpx.log and calls it from its start function, before Load
// can inspect the module. The exports all return zero; their behavior is
// irrelevant because Load must reject both modules first.
func noMemoryGuest(startCallsLog bool) []byte {
	module := []byte{0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00}
	appendSection := func(id byte, payload []byte) {
		module = append(module, id)
		module = appendWasmU32(module, uint32(len(payload)))
		module = append(module, payload...)
	}
	appendName := func(dst []byte, name string) []byte {
		dst = appendWasmU32(dst, uint32(len(name)))
		return append(dst, name...)
	}

	if startCallsLog {
		// (i32, i32) -> (), () -> i32, (i32, i32) -> i32, () -> ()
		appendSection(1, []byte{
			4,
			0x60, 2, 0x7f, 0x7f, 0,
			0x60, 0, 1, 0x7f,
			0x60, 2, 0x7f, 0x7f, 1, 0x7f,
			0x60, 0, 0,
		})
		importSection := []byte{1}
		importSection = appendName(importSection, "mcpx")
		importSection = appendName(importSection, "log")
		importSection = append(importSection, 0, 0) // function, type 0
		appendSection(2, importSection)
		appendSection(3, []byte{5, 1, 1, 1, 2, 3})
	} else {
		// () -> i32, (i32, i32) -> i32
		appendSection(1, []byte{
			2,
			0x60, 0, 1, 0x7f,
			0x60, 2, 0x7f, 0x7f, 1, 0x7f,
		})
		appendSection(3, []byte{4, 0, 0, 0, 1})
	}

	exports := []byte{4}
	for i, name := range []string{"mcpx_input_ptr", "mcpx_output_ptr", "mcpx_list_tools", "mcpx_call_tool"} {
		exports = appendName(exports, name)
		exports = append(exports, 0, byte(i)) // function export; import shifts indices below
		if startCallsLog {
			exports[len(exports)-1]++
		}
	}
	appendSection(7, exports)

	body := []byte{4, 0, 0x41, 0, 0x0b} // locals=0; i32.const 0; end
	code := []byte{4}
	if startCallsLog {
		code[0] = 5
	}
	for range 4 {
		code = append(code, body...)
	}
	if startCallsLog {
		startBody := []byte{8, 0, 0x41, 0, 0x41, 0, 0x10, 0, 0x0b} // locals=0; log(0, 0); end
		code = append(code, startBody...)
		appendSection(8, []byte{5}) // start function index, after imported log + four exports
	}
	appendSection(10, code)
	return module
}

func appendWasmU32(dst []byte, value uint32) []byte {
	for value >= 0x80 {
		dst = append(dst, byte(value)|0x80)
		value >>= 7
	}
	return append(dst, byte(value))
}

type testWasmSignature struct {
	params  []api.ValueType
	results []api.ValueType
}

func validTestWasmSignatures() map[string]testWasmSignature {
	signatures := make(map[string]testWasmSignature, len(requiredGuestFunctionSignatures))
	for _, required := range requiredGuestFunctionSignatures {
		signatures[required.name] = testWasmSignature{
			params:  append([]api.ValueType(nil), required.params...),
			results: append([]api.ValueType(nil), required.results...),
		}
	}
	return signatures
}

// guestWithSignatures constructs a minimal module with exported memory and all
// required functions. Its bodies return zero values matching each signature;
// Load's ABI validation is the behavior under test.
func guestWithSignatures(signatures map[string]testWasmSignature) []byte {
	module := []byte{0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00}
	appendSection := func(id byte, payload []byte) {
		module = append(module, id)
		module = appendWasmU32(module, uint32(len(payload)))
		module = append(module, payload...)
	}
	appendName := func(dst []byte, name string) []byte {
		dst = appendWasmU32(dst, uint32(len(name)))
		return append(dst, name...)
	}
	appendTypes := func(dst []byte, values []api.ValueType) []byte {
		dst = appendWasmU32(dst, uint32(len(values)))
		for _, value := range values {
			dst = append(dst, byte(value))
		}
		return dst
	}

	typeSection := appendWasmU32(nil, uint32(len(requiredGuestFunctionSignatures)))
	for _, required := range requiredGuestFunctionSignatures {
		sig := signatures[required.name]
		typeSection = append(typeSection, 0x60)
		typeSection = appendTypes(typeSection, sig.params)
		typeSection = appendTypes(typeSection, sig.results)
	}
	appendSection(1, typeSection)

	functionSection := appendWasmU32(nil, uint32(len(requiredGuestFunctionSignatures)))
	for i := range requiredGuestFunctionSignatures {
		functionSection = appendWasmU32(functionSection, uint32(i))
	}
	appendSection(3, functionSection)
	appendSection(5, []byte{1, 0, 1}) // one memory, minimum one page

	exports := appendWasmU32(nil, uint32(len(requiredGuestFunctionSignatures)+1))
	exports = appendName(exports, "memory")
	exports = append(exports, 2, 0) // memory export, index zero
	for i, required := range requiredGuestFunctionSignatures {
		exports = appendName(exports, required.name)
		exports = append(exports, 0)
		exports = appendWasmU32(exports, uint32(i))
	}
	appendSection(7, exports)

	code := appendWasmU32(nil, uint32(len(requiredGuestFunctionSignatures)))
	for _, required := range requiredGuestFunctionSignatures {
		body := []byte{0} // no locals
		for _, result := range signatures[required.name].results {
			switch result {
			case api.ValueTypeI32:
				body = append(body, 0x41, 0) // i32.const 0
			case api.ValueTypeI64:
				body = append(body, 0x42, 0) // i64.const 0
			default:
				panic("unsupported result type in test fixture")
			}
		}
		body = append(body, 0x0b) // end
		code = appendWasmU32(code, uint32(len(body)))
		code = append(code, body...)
	}
	appendSection(10, code)
	return module
}

func TestUngrantedCapabilityImportIsDenied(t *testing.T) {
	ctx := context.Background()
	// greedy.wasm imports mcpx.read_file, which the host never offers —
	// not even when every grantable capability is granted.
	_, err := Load(ctx, greedyWasm, GrantLog)
	if err == nil {
		t.Fatal("greedy.wasm loaded; want instantiation failure for ungranted mcpx.read_file")
	}
	if !strings.Contains(err.Error(), "read_file") {
		t.Fatalf("error should name the missing import, got: %v", err)
	}
}

func TestAppendLogDropsOverlongLine(t *testing.T) {
	src := &Source{}
	src.appendLog([]byte("kept"))
	src.appendLog([]byte(strings.Repeat("x", maxLogLineSize+1)))

	if got := src.Logs(); len(got) != 1 || got[0] != "kept" {
		t.Fatalf("logs = %v, want [kept]", got)
	}
	if got := src.DroppedLogLines(); got != 1 {
		t.Fatalf("dropped lines = %d, want 1", got)
	}
}

func TestAppendLogEvictsOldestAtLineLimitIncludingEmptyLines(t *testing.T) {
	src := &Source{}
	src.appendLog([]byte("oldest"))
	for i := 1; i < maxLogLines; i++ {
		src.appendLog([]byte(""))
	}
	src.appendLog([]byte("newest"))

	got := src.Logs()
	if len(got) != maxLogLines {
		t.Fatalf("logs = %d lines, want %d", len(got), maxLogLines)
	}
	if got[0] != "" || got[len(got)-1] != "newest" {
		t.Fatalf("first/last retained lines = %q/%q, want oldest evicted and newest retained", got[0], got[len(got)-1])
	}
	if dropped := src.DroppedLogLines(); dropped != 1 {
		t.Fatalf("dropped lines = %d, want 1", dropped)
	}
}

func TestAppendLogEvictsOldestUntilByteLimitFits(t *testing.T) {
	src := &Source{}
	line := strings.Repeat("x", 1<<10)
	src.appendLog([]byte("oldest" + strings.Repeat("x", (1<<10)-len("oldest"))))
	for i := 1; i < maxLogLines; i++ {
		src.appendLog([]byte(line))
	}
	newest := strings.Repeat("y", maxLogLineSize)
	src.appendLog([]byte(newest))

	got := src.Logs()
	evicted := maxLogLineSize / (1 << 10)
	if len(got) != maxLogLines-evicted+1 {
		t.Fatalf("logs = %d lines, want %d", len(got), maxLogLines-evicted+1)
	}
	if got[0] != line || got[len(got)-1] != newest {
		t.Fatalf("oldest/newest retained lines = %d/%d bytes, want %d/%d", len(got[0]), len(got[len(got)-1]), len(line), len(newest))
	}
	if dropped := src.DroppedLogLines(); dropped != uint64(evicted) {
		t.Fatalf("dropped lines = %d, want %d", dropped, evicted)
	}
	if src.logBytes != maxLogBytes {
		t.Fatalf("retained bytes = %d, want %d", src.logBytes, maxLogBytes)
	}
}

func TestLogsIsDefensiveAndNonDraining(t *testing.T) {
	src := &Source{}
	src.appendLog([]byte("first"))
	src.appendLog([]byte("second"))

	first := src.Logs()
	first[0] = "mutated"
	second := src.Logs()
	if len(second) != 2 || second[0] != "first" || second[1] != "second" {
		t.Fatalf("second snapshot = %v, want [first second]", second)
	}
	if dropped := src.DroppedLogLines(); dropped != 0 {
		t.Fatalf("dropped lines = %d, want 0", dropped)
	}
}
