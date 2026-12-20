# chmod and umask Helper

Enter `mode 750` to read an octal mode in every form at once: symbolic `rwxr-x---` plus the owner, group and other classes with their digits. Enter `symbolic rwxr-x---` to go the other way. Enter `umask 022 666` to apply a mask: the result is the requested mode with the mask bits cleared, so umask 022 turns a requested 666 into 644 and a requested 777 into 755, matching how the shell creates files and directories.

Modes are exactly three octal digits, each from 0 to 7. Symbolic modes are exactly nine characters, with `r`, `w`, `x` or `-` in each position. Invalid entries leave the previous mode intact.

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. A host can save the snapshot string, which contains the original inputs in plain text.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
