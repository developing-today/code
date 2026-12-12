# Flock flight policy

A single Roc policy sets steering for every bird in a logical tick. Engines own position, velocity, neighborhood lookup, integration and rendering. The same 256-tick migration trace lets hosts compare their own movement and storage costs with identical inputs. Tick order is independent of render cadence.

Each ASCII line has seven space-separated fields ending in LF.

```text
FLOCK1 tick cohesion alignment separation wind_x wind_y
```

Ticks start at zero. Unitless gains range from 0 through 16. Both wind components range from -8 through 8 in host velocity increments per tick. The checked-in trace starts in dispersed flight, converges by tick 64, then disperses again. Alignment leads cohesion by 32 ticks. The rotating wind takes a full 256 ticks to repeat.
