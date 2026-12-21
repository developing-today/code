package ssh

import (
	"strings"
	"testing"

	tea "charm.land/bubbletea/v2"
)

type sizeRecorder struct {
	width  int
	height int
}

func (r *sizeRecorder) Init() tea.Cmd { return nil }
func (r *sizeRecorder) Update(msg tea.Msg) (tea.Model, tea.Cmd) {
	if size, ok := msg.(tea.WindowSizeMsg); ok {
		r.width, r.height = size.Width, size.Height
	}
	return r, nil
}
func (r *sizeRecorder) View() tea.View { return tea.NewView("rec") }

// TestLayoutBoxerRendersStackAndColumns is the oracle for the bubbleboxer
// replacement: a vertical root (1 / rest / 1 via SizeFunc) over a horizontal
// row of columns must render every leaf's content, register leaves in
// ModelMap, and forward each leaf its allocated size.
func TestLayoutBoxerRendersStackAndColumns(t *testing.T) {
	b := &layoutBoxer{}
	rec := &sizeRecorder{}
	top, err := b.CreateLeaf("upper", stringer("dream"))
	if err != nil {
		t.Fatal(err)
	}
	left, err := b.CreateLeaf("left", rec)
	if err != nil {
		t.Fatal(err)
	}
	right, err := b.CreateLeaf("right", stringer("upload"))
	if err != nil {
		t.Fatal(err)
	}
	bottom, err := b.CreateLeaf("lower", stringer("help"))
	if err != nil {
		t.Fatal(err)
	}
	b.LayoutTree = layoutNode{
		VerticalStacked: true,
		SizeFunc: func(_ layoutNode, height int) []int {
			return []int{1, height - 2, 1}
		},
		Children: []layoutNode{
			top,
			{Children: []layoutNode{left, right}},
			bottom,
		},
	}
	b.UpdateSize(tea.WindowSizeMsg{Width: 80, Height: 10})

	// Middle row is 8 high; its two columns split 80 evenly.
	if rec.width != 40 || rec.height != 8 {
		t.Fatalf("leaf allocation = %dx%d, want 40x8", rec.width, rec.height)
	}
	if _, ok := b.ModelMap["left"]; !ok {
		t.Fatal("ModelMap missing left leaf")
	}
	view := b.View()
	for _, want := range []string{"dream", "rec", "upload", "help"} {
		if !strings.Contains(view, want) {
			t.Fatalf("view missing %q:\n%s", want, view)
		}
	}
	if lines := strings.Count(strings.TrimRight(view, "\n"), "\n") + 1; lines != 10 {
		t.Fatalf("view has %d lines, want 10:\n%s", lines, view)
	}
}
