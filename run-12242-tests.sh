#!/usr/bin/env bash
cd /home/user/code-12242/pkgs/id
export PATH="$HOME/.rustup/toolchains/1.99.0-x86_64-unknown-linux-gnu/bin:$PATH"
{
echo "=== id-web world_ws ==="
cargo test -p id-web --lib world_ws 2>&1 | grep -E "test result|FAILED" | head -4
echo "=== id-worlds world_net ==="
cargo test -p id-worlds --lib world_net 2>&1 | grep -E "test result|FAILED" | head -6
echo "=== id-worlds world_ssh ==="
cargo test -p id-worlds --lib world_ssh 2>&1 | grep -E "test result|FAILED" | head -6
echo "=== id-native-shell ==="
cargo test -p id-native-shell 2>&1 | grep -E "test result|FAILED" | head -8
echo "=== ALL DONE ==="
} > /home/user/code-12242/test-12242.log 2>&1
