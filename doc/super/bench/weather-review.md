# Super · S9 observation plan

Run `node --test doc/super/bench/weather-review.test.mjs` from the repository root with Node 22.13 or later. The checks use the shipped modules, deterministic clocks, a canvas command recorder, a simulated audio sink and two in-process visitors connected through the SQLite world. They inspect effects and interactions without source matching. Check physical displays, human recognition and speaker levels separately.

## Room matrix

Hotel time is UTC−6 year-round. Sample 06:02, 12:02, 18:02 and 22:02 on clear dates. All seven hotel rooms receive the same changing sky tint. The night set begins at 19:00. A steady fixture keeps the listed effect across all samples. Nearby sounds can cross room boundaries.

| Room           | Dawn, noon, dusk                                                 | Night                                                                            |
| -------------- | ---------------------------------------------------------------- | -------------------------------------------------------------------------------- |
| Reception      | Warm desk and higher two-note bell                               | Warm desk and lower bell                                                         |
| Atrium         | Cool motes, garden calls, optional player tune                   | Gold motes and no finch calls, optional tune                                     |
| Arcade         | Cabinet reflections and short square-wave chirps                 | Same                                                                             |
| Backroom       | Pool lights and refrigerator hum                                 | Same                                                                             |
| Hall           | Warm fires and crackles, sun through three skylights             | Fires and crackles, no direct sun                                                |
| Den            | Purple pool and Green room                                       | Four sweeping spots and Glass elevator in club, half-time, pop and rock sections |
| Bar            | Alternating warm counter lights and selected jukebox arrangement | Same                                                                             |
| Deep warehouse | No hotel overlay or audible hotel source                         | Same                                                                             |

## Conditions and controls

Clear, overcast, rain and storm samples come from the normal forecast. Compare fixed-hour sky and window light, precipitation and flashes. A stylised storm starts two thunder voices 350 and 620 ms after the flash trigger. Greater distance reduces the onset gain. Still lighting suppresses flashes and reduces thunder. Weather follows the device clock. Matching clocks yield matching forecasts. No authoritative time correction is implied.

A mild drink adds 0.28, a strong drink adds 0.65, the meter caps at 1 and drains at 1 per 120 seconds. Seltzer resets it. Measure lateral drift and warm vignette against sober controls, including still lighting. Live poses round the meter to tenths. In the observer's normal view a nonzero transmitted value adds flushed cheeks and sway. A value above 0.45 adds a sparkle. A value rounded to zero removes all three. The meter is reported by the visitor, so appearance cannot prove consumption.

[Lighting and sound work](https://github.com/developing-today/code/issues/27662) · [Drink and shadow work](https://github.com/developing-today/code/issues/27681)
