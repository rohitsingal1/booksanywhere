# The small Linux system inside the Windows app. Built and exported by scripts/package.sh.
FROM ubuntu:24.04
LABEL project=booksanywhere-system
COPY cloudflared /usr/local/bin/cloudflared
COPY build-root.sh trim.sh /tmp/
RUN chmod 755 /usr/local/bin/cloudflared && sh /tmp/build-root.sh && rm /tmp/build-root.sh /tmp/trim.sh
