package ssh

import (
	tea "charm.land/bubbletea/v2"
	"charm.land/lipgloss/v2"
)

// layoutNode is one node of the SSH TUI layout tree: either a leaf holding
// the tea.Model registered under addr, or a stack of child nodes. It replaces
// the subset of github.com/treilik/bubbleboxer this package used; bubbleboxer
// has no bubbletea v2 release, and the v2 migration (#17343) cannot keep it.
type layoutNode struct {
	VerticalStacked bool
	SizeFunc        func(layoutNode, int) []int
	Children        []layoutNode

	addr string
}

// layoutBoxer owns the leaf models by address and renders the layout tree.
type layoutBoxer struct {
	ModelMap   map[string]tea.Model
	LayoutTree layoutNode

	width  int
	height int
}

// CreateLeaf registers model under addr and returns its leaf node.
func (b *layoutBoxer) CreateLeaf(addr string, model tea.Model) (layoutNode, error) {
	if b.ModelMap == nil {
		b.ModelMap = make(map[string]tea.Model)
	}
	b.ModelMap[addr] = model
	return layoutNode{addr: addr}, nil
}

// childSizes returns the (width, height) allocated to each child of n given
// the node's own allocation. A SizeFunc partitions the stacking axis;
// without one the axis is split evenly.
func (n layoutNode) childSizes(width, height int) [][2]int {
	count := len(n.Children)
	sizes := make([][2]int, count)
	if count == 0 {
		return sizes
	}
	axis := width
	if n.VerticalStacked {
		axis = height
	}
	parts := make([]int, count)
	if n.SizeFunc != nil {
		copy(parts, n.SizeFunc(n, axis))
	} else {
		for i := range parts {
			parts[i] = axis / count
			if i < axis%count {
				parts[i]++
			}
		}
	}
	for i := range sizes {
		if n.VerticalStacked {
			sizes[i] = [2]int{width, parts[i]}
		} else {
			sizes[i] = [2]int{parts[i], height}
		}
	}
	return sizes
}

// UpdateSize records the total size and forwards each leaf its allocation.
func (b *layoutBoxer) UpdateSize(msg tea.WindowSizeMsg) {
	b.width = msg.Width
	b.height = msg.Height
	b.LayoutTree.sendSize(msg.Width, msg.Height, b.ModelMap)
}

func (n *layoutNode) sendSize(width, height int, models map[string]tea.Model) {
	if n.addr != "" {
		if model, ok := models[n.addr]; ok && model != nil {
			updated, _ := model.Update(tea.WindowSizeMsg{Width: width, Height: height})
			models[n.addr] = updated
		}
		return
	}
	sizes := n.childSizes(width, height)
	for i := range n.Children {
		n.Children[i].sendSize(sizes[i][0], sizes[i][1], models)
	}
}

// View renders the layout tree at the last size given to UpdateSize.
func (b *layoutBoxer) View() string {
	return b.LayoutTree.render(b.width, b.height, b.ModelMap)
}

func (n layoutNode) render(width, height int, models map[string]tea.Model) string {
	if n.addr != "" {
		model, ok := models[n.addr]
		if !ok || model == nil {
			return ""
		}
		content := model.View().Content
		if width <= 0 || height <= 0 {
			return content
		}
		return lipgloss.NewStyle().Width(width).Height(height).Render(content)
	}
	sizes := n.childSizes(width, height)
	parts := make([]string, len(n.Children))
	for i := range n.Children {
		parts[i] = n.Children[i].render(sizes[i][0], sizes[i][1], models)
	}
	if n.VerticalStacked {
		return lipgloss.JoinVertical(lipgloss.Left, parts...)
	}
	return lipgloss.JoinHorizontal(lipgloss.Top, parts...)
}
