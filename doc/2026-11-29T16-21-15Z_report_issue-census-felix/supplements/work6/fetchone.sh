#!/bin/bash
n=$1
out=digests/$n.txt
[ -s "$out" ] && exit 0
python3 fetch.py $n > "$out.tmp" 2>&1 && mv "$out.tmp" "$out"
