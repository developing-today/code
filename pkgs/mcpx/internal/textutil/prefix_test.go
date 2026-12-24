package textutil_test

import (
	"testing"

	"github.com/developing-today/code/pkgs/mcpx/internal/textutil"
)

// Oracle: literal complete-rune prefixes within a byte budget. Invalid input is
// deliberately not repaired; this helper preserves boundaries, not validity.
func TestPrefixBytes(t *testing.T) {
	for _, tc := range []struct {
		name  string
		text  string
		limit int
		want  string
	}{
		{"ascii", "abcdef", 3, "abc"},
		{"short", "abc", 10, "abc"},
		{"two-byte-crossing", "aéb", 2, "a"},
		{"two-byte-exact", "aéb", 3, "aé"},
		{"three-byte-crossing", "a—b", 3, "a"},
		{"four-byte-crossing", "a𝄞b", 4, "a"},
		{"no-room", "é", 1, ""},
		{"zero", "abc", 0, ""},
		{"negative", "abc", -1, ""},
		{"invalid-not-repaired", "a\xffb", 10, "a\xffb"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got := textutil.PrefixBytes(tc.text, tc.limit); got != tc.want {
				t.Fatalf("got %q; want %q", got, tc.want)
			}
		})
	}
}
