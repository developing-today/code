# Semantic UI widgets

Meter.project gives game and app renderers a shared resource reading
without deciding how to draw it. It retains the raw value and capacity,
reports any over-capacity amount, and caps visual fullness at 100%.
Hosts choose 1–128 segments; the return includes the number of full
segments and the fractional fill of the next segment in basis points.

An empty or full resource has its own band. Otherwise critical and
warning limits are inclusive and compared before display rounding. A
tiny positive value may round down visually, so use the raw value for
accessible text instead of interpreting an empty-looking bar as zero.
No color, time, game rules, labels, or rendering side effects are chosen
by the package.
