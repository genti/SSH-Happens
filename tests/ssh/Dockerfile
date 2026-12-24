FROM alpine:3
RUN apk add --no-cache openssh \
 && adduser -D tester && echo 'tester:test-password' | chpasswd \
 && ssh-keygen -A \
 && printf '%s\n' 'PasswordAuthentication yes' 'AllowTcpForwarding yes' 'PermitRootLogin no' \
      'AuthorizedKeysFile /keys/authorized_keys' 'StrictModes no' > /etc/ssh/sshd_config.d/test.conf \
 && sed -i 's/^AllowTcpForwarding no/#&/; s/^AuthorizedKeysFile.*/#&/' /etc/ssh/sshd_config
CMD ["/usr/sbin/sshd", "-D", "-e"]
