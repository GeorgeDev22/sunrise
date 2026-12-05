#!/usr/bin/env bash
# Fork only: the same remote tick bench on main without the PR, in the same job.
set -eu
here="$PWD"
git fetch --no-tags --depth=1 https://github.com/sunrise-org/sunrise.git "$1"
git worktree add --detach /tmp/base FETCH_HEAD
ln -s "$here/.local" /tmp/base/.local
d=crates/sunrise-client/src/cut_layout/game/network/remote
cp "$d/remote_tick_bench.rs" "/tmp/base/$d/"
python3 - "/tmp/base/$d/mod.rs" <<'PY'
import sys
p = sys.argv[1]
s = open(p).read()
a = '    pub(crate) mod movement_snap_tests {\n        include!("movement_snap_tests.rs");\n    }\n'
assert a in s
s = s.replace(a, a + '    pub(crate) mod remote_tick_bench {\n        include!("remote_tick_bench.rs");\n    }\n')
open(p, 'w').write(s)
PY
cd /tmp/base
SUNRISE_TEST_RESOURCES="$here/.local/sunrise-client/26.3" CARGO_TARGET_DIR="$here/target" cargo test --locked -p sunrise-client --lib -- remote_tick_bench --include-ignored --nocapture
