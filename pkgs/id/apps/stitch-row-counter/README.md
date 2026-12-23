# Stitch & Row Counter

Track row and stitch counts with buttons or the line commands `row` and `stitch`. Set a repeat size with `counter 8`; each eighth row shows a repeat reminder, and `repeat 3` advances three complete repeats.

Enter a square swatch gauge in millimetres with `gauge <stitches> <rows> <swatch-mm> <panel-width-mm> <panel-height-mm>`. For example, `gauge 20 10 100 500 500` means 20 stitches and 10 rows over a 100 mm swatch. A 500 mm panel needs 100 stitches across and 50 rows high.

Measurements are whole millimetres and counts are whole numbers. Estimated counts round to the nearest stitch or row, with exact half values rounded up. The current gauge and counter are saved together and restore to the same visible result. `example` loads the 20-stitch gauge and completes three 8-row repeats; `reset` clears them.
