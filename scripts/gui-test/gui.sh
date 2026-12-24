#!/usr/bin/env sh
# Starts the GUI (debug build) on a virtual display, with isolated database and configuration.
#   gui.sh start [database]   |   gui.sh stop
# Working folder: $GUI_DIR (default /tmp/rsm-gui-test). Display: $GUI_DISPLAY (:99).
# Needs xvfb. Build the GUI with: cd crates/gui/ui && npm run tauri -- build --debug --no-bundle
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
dir=${GUI_DIR:-/tmp/rsm-gui-test}
display=${GUI_DISPLAY:-:99}

# Only the processes started here are stopped, by id.
stop() {
    for name in app xvfb; do
        pidfile="${dir:?}/${name:?}.pid"
        [ -f "$pidfile" ] || continue
        pid=$(cat "$pidfile")
        [ -z "$pid" ] || kill "$pid" 2>/dev/null || true
        : >"$pidfile"
    done
}

case ${1:-} in
start)
    [ -x "$root/target/debug/ssh-happens" ] || { echo "manca target/debug/ssh-happens" >&2; exit 1; }
    mkdir -p "$dir/fb" "$dir/config" "$dir/data"
    chmod 700 "$dir"
    stop
    setsid nohup Xvfb "$display" -screen 0 1200x760x24 -fbdir "$dir/fb" >"$dir/xvfb.log" 2>&1 &
    echo $! >"$dir/xvfb.pid"
    sleep 1
    DISPLAY=$display XDG_CONFIG_HOME="$dir/config" XDG_DATA_HOME="$dir/data" \
        SSHH_DB="${2:-$dir/rsm.sqlite}" SSH_AUTH_SOCK= WEBKIT_DISABLE_DMABUF_RENDERER=1 \
        setsid nohup "$root/target/debug/ssh-happens" >"$dir/app.log" 2>&1 &
    echo $! >"$dir/app.pid"
    ;;
stop) stop ;;
*) echo "uso: $0 start [database] | stop" >&2; exit 1 ;;
esac
