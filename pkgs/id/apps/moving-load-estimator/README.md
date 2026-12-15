# Moving Box & Van Load Estimator

Estimate a house move room by room: count the packing boxes per room, add the big furniture, and get the total volume in cubic metres and cubic feet, a van size recommendation, and a short packing checklist.

## Commands

- `room kitchen 2 1 0` — record a room with 2 small, 1 medium and 0 large boxes. Box volumes: small 30 litres, medium 60 litres, large 100 litres. Recording the same room again replaces its counts.
- `add sofa 1` — add furniture by name. Volumes in litres: sofa 1500, armchair 500, table 800, bed 1800, wardrobe 1200, desk 700, bookshelf 600, tv 200, fridge 900, washer 600, bike 400, piano 2000. Adding the same item again increases its quantity.
- `example` — a worked example: a kitchen with 2 small and 1 medium box plus one sofa totals 1.620 m³ (120 litres of boxes + 1500 litres of sofa) and fits a small van.
- `reset` — clear everything.

Van classes by total volume: up to 1.5 m³ a car or hatchback, up to 4 m³ a small van, up to 9 m³ a medium (Luton) van, up to 15 m³ a large van, up to 30 m³ a 7.5-tonne truck, and above that a 7.5-tonne truck with multiple loads. The checklist allows one tape roll per 10 boxes and one protective blanket per furniture item.

Invalid entries are a typed panel error and leave the previous inventory intact.

## Hosts and checks

Each host uses the same pure Roc program and requests no permissions. A host can save the snapshot string, which contains the room and furniture entries in plain text.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
