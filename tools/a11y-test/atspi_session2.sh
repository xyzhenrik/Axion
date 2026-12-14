#!/bin/bash
# Runs inside `dbus-run-session`: a private session bus with its own AT-SPI bus (GSettings in
# memory), the worktree's axion on the test page, and the page walker against it.
S=/tmp/claude-1000/s/129810690426/scratchpad
export GSETTINGS_BACKEND=memory
export XDG_RUNTIME_DIR=$S/atspi-rt
mkdir -p "$XDG_RUNTIME_DIR" && chmod 700 "$XDG_RUNTIME_DIR"
/usr/lib/at-spi-bus-launcher --launch-immediately > $S/launcher.log 2>&1 &
LAUNCHER=$!
gdbus wait --session --timeout 10 org.a11y.Bus
gdbus call --session --dest org.a11y.Bus --object-path /org/a11y/bus \
  --method org.freedesktop.DBus.Properties.Set org.a11y.Status IsEnabled '<true>' > /dev/null
/usr/lib/at-spi2-registryd > $S/registryd.log 2>&1 &
REGISTRY=$!
AXION_A11Y_DUMP=$S/dump_atspi.txt RUST_LOG=${RUST_LOG:-info} $S/run.sh "$@" > $S/atspi_axion.log 2>&1 &
AX=$!
python3 -I $S/${WALKER:-page_walk.py} > $S/walk.log 2>&1
echo "walker exit $?" >> $S/walk.log
cp $S/dump_atspi.txt $S/dump_after_walk.txt 2>/dev/null
kill $AX 2>/dev/null
wait $AX 2>/dev/null
kill $REGISTRY 2>/dev/null
kill $LAUNCHER 2>/dev/null
