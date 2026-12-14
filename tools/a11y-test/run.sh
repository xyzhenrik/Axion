#!/bin/bash
# Test run of the worktree's debug axion, all state throwaway (fresh each run).
S=/tmp/claude-1000/s/129810690426/scratchpad
R=$S/run
rm -rf "$R"
mkdir -p $R/config/accounts $R/profile $R/devkey $R/data $R/xdgrt
chmod 700 $R/xdgrt
export AXION_CONFIG_DIR=$R/config AXION_PROFILE_DIR=$R/profile AXION_DEVICE_KEY_DIR=$R/devkey
export XDG_DATA_HOME=$R/data XDG_RUNTIME_DIR=$R/xdgrt
export AXION_MONITOR=DP-3 AXION_NO_FOCUS=1 AXION_CHROMIUM_SWITCHES=mute-audio,password-store=basic
exec env -u WAYLAND_DISPLAY nice -n 10 /home/henrik/Dokumente/AxionBrowser/.claude/worktrees/agent-ac52d2a42528ba6ff/target/debug/axion "$@"
