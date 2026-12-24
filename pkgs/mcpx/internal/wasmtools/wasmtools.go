// Package wasmtools is the #1970 spike: a WebAssembly module hosted by
// wazero as an mcpx tool source (Approach B — a core-WASM .wasm module
// as a tool source).
//
// Capability model: the host grants imports, the guest can reach
// nothing else. This package instantiates NO WASI at all, so a guest
// gets no filesystem, no network, no clock and no environment by
// default; the only imports that can exist are the ones named in the
// grant set passed to Load (today: "log"). A guest that imports
// anything ungranted fails to instantiate — deny-by-default is a
// property of the loader, not a check inside the guest.
//
// Log retention is bounded to 1 MiB of payload bytes, 1,024 lines (empty
// lines count), and 64 KiB per line. Oversized lines are dropped. When a
// valid line would exceed an aggregate bound, oldest lines are evicted
// until it fits. Each dropped or evicted line increments
// Source.DroppedLogLines; Logs returns an ordered, defensive, non-draining
// snapshot of the retained lines.
//
// Guest ABI (core WASM, shaped so a component-model ABI can replace it
// underneath later, per #1970 Approach C):
//
//	exports: memory
//	         mcpx_input_ptr() i32   — host writes [name][argsJSON] here
//	         mcpx_output_ptr() i32  — guest writes result JSON here
//	         mcpx_list_tools() i32  — returns byte length of the JSON
//	                                  tool list ([mcpclient.Tool])
//	         mcpx_call_tool(nameLen, argsLen i32) i32
//	                                — returns byte length of the JSON
//	                                  result for that call
//	imports: "mcpx"."log"(ptr, len) — only when "log" is granted
//
// The method shapes deliberately mirror mcpclient.Client
// (ListTools(ctx) ([]Tool, error); CallTool(ctx, name, args)
// (json.RawMessage, error), internal/mcpclient/client.go) so a WASM
// source can sit behind the same surface as the stdio/HTTP transports
// once the tool-source interface tracked by #1885 (child #83) lands.
// Today there is no such registration point — upstreams are concrete
// transports in internal/mcpclient and internal/adapter — so this
// package is a standalone spike, not a fifth composition path.
package wasmtools

import (
	"context"
	"encoding/json"
	"fmt"
	"sync"

	"github.com/tetratelabs/wazero"
	"github.com/tetratelabs/wazero/api"

	"github.com/developing-today/code/pkgs/mcpx/internal/defaults"
	"github.com/developing-today/code/pkgs/mcpx/internal/mcpclient"
)

// GrantLog is the host capability that lets a guest write one log line
// per call through the host (collected on Source.Logs).
const GrantLog = "log"

const (
	inputPtrFn  = "mcpx_input_ptr"
	outputPtrFn = "mcpx_output_ptr"
	listFn      = "mcpx_list_tools"
	callFn      = "mcpx_call_tool"
	maxMsg      = 1 << 20
	maxLogBytes = 1 << 20
	maxLogLines = 1024
)

type guestFunctionSignature struct {
	name    string
	params  []api.ValueType
	results []api.ValueType
}

var requiredGuestFunctionSignatures = []guestFunctionSignature{
	{name: inputPtrFn, results: []api.ValueType{api.ValueTypeI32}},
	{name: outputPtrFn, results: []api.ValueType{api.ValueTypeI32}},
	{name: listFn, results: []api.ValueType{api.ValueTypeI32}},
	{name: callFn, params: []api.ValueType{api.ValueTypeI32, api.ValueTypeI32}, results: []api.ValueType{api.ValueTypeI32}},
}

// GuestSignatureError reports a required guest export whose WebAssembly
// signature does not match the mcpx guest ABI.
type GuestSignatureError struct {
	Function    string
	Params      []api.ValueType
	Results     []api.ValueType
	WantParams  []api.ValueType
	WantResults []api.ValueType
}

func (e *GuestSignatureError) Error() string {
	return fmt.Sprintf("wasmtools: guest export %s has signature params=%v results=%v; want params=%v results=%v",
		e.Function, e.Params, e.Results, e.WantParams, e.WantResults)
}

func sameValueTypes(got, want []api.ValueType) bool {
	if len(got) != len(want) {
		return false
	}
	for i := range got {
		if got[i] != want[i] {
			return false
		}
	}
	return true
}

// maxLogLineSize bounds one log line a guest may hand the host; it is
// declared with the defaults (wasm.logLineSize), not here.
var maxLogLineSize = int(defaults.WasmLogLineSize)

// Source is one instantiated WASM tool source.
type Source struct {
	rt              wazero.Runtime
	mod             api.Module
	logMu           sync.RWMutex
	logs            []string
	logBytes        int
	droppedLogLines uint64
}

// Load instantiates src (a core-WASM binary) granting exactly the
// named host capabilities. Any import the guest declares beyond the
// grant set — WASI included — makes Load fail.
func Load(ctx context.Context, src []byte, grants ...string) (*Source, error) {
	s := &Source{}
	rt := wazero.NewRuntimeWithConfig(ctx, wazero.NewRuntimeConfig().WithCloseOnContextDone(true))
	s.rt = rt

	granted := map[string]bool{}
	for _, g := range grants {
		granted[g] = true
	}
	host := rt.NewHostModuleBuilder("mcpx")
	if granted[GrantLog] {
		host.NewFunctionBuilder().WithFunc(func(_ context.Context, m api.Module, ptr, length uint32) {
			if length > uint32(maxLogLineSize) {
				s.dropLogLine()
				return
			}
			if _, ok := m.ExportedMemoryDefinitions()["memory"]; !ok {
				return
			}
			b, ok := m.Memory().Read(ptr, length)
			if ok {
				s.appendLog(b)
			}
		}).Export("log")
	}
	if _, err := host.Instantiate(ctx); err != nil {
		_ = rt.Close(ctx)
		return nil, fmt.Errorf("wasmtools: instantiate host: %w", err)
	}

	mod, err := rt.Instantiate(ctx, src)
	if err != nil {
		_ = rt.Close(ctx)
		return nil, fmt.Errorf("wasmtools: instantiate guest (ungranted import?): %w", err)
	}
	if _, ok := mod.ExportedMemoryDefinitions()["memory"]; !ok {
		_ = rt.Close(ctx)
		return nil, fmt.Errorf("wasmtools: guest does not export memory")
	}
	for _, expected := range requiredGuestFunctionSignatures {
		fn := mod.ExportedFunction(expected.name)
		if fn == nil {
			_ = rt.Close(ctx)
			return nil, fmt.Errorf("wasmtools: guest does not export %s", expected.name)
		}
		definition := fn.Definition()
		params, results := definition.ParamTypes(), definition.ResultTypes()
		if !sameValueTypes(params, expected.params) || !sameValueTypes(results, expected.results) {
			_ = rt.Close(ctx)
			return nil, &GuestSignatureError{
				Function:    expected.name,
				Params:      append([]api.ValueType(nil), params...),
				Results:     append([]api.ValueType(nil), results...),
				WantParams:  append([]api.ValueType(nil), expected.params...),
				WantResults: append([]api.ValueType(nil), expected.results...),
			}
		}
	}
	s.mod = mod
	return s, nil
}

// Close releases the runtime and every module in it.
func (s *Source) Close(ctx context.Context) error { return s.rt.Close(ctx) }

// Logs returns a defensive, ordered, non-draining snapshot of the retained
// lines the guest wrote through the granted "log" capability.
func (s *Source) Logs() []string {
	s.logMu.RLock()
	defer s.logMu.RUnlock()
	return append([]string(nil), s.logs...)
}

// DroppedLogLines returns the cumulative number of log lines that were
// dropped because they exceeded the per-line limit or evicted to keep the
// retained logs within an aggregate limit.
func (s *Source) DroppedLogLines() uint64 {
	s.logMu.RLock()
	defer s.logMu.RUnlock()
	return s.droppedLogLines
}

// appendLog retains one guest log line while enforcing the byte and line
// bounds. It checks the byte slice length before converting it to a string,
// and is separate from the WASM callback so retention can be tested without
// repeatedly invoking a guest.
func (s *Source) appendLog(line []byte) {
	if len(line) > maxLogLineSize {
		s.dropLogLine()
		return
	}
	s.retainLog(string(line))
}

func (s *Source) dropLogLine() {
	s.logMu.Lock()
	s.droppedLogLines++
	s.logMu.Unlock()
}

func (s *Source) retainLog(line string) {
	s.logMu.Lock()
	defer s.logMu.Unlock()

	for len(s.logs) >= maxLogLines || s.logBytes+len(line) > maxLogBytes {
		s.logBytes -= len(s.logs[0])
		copy(s.logs, s.logs[1:])
		s.logs[len(s.logs)-1] = ""
		s.logs = s.logs[:len(s.logs)-1]
		s.droppedLogLines++
	}
	s.logs = append(s.logs, line)
	s.logBytes += len(line)
}

func (s *Source) readOutput(ctx context.Context, length uint64) ([]byte, error) {
	if length > maxMsg {
		return nil, fmt.Errorf("wasmtools: guest returned %d bytes, over the %d cap", length, maxMsg)
	}
	res, err := s.mod.ExportedFunction(outputPtrFn).Call(ctx)
	if err != nil {
		return nil, err
	}
	b, ok := s.mod.Memory().Read(uint32(res[0]), uint32(length))
	if !ok {
		return nil, fmt.Errorf("wasmtools: guest output out of memory bounds")
	}
	return append([]byte(nil), b...), nil
}

// ListTools returns the guest's tool list.
func (s *Source) ListTools(ctx context.Context) ([]mcpclient.Tool, error) {
	res, err := s.mod.ExportedFunction(listFn).Call(ctx)
	if err != nil {
		return nil, fmt.Errorf("wasmtools: list_tools: %w", err)
	}
	raw, err := s.readOutput(ctx, res[0])
	if err != nil {
		return nil, err
	}
	var tools []mcpclient.Tool
	if err := json.Unmarshal(raw, &tools); err != nil {
		return nil, fmt.Errorf("wasmtools: parse tool list: %w", err)
	}
	return tools, nil
}

// CallTool invokes one tool on the guest and returns its raw JSON result.
func (s *Source) CallTool(ctx context.Context, name string, args any) (json.RawMessage, error) {
	argsJSON, err := json.Marshal(args)
	if err != nil {
		return nil, err
	}
	res, err := s.mod.ExportedFunction(inputPtrFn).Call(ctx)
	if err != nil {
		return nil, err
	}
	ptr := uint32(res[0])
	mem := s.mod.Memory()
	if !mem.Write(ptr, []byte(name)) || !mem.Write(ptr+uint32(len(name)), argsJSON) {
		return nil, fmt.Errorf("wasmtools: call input out of memory bounds")
	}
	out, err := s.mod.ExportedFunction(callFn).Call(ctx, uint64(uint32(len(name))), uint64(uint32(len(argsJSON))))
	if err != nil {
		return nil, fmt.Errorf("wasmtools: call_tool: %w", err)
	}
	return s.readOutput(ctx, out[0])
}
