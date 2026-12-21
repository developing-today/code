# Game auction snapshot inspector

Paste rows from a game snapshot as row|ID|label|amount|sequence. Amount
and sequence are unsigned 32-bit decimal numbers in this terminal tool.
Labels can contain spaces but not pipes or line breaks. Use
page|offset|limit (zero-based offset), clear, look, or quit.

The tool displays a consistent local snapshot, flags duplicates, and
never places a bid or contacts a service. It can be scripted with a
fixture transcript for debugging sorting and page boundaries. Build
and run the smoke transcript on Fleet.
