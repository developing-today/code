# Room BTU & Heater Sizing

Estimate how much heat a room needs, in BTU per hour and watts, and the smallest common heater or mini-split size that covers it.

A 5 by 4 by 2.6 m room is 52 m³. With standard insulation and a 20 °C difference between inside and outside it needs 5,200 BTU/h (1,524 W), so a 6,000 BTU/h unit covers it. That is the `example` command; `reset` starts over.

| Command               | What it does                                                                        |
| --------------------- | ----------------------------------------------------------------------------------- |
| `room 5 4 2.6`        | Sets length, width and height in metres, with up to two decimals.                   |
| `insulation standard` | Sets insulation to `good`, `standard` or `poor`.                                    |
| `delta 25`            | Sets the design temperature difference, 1 to 60 whole degrees C. The default is 20. |
| `windows 3.5`         | Sets the window area, 0 to 100 m² with up to two decimals.                          |

The estimate is a rule of thumb, not a heat-loss survey. At a 20 °C difference a room needs 80, 100 or 130 BTU/h per cubic metre for good, standard or poor insulation, and each square metre of window adds 120 BTU/h. Both scale in proportion to the difference, so a 30 °C difference needs one and a half times as much. Length and width run from 0.5 to 50 m and height from 1.5 to 10 m.

The equipment size is the smallest of 5,000, 6,000, 8,000, 10,000, 12,000, 14,000, 18,000, 24,000, 30,000 and 36,000 BTU/h that is at least the load. A load above 36,000 BTU/h needs more than one unit.

For cooling, set `delta` to the summer difference. The estimate leaves out sun, occupants and appliances, which add to a cooling load.

All figures are whole numbers of centimetres, hundredths of a square metre and BTU/h, rounded half up, so the same inputs give the same answer on every host. The app makes no network requests.
