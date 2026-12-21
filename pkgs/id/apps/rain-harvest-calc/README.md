# Rainwater Harvesting Calculator

Enter `yield 50 20 90` for a catchment yield: 50 m² of roof in 20 mm of rain at 90% collection efficiency yields 900.0 litres (one millimetre of rain on one square metre is one litre).

Enter `size 100 14` to size storage for a dry spell: using 100 litres a day over a 14-day garden target needs 1400 litres of storage, seven standard 200-litre barrels. Enter `flush 50` for a first-flush diverter volume: diverting the first 0.5 mm of rain over a 50 m² roof takes 25.0 litres. Areas and rainfall take up to one decimal place; all arithmetic is exact fixed-point integer arithmetic. Invalid entries leave the previous result intact.

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. A host can save the snapshot string, which contains the original inputs in plain text.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
