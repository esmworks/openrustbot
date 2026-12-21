# A bot's computer: a Linux desktop (panel, browser, terminal, file manager, text editor) the server runs in Docker, one
# container per bot. The server builds this image itself from these files when a bot first needs a computer, and tags
# it with a hash of them, so a change here makes every computer start from the new image.
FROM debian:bookworm-slim
ARG DEBIAN_FRONTEND=noninteractive
# tigervnc: the virtual screen (Xvnc) the app watches. xfce parts: started one by one, without a session manager.
# google-chrome-stable: the browser, from Google's own apt repository (amd64 and arm64); Chrome carries every language
# itself and is the browser most sites are made and tested for. Its apt source is removed afterwards: nothing updates
# packages inside a computer by itself. python3 with openpyxl and python-docx: bots edit spreadsheets and documents with
# them; nodejs runs the scripts bots write in JavaScript. LibreOffice (Calc, Writer, Impress): bots turn documents,
# spreadsheets and slides into PDF with `soffice --headless --convert-to pdf`, and open them on the screen as a person
# would. xdotool and scrot: the bot's mouse, keyboard and eyes. socat: the streams the server opens to the screen and
# the browser. git, ssh and psql: bots reach repositories, other machines and databases. fonts: Turkish letters, emoji
# and CJK. The slim base leaves out every translation; Turkish is kept so the desktop's menus follow the locale.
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
 && rm -rf /var/lib/apt/lists/* /etc/apt/sources.list.d/google-chrome.* \
 && printf 'tr_TR.UTF-8 UTF-8\nen_US.UTF-8 UTF-8\n' >> /etc/locale.gen && locale-gen \
 && dbus-uuidgen --ensure=/etc/machine-id

# Desktop defaults (panel, wallpaper, default browser), the browser's managed policy and the helpers. Chrome's own menu
# entry is hidden: a Chrome started without the DevTools port could not be driven by the bot, and a second Chrome on
# the same profile would hand its pages to the first anyway. Chrome registers itself as the default browser at priority
# 200, so the launcher takes it at 300. The policy hides the bar Chrome puts over every page for --no-sandbox, turns
# printing off (a print preview would hold the page under it until the bot's step times out) and keeps pages from
# asking for the location, a question nobody answers on this screen. It turns the offer to translate off too: Chrome
# opens it over every page whose language differs from its own (a Turkish Chrome on an English page, or a Turkish page
# that says it is English), covering the page the bot is looking at, and it comes back on the next such page.
# pack-extensions.sh installs the browser's extensions through the same policy; it says why there.
COPY rootfs/ /
RUN sh /opt/orb/pack-extensions.sh \
 && sed -i '0,/^\[Desktop Entry\]/s//[Desktop Entry]\nNoDisplay=true/' /usr/share/applications/google-chrome.desktop \
 && update-alternatives --install /usr/bin/x-www-browser x-www-browser /usr/local/bin/orb-browser 300 \
 && update-alternatives --install /usr/bin/gnome-www-browser gnome-www-browser /usr/local/bin/orb-browser 300

LABEL openrustbot.desktop="1"
ENV DISPLAY=:1 \
    HOME=/root \
    XDG_RUNTIME_DIR=/run/orb/xdg \
    LANG=en_US.UTF-8 \
    ORB_GEOMETRY=1280x800
WORKDIR /root
CMD ["/usr/local/bin/orb-session"]
