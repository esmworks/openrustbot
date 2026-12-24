# syntax=docker/dockerfile:1
# The bots' computers on a server whose container has no Docker: one container holding every bot's desktop, each in a
# bubblewrap sandbox of its own (apps/computer). The server drives them with the same docker commands it gives a
# Docker of its own, through `orb-docker`. Build context is the repository root (docker/compose*.yaml does this).
#
# The desktop is the one in crates/server/computer-image, which a server with Docker builds itself; its packages and
# files are taken here as they are, so keep the two in step.

# Bookworm, as the image below: bubblewrap and pasta are the versions this was tried with on the server.
FROM rust:1.96-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates crates
COPY apps/server apps/server
COPY apps/account apps/account
COPY apps/computer apps/computer
ARG JOBS=4
# A build folder of its own: the server image's is built on trixie, whose build scripts do not run on bookworm's C
# library, and a cache shared by path would hand them over.
# A package cache of its own: Compose builds this image and the server's at the same time, and Cargo's lock lies outside
# the folder they would share, so with an empty cache both unpacked the same package and one of them failed.
RUN --mount=type=cache,id=openrustbot-computer-cargo-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=openrustbot-computer-bookworm-target,target=/src/target \
    cargo build --release --locked -j ${JOBS} -p openrustbot-computer \
    && install -m 0755 target/release/openrustbot-computer /usr/local/bin/openrustbot-computer

FROM debian:bookworm-slim
ARG DEBIAN_FRONTEND=noninteractive
# The desktop's packages (see crates/server/computer-image/Dockerfile for why each is there), then bubblewrap for the
# sandboxes, passt (pasta) for each sandbox's own network, iproute2 for a sandbox to see its network come, nftables for
# the filter that keeps those networks off private addresses (docker/computer-entry.sh), and tini to reap what the
# sandboxes leave.
RUN printf 'path-include /usr/share/locale/tr/*\n' > /etc/dpkg/dpkg.cfg.d/zz-orb-locales \
 && apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl gnupg \
 && install -d -m 0755 /etc/apt/keyrings \
 && curl -fsSL https://dl.google.com/linux/linux_signing_key.pub -o /etc/apt/keyrings/google-chrome.asc \
 && echo "deb [arch=$(dpkg --print-architecture) signed-by=/etc/apt/keyrings/google-chrome.asc] https://dl.google.com/linux/chrome/deb/ stable main" \
    > /etc/apt/sources.list.d/google-chrome.list \
 && apt-get update \
 && apt-get install -y --no-install-recommends \
    locales tzdata procps xdg-utils dbus dbus-x11 \
    tigervnc-standalone-server tigervnc-tools xauth x11-utils x11-xserver-utils \
    xfce4-panel xfwm4 xfdesktop4 xfce4-settings xfce4-terminal thunar mousepad \
    adwaita-icon-theme gnome-themes-extra-data \
    google-chrome-stable \
    libreoffice-calc libreoffice-writer libreoffice-impress libreoffice-gtk3 libreoffice-l10n-tr \
    python3 python3-openpyxl python3-docx nodejs xdotool scrot socat git openssh-client postgresql-client \
    fonts-dejavu-core fonts-liberation fonts-noto-color-emoji fonts-noto-cjk \
    bubblewrap passt iproute2 nftables tini \
 && rm -rf /var/lib/apt/lists/* /etc/apt/sources.list.d/google-chrome.* \
 && printf 'tr_TR.UTF-8 UTF-8\nen_US.UTF-8 UTF-8\n' >> /etc/locale.gen && locale-gen \
 && dbus-uuidgen --ensure=/etc/machine-id

COPY crates/server/computer-image/rootfs/ /
RUN sh /opt/orb/pack-extensions.sh \
 && sed -i '0,/^\[Desktop Entry\]/s//[Desktop Entry]\nNoDisplay=true/' /usr/share/applications/google-chrome.desktop \
 && update-alternatives --install /usr/bin/x-www-browser x-www-browser /usr/local/bin/orb-browser 300 \
 && update-alternatives --install /usr/bin/gnome-www-browser gnome-www-browser /usr/local/bin/orb-browser 300

COPY --from=build /usr/local/bin/openrustbot-computer /usr/local/bin/openrustbot-computer
# The host's side of this container's limits, which docker/install.sh takes out of the image it pulls: a server
# installed from the script alone has no copy of the repository, and these stay the ones this image was tried with.
# load-on-host.sh puts the AppArmor profile on a Dokploy host, which has no installer (see compose.dokploy.yaml).
COPY docker/seccomp.json docker/apparmor/openrustbot-userns docker/apparmor/load-on-host.sh /opt/orb/host/
COPY --chmod=0755 docker/computer-entry.sh /usr/local/bin/orb-computer-entry
# The service runs as the same user id as the server, so the socket in their shared folder is theirs alone. Its own
# folders start owned by it, and so do the volumes made from them.
RUN useradd --uid 1000 --user-group --home-dir /data --no-create-home --shell /usr/sbin/nologin orb \
 && install -d -o orb -g orb -m 0700 /data /run/orb-computer
ENV ORB_COMPUTER_DATA=/data \
    OPENRUSTBOT_COMPUTER_SOCKET=/run/orb-computer/sock
# It starts as root only to put the network filter on, then runs as orb with no capability (orb-computer-entry).
USER root
VOLUME ["/data"]
STOPSIGNAL SIGTERM
# As orb: the socket's folder is orb's alone, and root here has no capability to look into it.
HEALTHCHECK --interval=30s --timeout=5s CMD ["setpriv", "--reuid=orb", "--regid=orb", "--clear-groups", "test", "-S", "/run/orb-computer/sock"]
ENTRYPOINT ["/usr/local/bin/orb-computer-entry"]
