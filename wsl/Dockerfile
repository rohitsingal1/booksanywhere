# The small Linux system inside the Windows app. Built and exported by scripts/package.sh.
FROM ubuntu:24.04
COPY cloudflared /usr/local/bin/cloudflared
COPY build-root.sh /tmp/build-root.sh
RUN chmod 755 /usr/local/bin/cloudflared && sh /tmp/build-root.sh && rm /tmp/build-root.sh
