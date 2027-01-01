package elicit

import (
	"bytes"
	"encoding/json"
	"fmt"
)

// Sampling shape checks (issue #1836, design #1834).
//
// mcpx relays sampling without a model of its own, but relaying is not the
// same as not looking: a request whose messages cannot decode as sampling
// messages, or an answer that is not a CreateMessageResult, is something the
// server must hear as -32602 rather than as a question for the agent to
// puzzle over. The rules are the specification's:
//
//   - SamplingMessage.content is a single block before 2025-11-25 and a
//     single block or an array from 2025-11-25 on.
//   - A user message carrying tool_result blocks MUST contain only tool
//     results. Every tool_use must have exactly one result in the
//     next user message (2025-11-25 sampling.mdx, SMP-06).
//   - CreateMessageResult carries role and model, and its content obeys the
//     same block rules as a message's.
//   - stopReason "toolUse" and tool_use content mean nothing when the
//     request carried no tools.
//
// A model hint is not checked: hints are expressly ignorable, so a mismatch
// is not a failure.

// sampleBlock is as much of a content block as these checks need.
type sampleBlock struct {
	Type      string `json:"type"`
	ID        string `json:"id"`
	ToolUseID string `json:"toolUseId"`
}

// sampleMessage is one message of a CreateMessageRequest.
type sampleMessage struct {
	Role    string          `json:"role"`
	Content json.RawMessage `json:"content"`
}

// decodeSampleContent reads a message's or result's content as blocks.
//
// arrayOK is false for a revision that allows only a single block; an array
// there is a shape the era does not have. A block must also carry the fields
// its type requires, of the right JSON type: {"type":"text","text":42}
// decodes into a struct that never looks at text, and an answer shaped like
// that would otherwise be relayed upstream as a CreateMessageResult nobody
// sent. Block types this code does not know are left to the schema of the
// revision that introduced them.
func decodeSampleContent(raw json.RawMessage, arrayOK bool) ([]sampleBlock, error) {
	b := bytes.TrimSpace(raw)
	if len(b) == 0 || string(b) == "null" {
		return nil, fmt.Errorf("content is missing")
	}
	if b[0] == '[' {
		if !arrayOK {
			return nil, fmt.Errorf("content is an array, which this revision does not allow")
		}
		var raws []json.RawMessage
		if err := json.Unmarshal(b, &raws); err != nil {
			return nil, fmt.Errorf("content is not a list of content blocks: %w", err)
		}
		if len(raws) == 0 {
			return nil, fmt.Errorf("content is an empty list")
		}
		blocks := make([]sampleBlock, 0, len(raws))
		for _, r := range raws {
			blk, err := decodeSampleBlock(r)
			if err != nil {
				return nil, err
			}
			blocks = append(blocks, blk)
		}
		return blocks, nil
	}
	if b[0] != '{' {
		return nil, fmt.Errorf("content is neither a content block nor a list of them")
	}
	blk, err := decodeSampleBlock(b)
	if err != nil {
		return nil, err
	}
	return []sampleBlock{blk}, nil
}

func decodeSampleBlock(raw json.RawMessage) (sampleBlock, error) {
	var blk sampleBlock
	if err := json.Unmarshal(raw, &blk); err != nil {
		return blk, fmt.Errorf("content is not a content block: %w", err)
	}
	if err := validateSampleBlockFields(raw, blk.Type); err != nil {
		return blk, err
	}
	return blk, nil
}

// validateSampleBlockFields checks the fields a block's type requires: a
// text block's text, an image or audio block's data and mimeType, a
// tool_use block's name and object input, a tool_result block's content
// list when it carries one. Type mismatches fail the decode into the typed
// field, which is the point: presence in the JSON is not presence of a
// string.
func validateSampleBlockFields(raw json.RawMessage, typ string) error {
	switch typ {
	case "":
		return fmt.Errorf("a content block carries no type")
	case "text":
		var b struct {
			Text *string `json:"text"`
		}
		if err := json.Unmarshal(raw, &b); err != nil {
			return fmt.Errorf("a text block's text is not a string: %w", err)
		}
		if b.Text == nil {
			return fmt.Errorf("a text block carries no text")
		}
	case "image", "audio":
		var b struct {
			Data     *string `json:"data"`
			MimeType *string `json:"mimeType"`
		}
		if err := json.Unmarshal(raw, &b); err != nil {
			return fmt.Errorf("an %s block's data or mimeType is not a string: %w", typ, err)
		}
		if b.Data == nil || b.MimeType == nil {
			return fmt.Errorf("an %s block must carry data and mimeType", typ)
		}
	case "tool_use":
		var b struct {
			Name  *string         `json:"name"`
			Input json.RawMessage `json:"input"`
		}
		if err := json.Unmarshal(raw, &b); err != nil {
			return fmt.Errorf("a tool_use block's name is not a string: %w", err)
		}
		if b.Name == nil || *b.Name == "" {
			return fmt.Errorf("a tool_use block carries no name")
		}
		if len(b.Input) == 0 || b.Input[0] != '{' {
			return fmt.Errorf("a tool_use block's input must be an object")
		}
	case "tool_result":
		var b struct {
			Content json.RawMessage `json:"content"`
		}
		if err := json.Unmarshal(raw, &b); err != nil {
			return fmt.Errorf("a tool_result block is malformed: %w", err)
		}
		if len(b.Content) > 0 && b.Content[0] != '[' {
			return fmt.Errorf("a tool_result block's content must be a list of blocks")
		}
	}
	return nil
}

// ValidateSampleRequest checks a CreateMessageRequest's messages against the
// era's shape. arrayOK says whether that era allows array content.
func ValidateSampleRequest(params json.RawMessage, arrayOK bool) error {
	var p struct {
		Messages []sampleMessage `json:"messages"`
	}
	if err := json.Unmarshal(params, &p); err != nil {
		return fmt.Errorf("a CreateMessageRequest must be an object with messages: %w", err)
	}
	if len(p.Messages) == 0 {
		return fmt.Errorf("a CreateMessageRequest must carry at least one message")
	}
	// Only the immediately preceding assistant turn can have outstanding
	// calls. Consume them by ID so parallel tools may return in any order.
	var pending map[string]bool
	for i, m := range p.Messages {
		if m.Role != "user" && m.Role != "assistant" {
			return fmt.Errorf("message %d has role %q, which sampling does not have", i, m.Role)
		}
		blocks, err := decodeSampleContent(m.Content, arrayOK)
		if err != nil {
			return fmt.Errorf("message %d: %w", i, err)
		}
		if len(pending) > 0 {
			if m.Role != "user" {
				return fmt.Errorf("message %d must supply the preceding tool results", i)
			}
			for _, b := range blocks {
				if b.Type != "tool_result" {
					return fmt.Errorf("message %d must contain only tool results", i)
				}
				if !pending[b.ToolUseID] {
					return fmt.Errorf("message %d has no matching unused tool call for %q", i, b.ToolUseID)
				}
				delete(pending, b.ToolUseID)
			}
			if len(pending) > 0 {
				return fmt.Errorf("message %d is missing %d tool results", i, len(pending))
			}
			continue
		}
		for _, b := range blocks {
			switch b.Type {
			case "tool_result":
				return fmt.Errorf("message %d has a tool result with no preceding tool use", i)
			case "tool_use":
				if !arrayOK || m.Role != "assistant" || b.ID == "" || pending[b.ID] {
					return fmt.Errorf("message %d has an invalid or duplicate tool use %q", i, b.ID)
				}
				if pending == nil {
					pending = make(map[string]bool)
				}
				pending[b.ID] = true
			}
		}
	}
	if len(pending) > 0 {
		return fmt.Errorf("missing results for %d tool uses at end of sampling request", len(pending))
	}
	return nil
}

// ValidateSampleResult checks an answer against CreateMessageResult's shape.
//
// arrayOK is the era's content rule. tools says whether the request carried
// tools: without them a toolUse stop reason or tool_use content is an answer
// to something that was never asked.
func ValidateSampleResult(content json.RawMessage, arrayOK, tools bool) error {
	b := bytes.TrimSpace(content)
	if len(b) == 0 || string(b) == "null" {
		return fmt.Errorf("a sampling answer must be a CreateMessageResult, not null")
	}
	var r struct {
		Role       *string         `json:"role"`
		Model      *string         `json:"model"`
		Content    json.RawMessage `json:"content"`
		StopReason string          `json:"stopReason"`
	}
	if err := json.Unmarshal(b, &r); err != nil {
		return fmt.Errorf("a sampling answer must be a CreateMessageResult: %w", err)
	}
	if r.Role == nil {
		return fmt.Errorf("a sampling answer must carry a role")
	}
	if *r.Role != "assistant" {
		return fmt.Errorf("a sampling answer must carry role %q, got %q", "assistant", *r.Role)
	}
	if r.Model == nil || *r.Model == "" {
		return fmt.Errorf("a sampling answer must carry a model")
	}
	blocks, err := decodeSampleContent(r.Content, arrayOK)
	if err != nil {
		return fmt.Errorf("a sampling answer: %w", err)
	}
	// Stop reasons are revision-extensible, so leave unrecognized values to
	// the revision that introduced them. Only toolUse needs this cross-field
	// check against whether the request carried tools.
	if !tools {
		if r.StopReason == "toolUse" {
			return fmt.Errorf("a sampling answer stopped for tool use, but the request carried no tools")
		}
		for _, blk := range blocks {
			if blk.Type == "tool_use" {
				return fmt.Errorf("a sampling answer carries tool_use content, but the request carried no tools")
			}
		}
	}
	return nil
}

// SamplingInvalidParams is a sampling exchange whose shape the era does not
// allow. It carries JSON-RPC Invalid Params (-32602), the InvalidParamsError
// precedent: the caller sent something wrong, which is a protocol error.
type SamplingInvalidParams struct {
	Err error
}

func (e *SamplingInvalidParams) Error() string { return "Invalid params: " + e.Err.Error() }

func (e *SamplingInvalidParams) Unwrap() error { return e.Err }

// RPCCode is the JSON-RPC error code this failure stands for.
func (e *SamplingInvalidParams) RPCCode() int { return -32602 }
