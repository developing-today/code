# Switching a live flock

The window owns the sole authoritative engine, tick counter, grid, Roc pilot and pending command. A background task can prepare empty storage and world-specific queries. It never receives controls or simulation state. At a frame boundary the window copies the last completed state by stable bird ID into the prepared world, swaps engines, then advances the same policy. No tick log or catch-up replay is needed. This trades one bounded memory copy for eliminating dual execution.

Allow one outstanding allocation or retirement and a single desired destination. Selecting the current host cancels a switch. Replacing a request never queues an extra copy. A deadline, a work estimate above the configured allowance or a worker failure keeps the source active. A reset invalidates the request. Empty worlds are disposable even if the simulation continues to advance.

Measure from one Macroquad frame return to the next, including drawing. Time switch requests to the first return showing the acknowledged host separately from the length of individual gaps. Replay the resulting commands against an uninterrupted packed world after measurement. Inspect memory before constructing that oracle. Treat the software display as a test of the full window loop. A physical display needs independent measurement.

See [#22829](https://github.com/developing-today/code/issues/22829) and [matched CPU evidence](../../pkgs/id/examples/flock-lab/MATCHED.md).
