# Fence Post & Railing Spacing Calculator

Enter `posts 12 1.8` for a fence run: a 12 m run with a maximum spacing of 1.8 m needs 7 bays and therefore 8 posts, at an even spacing of 1.714 m — the bay count is the ceiling of run / maximum spacing, so the even spacing never exceeds the maximum. Add a gate width as a fourth number (`posts 12 1.8 3`) to deduct the gate opening from the run before spacing; the gate itself needs one post at each side.

Enter `balusters 2000 90` for a railing: a 2000 mm railing with 90 mm balusters needs 10 balusters, leaving 1100 mm of clear space spread over 11 gaps (both ends included) — exactly 100 mm per gap, meeting the 100 mm maximum-gap rule. The app picks the smallest baluster count whose gaps all stay at or under 100 mm. All arithmetic is exact integer arithmetic (centimetres and millimetres), rounded once at display. Invalid entries leave the previous result intact.

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. A host can save the snapshot string, which contains the original inputs in plain text.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
