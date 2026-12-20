# Native MML-to-MIDI exporter

The standalone example converts the supported MML subset to a monophonic
Standard MIDI File. Build the native x64musl exporter using ID's Roc
tooling in Fleet, then run the Python wrapper alongside the binary:

```sh
python3 export.py tune.mml tune.mid --bpm 120
```

The source is UTF-8 and at most 512 bytes. Invalid source is rejected
before making a destination, and an existing destination is never
overwritten. The wrapper requires only Python's standard library. It
does not play audio or register anything on Launchpad.

The remote smoke exercise uses `bash build.sh` and
`python3 -B smoke.py ./mml-midi`.
