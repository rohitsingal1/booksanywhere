# Tally itself is NOT in this image. You install your own licensed copy on first use.
FROM ubuntu:24.04
# TallyPrime 7.2.1 crashes at start in Ubuntu's own Wine 9.0. Same version as wsl/build-root.sh.
ARG WINE_VERSION=11.0.0.0~noble-1

RUN dpkg --add-architecture i386 \
 && apt-get update \
 && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
      tigervnc-standalone-server xauth openbox novnc python3-aiohttp \
      ca-certificates curl tzdata tini fonts-liberation fonts-noto-core \
 && curl -fsSL https://dl.winehq.org/wine-builds/winehq.key -o /etc/apt/keyrings/winehq.asc \
 && echo "deb [arch=amd64,i386 signed-by=/etc/apt/keyrings/winehq.asc] https://dl.winehq.org/wine-builds/ubuntu noble main" \
      > /etc/apt/sources.list.d/winehq.list \
 && apt-get update \
 && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
      winehq-stable=$WINE_VERSION wine-stable=$WINE_VERSION \
      wine-stable-amd64=$WINE_VERSION wine-stable-i386:i386=$WINE_VERSION \
 && rm -rf /var/lib/apt/lists/* \
 && { userdel -r ubuntu 2>/dev/null || true; } \
 && useradd --uid 1000 --create-home tally

COPY anywhere /app/anywhere
COPY docker/entrypoint.sh /usr/local/bin/entrypoint
COPY docker/anywhere.sh /usr/local/bin/anywhere
RUN chmod 755 /usr/local/bin/entrypoint /usr/local/bin/anywhere

ENV PYTHONPATH=/app PYTHONUNBUFFERED=1 PYTHONDONTWRITEBYTECODE=1 \
    ANYWHERE_HOST=0.0.0.0 ANYWHERE_PORT=8080 \
    ANYWHERE_STATE=/home/tally/state WINEPREFIX=/home/tally/wine \
    ANYWHERE_DATA=/data ANYWHERE_EXPORTS=/exports ANYWHERE_INSTALLER=/installer \
    WINEDLLOVERRIDES=mscoree,mshtml=

VOLUME /home/tally
EXPOSE 8080
HEALTHCHECK --interval=30s --start-period=120s CMD python3 -c "import urllib.request as u; u.urlopen('http://127.0.0.1:8080/healthz', timeout=5)"
ENTRYPOINT ["tini", "--", "entrypoint"]
CMD ["anywhere", "serve"]
