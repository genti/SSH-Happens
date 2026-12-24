FROM debian:stable-slim
RUN apt-get update && apt-get install -y --no-install-recommends xrdp xorgxrdp xserver-xorg-core xterm x11-xserver-utils dbus-x11 xclip \
 && useradd -m tester && echo 'tester:test-password' | chpasswd \
 && printf '#!/bin/sh\nexec xterm -geometry 100x30+40+40 -fa Mono -fs 14 -e sh -c "echo DESKTOP REMOTO DI PROVA; exec sh"\n' > /etc/xrdp/startwm.sh \
 && printf 'allowed_users=anybody\n' > /etc/X11/Xwrapper.config \
 && printf '#!/bin/sh\nxclip -o -sel c | tr a-z A-Z | xclip -i -sel c\n' > /usr/local/bin/up && printf '#!/bin/sh\nxclip -o -sel c -t image/bmp > /tmp/i && xclip -i -sel c -t image/bmp /tmp/i\n' > /usr/local/bin/img \
 && printf '#!/bin/sh\nprintf ciao > /tmp/dal-server.txt; printf "file:///tmp/dal-server.txt" | xclip -i -sel c -t text/uri-list\n' > /usr/local/bin/fil \
 && chmod +x /usr/local/bin/up /usr/local/bin/img /usr/local/bin/fil
CMD ["sh", "-c", "/usr/sbin/xrdp-sesman && exec /usr/sbin/xrdp --nodaemon"]
