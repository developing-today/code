cd ~/code-1067-quotas/pkgs/id && cargo test -p id-cli --lib 2>&1 | awk "/^failures:/{f=1} f" | head -30
echo BRANCH_DONE
cd ~/code-1067-base/pkgs/id && cargo test -p id-cli --lib 2>&1 | grep -E "test result"
echo BASE_DONE
