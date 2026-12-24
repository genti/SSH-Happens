//! What the health table asks of a host: one read-only script for a POSIX shell on Linux.
//! Each answer is a `key=value` line; what a system does not have is simply missing.

pub const SCRIPT: &str = r#"
[ -r /etc/os-release ] && (. /etc/os-release; echo "os=$PRETTY_NAME")
[ -r /proc/uptime ] && echo "uptime=$(cut -d. -f1 /proc/uptime)"
[ -r /proc/loadavg ] && echo "load=$(cut -d' ' -f1 /proc/loadavg)"
echo "cpus=$(getconf _NPROCESSORS_ONLN 2>/dev/null)"
awk '/^MemTotal:/{t=$2} /^MemAvailable:/{a=$2} END{if (t && a) print "mem=" t " " a}' /proc/meminfo 2>/dev/null
df -Pk / 2>/dev/null | awk 'NR==2 {print "disk=" $2 " " $3}'
# Counted from the lists the host already has: nothing is downloaded or installed.
if command -v apt-get >/dev/null 2>&1; then
    echo "updates=$(apt-get -s -o Debug::NoLocking=true upgrade 2>/dev/null | grep -c '^Inst ')"
elif command -v apk >/dev/null 2>&1; then
    echo "updates=$(apk version -l '<' 2>/dev/null | grep -c ' < ')"
elif command -v dnf >/dev/null 2>&1; then
    echo "updates=$(dnf -q -C check-update 2>/dev/null | awk 'NF==3' | wc -l)"
fi
[ -f /var/run/reboot-required ] && echo "reboot=1"
true
"#;
