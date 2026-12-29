#!/usr/bin/env bash
# Sets up the OpenRustBot server on a fresh Ubuntu or Debian machine in one go, without Docker: the server and the
# bots' computer service as systemd services of their own users, HTTPS through Caddy, and the link to the owner's
# openrustbot.com account. Running it again updates the installation and keeps its settings and data. See "On a server
# of your own" in README.md.
#
#   curl -fsSL https://openrustbot.com/install.sh | sudo bash
#   curl -fsSL https://openrustbot.com/install.sh | sudo bash -s -- --domain bot.example.com
#
# Without Docker, the agents' own sandboxes (Claude Code's and Codex's bubblewrap, Chromium's) can run, and they keep a
# bot's commands away from the server's data; in a container they cannot. To run the server in Docker instead, use
# docker/compose.yaml (see "Running the server in Docker" in README.md); this script does not.
#
# Without --domain the server gets an sslip.io name made from its public IPv4 address. When another program
# already answers on ports 80 and 443 (a hosting panel's proxy, a web server), it installs without Caddy: the
# server then listens on the machine's loopback only, for that proxy or an SSH tunnel to reach.
#
# The account's "Add a server" page on openrustbot.com gives the same command with an install code in a line before
# the script, so the server joins the account at the end of the install and nobody types anything:
#
#   { echo OPENRUSTBOT_INSTALL_CODE=ABCDE-FGHJK-LMNPQ-RSTUV; curl -fsSL https://openrustbot.com/install.sh; } | sudo bash -s
#
# The line sets a variable in the shell that runs the script. The code is not an argument or a sudo variable
# because sudo's log and `ps` show both.
#
# Afterwards the `openrustbot` command runs the saved copy of this script: openrustbot update | status | logs |
# restart | access-key | second-factor-off | login | link | claude-login | uninstall.
#
# Everything below is in functions and the last line calls main: piped into bash, the whole script is read before
# anything runs, so a command that reads standard input (apt) cannot eat the rest of it.

set -euo pipefail

# Where the script and the programs come from. Kept as single settings, so moving either to another address is a
# change of one line. RELEASES is a GitHub releases address: the programs are its assets, under latest/download/ or
# download/<tag>/.
SCRIPT_URL=${OPENRUSTBOT_SCRIPT_URL:-https://openrustbot.com/install.sh}
RELEASES=${OPENRUSTBOT_RELEASES_URL:-https://github.com/esmworks/openrustbot/releases}
# The bots' desktop file system, published as a one-layer image (docker/computer-root.Dockerfile).
REGISTRY=${OPENRUSTBOT_REGISTRY:-https://ghcr.io}
ROOT_REPO=${OPENRUSTBOT_ROOT_REPO:-esmworks/openrustbot-computer-root}

DIR=/opt/openrustbot
# The server's user and its folders: its home holds the data folder (everything the server keeps) and, apart from it,
# the home its agents see, with their logins. Claude Code's and Codex's sandboxes hide the data folder from a bot's
# commands, which they could not if it were the home.
USER_NAME=openrustbot
STATE=/var/lib/openrustbot
DATA=$STATE/data
# The database as it was before an update, so a release taken back can open it: a new release's migrations make a
# database the release before refuses.
BEFORE_UPDATE=$STATE/before-update
DB_FILE=openrustbot.sqlite
# Set once this run copied the database: only that copy is put back, never one an earlier run left.
KEPT_DB=0
AGENT_HOME=$STATE/home
# The computer service's user, in the server's group so the two reach each other's socket, and its folders: the
# desktop file system the sandboxes run over, and every bot's computer's files, which the server's user cannot open.
COMPUTER_USER=openrustbot-computer
COMPUTER_STATE=/var/lib/openrustbot-computer
COMPUTER_SOCKET_DIR=/run/openrustbot-computer

COMMAND=install
DOMAIN=
VERSION=
WEB=
COMPUTER=
# --auto-update / --no-auto-update: whether a timer installs newer releases by itself (kept as OPENRUSTBOT_AUTO_UPDATE).
AUTO_UPDATE=
# Set by `upgrade`, the timer's install: a release that does not answer then goes on the list of those not tried again.
AUTO=
# Releases a timer's install took back because they did not answer; the timer does not try them again. A --version
# given by hand still installs one.
SKIPPED=$DIR/skipped-releases
ASSUME_YES=
ROTATE=
LANG_GIVEN=
# The folder an earlier, Docker-based copy of this script was told with --dir: its `update` hands that to the new
# script, which only checks it for that installation.
OLD_DIR=
# An install code from openrustbot.com (see the top of the file); LINKED says whether it was redeemed.
INSTALL_CODE=${OPENRUSTBOT_INSTALL_CODE:-}
LINKED=
# What `logs` and `uninstall` were given after the command.
REST=()

# Messages in Turkish or English: --lang, else the shell's language. A fresh server is usually C.UTF-8.
case ${LC_ALL:-${LC_MESSAGES:-${LANG:-}}} in tr*) UI=tr ;; *) UI=en ;; esac

t() { if [ "$UI" = tr ]; then printf '%s' "$1"; else printf '%s' "$2"; fi; }
say() { printf '%s\n' "$(t "$1" "$2")"; }
step() { printf '\n==> %s\n' "$(t "$1" "$2")"; }
warn() { printf '%s %s\n' "$(t 'Uyarı:' 'Warning:')" "$(t "$1" "$2")" >&2; }
die() {
  printf '%s %s\n' "$(t 'Hata:' 'Error:')" "$(t "$1" "$2")" >&2
  exit 1
}

usage() {
  if [ "$UI" = tr ]; then
    cat <<'EOF'
OpenRustBot sunucusunu Docker'sız kurar ya da günceller.

Kullanım: install.sh [komut] [seçenekler]

Komutlar:
  install        Kurar ya da kurulu sunucuyu yeniden kurar (varsayılan)
  update         Betiğin ve sunucunun en son sürümünü getirir; ayarlar ve veriler kalır
  status         Servisler ve sunucunun yanıtı
  logs [servis]  Kayıtlar (server, computer, caddy; varsayılan: hepsi)
  restart        Sunucuyu yeniden başlatır
  access-key     Masaüstü uygulamasının istediği erişim anahtarı (--rotate yenisini yapar; eskisi hiçbir şey açmaz,
                 eşleştirilmiş cihazlar çalışmaya devam eder)
  second-factor-off  Doğrulama uygulamasının kodunu sormayı kapatır; telefonunu ve kurtarma kodlarını kaybeden sahip için
  login          Sunucuyu openrustbot.com hesabınıza bağlar: e-postanızı ve ona gelen kodu sorar
  link           openrustbot.com'daki "Sunucu ekle" sayfasından alınan kurulum koduyla sunucuyu hesaba bağlar
  claude-login   Claude Code girişini açar; içinde /login yazın
  uninstall      Programları ve servisleri kaldırır; veriler kalır (--purge onları da siler)

Seçenekler:
  --domain AD    Sunucunun alan adı (varsayılan: genel IP adresinden bir sslip.io adı)
  --version ETİKET  Kurulacak sürüm, ör. v0.50.0 (varsayılan: en son sürüm)
  --no-web       Caddy'siz kurar; sunucu yalnızca makinenin loopback adresinde dinler
  --web          Caddy'yi açar
  --computer     Botların bilgisayarını açar (8 GB bellekten başlayarak kendiliğinden açılır)
  --no-computer  Botların bilgisayarını kapatır; botlar sunucunun tarayıcısıyla gezinir
  --auto-update  Saatte bir yeni sürüme bakar ve varsa kendiliğinden kurar; yanıt vermeyen sürüm geri alınır ve
                 bir daha denenmez (--version ile sabitlenmiş kurulum sabit kalır)
  --no-auto-update  Kendiliğinden güncellemeyi kapatır
  --yes          Soru sormaz
  --lang tr|en   İletilerin dili

Docker ile çalıştırmak için bu betik değil, README.md'deki "Running the server in Docker" bölümü.
EOF
  else
    cat <<'EOF'
Installs or updates the OpenRustBot server, without Docker.

Usage: install.sh [command] [options]

Commands:
  install        Installs, or installs an installed server again (default)
  update         Fetches the newest script and server; settings and data stay
  status         The services and the server's answer
  logs [service] Logs (server, computer, caddy; default: all)
  restart        Restarts the server
  access-key     The access key the desktop app asks for (--rotate makes another; the old one opens nothing, and
                 paired devices go on)
  second-factor-off  Stops asking for the authenticator app's code, for an owner who lost the phone and the recovery codes
  login          Links the server to your openrustbot.com account: asks for your email and the code sent to it
  link           Links the server to your account with an install code from openrustbot.com's "Add a server" page
  claude-login   Opens Claude Code's login; type /login in it
  uninstall      Removes the programs and services; the data stays (--purge deletes it too)

Options:
  --domain NAME  The server's domain (default: an sslip.io name made from its public IP address)
  --version TAG  The release to install, e.g. v0.50.0 (default: the newest)
  --no-web       Installs without Caddy; the server listens on the machine's loopback only
  --web          Turns Caddy on
  --computer     Turns the bots' computers on (on by themselves from 8 GB of memory)
  --no-computer  Turns the bots' computers off; bots browse with the server's browser
  --auto-update  Looks for a newer release every hour and installs it by itself; a release that does not answer is
                 taken back and not tried again (an installation pinned with --version stays as it is)
  --no-auto-update  Turns the updates by themselves off
  --yes          Asks nothing
  --lang tr|en   The language of the messages

To run it in Docker, see "Running the server in Docker" in README.md instead of this script.
EOF
  fi
}

need_value() { [ "$2" -ge 2 ] || die "$1 bir değer ister" "$1 needs a value"; }

parse_args() {
  # The command is the first bare word, wherever it stands.
  local given=
  while [ $# -gt 0 ]; do
    if [ -z "$given" ]; then
      case $1 in
        install | update | upgrade | auto-update | status | logs | restart | access-key | second-factor-off | login | link | claude-login | uninstall)
          COMMAND=$1
          given=1
          shift
          continue
          ;;
      esac
    fi
    case $1 in
      --domain) need_value "$1" $#; DOMAIN=$2; shift 2 ;;
      --version) need_value "$1" $#; VERSION=$2; shift 2 ;;
      --web) WEB=caddy; shift ;;
      --no-web) WEB=none; shift ;;
      --computer) COMPUTER=1; shift ;;
      --no-computer) COMPUTER=0; shift ;;
      --auto-update) AUTO_UPDATE=on; shift ;;
      --no-auto-update) AUTO_UPDATE=off; shift ;;
      --yes | -y) ASSUME_YES=1; shift ;;
      --rotate) ROTATE=1; shift ;;
      --lang) need_value "$1" $#; UI=$2; LANG_GIVEN=1; shift 2 ;;
      --dir) need_value "$1" $#; OLD_DIR=$2; shift 2 ;;
      -h | --help) usage; exit 0 ;;
      --purge | server | computer | caddy) REST+=("$1"); shift ;;
      *) die "Bilinmeyen seçenek: $1 (bkz. --help)" "Unknown option: $1 (see --help)" ;;
    esac
  done
  case $UI in tr | en) ;; *) UI=en ;; esac
}

ENV_FILE() { printf '%s/.env' "$DIR"; }

# The last value of KEY in the settings file, or nothing.
get_env() {
  local file
  file=$(ENV_FILE)
  [ -f "$file" ] || return 0
  sed -n "s/^$1=//p" "$file" | tail -n 1
}

# Replaces KEY's line in the settings file, or appends it. It stays readable by root alone.
set_env() {
  local file key=$1 value=$2
  file=$(ENV_FILE)
  touch "$file"
  chmod 600 "$file"
  if grep -q "^$key=" "$file"; then
    local tmp
    tmp=$(mktemp "$DIR/.env.XXXXXX")
    awk -v k="$key" -v v="$value" 'BEGIN { FS = OFS = "=" } $1 == k { print k "=" v; next } { print }' "$file" >"$tmp"
    chmod 600 "$tmp"
    mv "$tmp" "$file"
  else
    printf '%s=%s\n' "$key" "$value" >>"$file"
  fi
}

# Whether there is a terminal to ask on. /dev/tty exists without one (from cloud-init or a pipe), but cannot be opened.
has_tty() { { : </dev/tty; } 2>/dev/null; }

require_root() {
  [ "$(id -u)" -eq 0 ] || die "Root olarak çalıştırın: sudo bash install.sh" "Run it as root: sudo bash install.sh"
}

installed() { [ -L "$DIR/current" ] && [ -f /etc/systemd/system/openrustbot.service ]; }

require_installed() {
  installed ||
    die "$DIR altında kurulum yok. Kurmak için: curl -fsSL $SCRIPT_URL | sudo bash" \
      "No installation in $DIR. To install: curl -fsSL $SCRIPT_URL | sudo bash"
}

check_os() {
  [ -r /etc/os-release ] || die "/etc/os-release yok; Ubuntu ya da Debian gerekir." "No /etc/os-release; Ubuntu or Debian is needed."
  # Read in a subshell: the file sets VERSION, which would replace the release chosen with --version.
  local id major pretty
  # shellcheck disable=SC1091
  id=$(. /etc/os-release && printf '%s' "${ID:-}")
  # shellcheck disable=SC1091
  major=$(. /etc/os-release && v=${VERSION_ID:-} && printf '%s' "${v%%.*}")
  # shellcheck disable=SC1091
  pretty=$(. /etc/os-release && printf '%s' "${PRETTY_NAME:-}")
  local docker_way="README.md: Running the server in Docker"
  case "$id" in
    ubuntu) [ "${major:-0}" -ge 22 ] || die "Ubuntu 22.04 ya da sonrası gerekir. Docker ile kurmak için: $docker_way" "Ubuntu 22.04 or later is needed. To run it in Docker: $docker_way" ;;
    debian) [ "${major:-0}" -ge 12 ] || die "Debian 12 ya da sonrası gerekir. Docker ile kurmak için: $docker_way" "Debian 12 or later is needed. To run it in Docker: $docker_way" ;;
    *) die "Bu betik Ubuntu (22.04+) ve Debian (12+) üzerine kurar; bu sistem: ${pretty:-$id}. Başka bir sistemde Docker ile: $docker_way" \
      "This script installs on Ubuntu (22.04+) and Debian (12+); this system: ${pretty:-$id}. On another system, with Docker: $docker_way" ;;
  esac
  command -v systemctl >/dev/null 2>&1 && [ -d /run/systemd/system ] ||
    die "Bu makine systemd ile çalışmıyor; sunucu bir systemd servisi olarak kurulur." "This machine does not run systemd; the server is installed as a systemd service."
}

# The release assets' name and the registry's name for this machine's processor.
ARCH=
OCI_ARCH=
check_arch() {
  case $(uname -m) in
    x86_64 | amd64) ARCH=x86_64; OCI_ARCH=amd64 ;;
    aarch64 | arm64) ARCH=aarch64; OCI_ARCH=arm64 ;;
    *) die "x86_64 ya da arm64 bir makine gerekir; bu makine: $(uname -m)" "An x86_64 or arm64 machine is needed; this one: $(uname -m)" ;;
  esac
}

# The server ran in Docker before this script installed it as a service. A folder still holding that installation's
# compose file is not taken over: its data is in a Docker volume this script does not read.
refuse_docker_install() {
  local dir
  for dir in "$DIR" ${OLD_DIR:+"$OLD_DIR"}; do
    [ -f "$dir/compose.yaml" ] || continue
    docker_install_found "$dir"
  done
}

docker_install_found() {
  local DIR=$1
  die "$DIR içinde Docker'lı bir kurulum var. Bu betik artık Docker'sız kurar; o kurulumun verisi bir Docker biriminde. Uygulamadaki şifreli yedeği alın, Docker kurulumunu kaldırın (docker compose -f $DIR/compose.yaml down, sonra $DIR klasörünü silin) ve yeniden kurup yedeği geri yükleyin." \
    "$DIR holds an installation in Docker. This script now installs without Docker; that installation's data is in a Docker volume. Take the sealed backup in the app, remove the Docker installation (docker compose -f $DIR/compose.yaml down, then delete $DIR), install again and restore the backup."
}

apt_install() {
  DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends "$@" >/dev/null
}

# Whether apt knows PACKAGE.
apt_has() { [ -n "$(apt-cache policy "$1" 2>/dev/null | sed -n 's/^ *Candidate: //p' | grep -v '(none)')" ]; }

ensure_base_packages() {
  step "Gerekli paketler kuruluyor" "Installing the required packages"
  DEBIAN_FRONTEND=noninteractive apt-get update -qq
  apt_install curl ca-certificates iproute2 jq tar gzip
}

# What the server and its agents run, the same as the server image's: git, ripgrep and the usual commands a bot runs;
# poppler draws a PDF's pages for `pdf_read`; bubblewrap and socat for Claude Code's and Codex's sandboxes; the fonts
# draw Turkish, Chinese, Japanese, Korean, other scripts and emoji in the pages the browser reads. libcrypto is the
# one the server's SQLCipher links: libssl3t64 on Ubuntu 24.04 and Debian 13, libssl3 before them. LibreOffice turns
# Office files into PDFs and other formats for `file_convert`, without its windows where the system has that build,
# with fonts that take the room Calibri and Cambria take.
server_packages() {
  local ssl=libssl3
  apt_has libssl3t64 && ssl=libssl3t64
  apt_install "$ssl" bash git less procps ripgrep unzip xz-utils poppler-utils bubblewrap socat \
    fonts-liberation fonts-noto-cjk fonts-noto-color-emoji fonts-noto-core fonts-crosextra-carlito fonts-crosextra-caladea
  if apt_has libreoffice-writer-nogui; then
    apt_install libreoffice-writer-nogui libreoffice-calc-nogui libreoffice-impress-nogui
  else
    apt_install libreoffice-writer libreoffice-calc libreoffice-impress
  fi
}

# A signed apt repository of its own: its key in /etc/apt/keyrings as given, named in the list. NAME is the list's
# and the key's file name.
add_repository() {
  local name=$1 key_url=$2 line=$3
  install -d -m 0755 /etc/apt/keyrings
  curl -fsSL "$key_url" -o "/etc/apt/keyrings/$name.asc"
  chmod 0644 "/etc/apt/keyrings/$name.asc"
  printf '%s\n' "$line" >"/etc/apt/sources.list.d/$name.list"
}

# The bots' own browser (the `browser_*` tools), Google Chrome from Google's repository for both processors. Ubuntu's
# chromium is a snap, which does not run for a service user whose home is not under /home.
ensure_chrome() {
  command -v google-chrome-stable >/dev/null 2>&1 && return 0
  step "Google Chrome kuruluyor" "Installing Google Chrome"
  add_repository google-chrome https://dl.google.com/linux/linux_signing_key.pub \
    "deb [arch=$OCI_ARCH signed-by=/etc/apt/keyrings/google-chrome.asc] https://dl.google.com/linux/chrome/deb/ stable main"
  DEBIAN_FRONTEND=noninteractive apt-get update -qq
  apt_install google-chrome-stable
}

ensure_caddy() {
  command -v caddy >/dev/null 2>&1 && return 0
  step "Caddy kuruluyor" "Installing Caddy"
  add_repository caddy-stable https://dl.cloudsmith.io/public/caddy/stable/gpg.key \
    "deb [signed-by=/etc/apt/keyrings/caddy-stable.asc] https://dl.cloudsmith.io/public/caddy/stable/deb/debian any-version main"
  DEBIAN_FRONTEND=noninteractive apt-get update -qq
  apt_install caddy
}

check_resources() {
  local mem_mb disk_gb
  mem_mb=$(awk '/^MemTotal:/ { print int($2 / 1024) }' /proc/meminfo)
  disk_gb=$(df -Pk / | awk 'NR == 2 { print int($4 / 1048576) }')
  [ "${mem_mb:-0}" -ge 900 ] ||
    warn "Bu makinede ${mem_mb} MB bellek var; botlar en az 1 GB ile rahat çalışır." \
      "This machine has ${mem_mb} MB of memory; bots run comfortably with at least 1 GB."
  [ "${disk_gb:-0}" -ge 5 ] ||
    warn "Diskte ${disk_gb} GB boş yer var; ajan araçları ve botların dosyaları için en az 5 GB önerilir." \
      "The disk has ${disk_gb} GB free; at least 5 GB is advised for the agent tools and the bots' files."
}

ensure_users() {
  getent group "$USER_NAME" >/dev/null || groupadd --system "$USER_NAME"
  id -u "$USER_NAME" >/dev/null 2>&1 ||
    useradd --system --gid "$USER_NAME" --home-dir "$STATE" --no-create-home --shell /usr/sbin/nologin "$USER_NAME"
  install -d -o "$USER_NAME" -g "$USER_NAME" -m 0700 "$STATE" "$DATA" "$AGENT_HOME"
}

ensure_computer_user() {
  id -u "$COMPUTER_USER" >/dev/null 2>&1 ||
    useradd --system --gid "$USER_NAME" --home-dir "$COMPUTER_STATE" --no-create-home --shell /usr/sbin/nologin "$COMPUTER_USER"
  install -d -o root -g root -m 0755 "$COMPUTER_STATE"
  install -d -o "$COMPUTER_USER" -g "$USER_NAME" -m 0700 "$COMPUTER_STATE/data"
}

is_private_ipv4() {
  case $1 in
    10.* | 127.* | 192.168.* | 169.254.* | 172.1[6-9].* | 172.2[0-9].* | 172.3[01].*) return 0 ;;
    100.6[4-9].* | 100.[7-9][0-9].* | 100.1[01][0-9].* | 100.12[0-7].*) return 0 ;;
    *) return 1 ;;
  esac
}

# The address this machine reaches the internet from, if it is a public one. Read from the routing table rather
# than asked of an outside service.
public_ipv4() {
  local ip
  ip=$(ip -4 route get 1.1.1.1 2>/dev/null | sed -n 's/.* src \([0-9.]*\).*/\1/p')
  [ -n "$ip" ] && ! is_private_ipv4 "$ip" && printf '%s' "$ip"
}

# Whether TCP port PORT on this machine has a listening socket.
port_taken() { ss -ltnH 2>/dev/null | awk '{print $4}' | grep -Eq "[:.]$1\$"; }

# The Caddyfile this script writes says so on its first line, so a Caddy someone else set up is never taken over.
OWN_CADDYFILE_MARK='# Written by the OpenRustBot installer'
own_caddy() { [ -f /etc/caddy/Caddyfile ] && head -n 1 /etc/caddy/Caddyfile | grep -qF "$OWN_CADDYFILE_MARK"; }

# Whether ports 80 and 443 can go to this installation's Caddy: free, or held by that Caddy already.
web_ports_free() {
  { own_caddy && systemctl is-active --quiet caddy; } && return 0
  ! port_taken 80 && ! port_taken 443
}

# EDGE=caddy: the server's own address, through Caddy on ports 80 and 443 with a Let's Encrypt certificate.
# EDGE=none: the server on the loopback only, beside a program that already holds 80 and 443. Saved, so an update
# keeps it.
choose_edge() {
  EDGE=$(get_env OPENRUSTBOT_EDGE)
  case $EDGE in caddy | none) ;; *) EDGE= ;; esac
  [ -z "$WEB" ] || EDGE=$WEB
  if [ -z "$EDGE" ]; then
    if web_ports_free; then
      EDGE=caddy
    elif [ -n "$DOMAIN" ]; then
      die "80 ya da 443 numaralı bağlantı noktasını başka bir program kullanıyor (ör. Dokploy, Coolify, nginx), bu yüzden $DOMAIN bu kurulumdan sunulamaz. --no-web ile kurup alan adını o programdan 127.0.0.1:$(server_port) adresine yönlendirin." \
        "Another program uses port 80 or 443 (e.g. Dokploy, Coolify, nginx), so this installation cannot serve $DOMAIN. Install with --no-web and route the domain from that program to 127.0.0.1:$(server_port)."
    else
      EDGE=none
    fi
  fi
  if [ "$EDGE" = none ]; then
    say "Caddy olmadan kuruluyor (80 ve 443'e dokunulmaz); sunucu yalnızca bu makinenin loopback adresinde dinler." \
      "Installing without Caddy (ports 80 and 443 are left alone); the server listens on this machine's loopback only."
  elif ! web_ports_free; then
    die "80 ya da 443 numaralı bağlantı noktasını başka bir program kullanıyor (ör. Dokploy, Coolify, nginx). Onu kapatın ya da Caddy olmadan kurun: --no-web" \
      "Another program uses port 80 or 443 (e.g. Dokploy, Coolify, nginx). Stop it, or install without Caddy: --no-web"
  elif [ -f /etc/caddy/Caddyfile ] && ! own_caddy && grep -qv '^\s*\(#\|$\)' /etc/caddy/Caddyfile; then
    die "/etc/caddy/Caddyfile başka bir kurulumun; üzerine yazılmaz. Onu taşıyın ya da Caddy olmadan kurun: --no-web" \
      "/etc/caddy/Caddyfile belongs to another setup and is not written over. Move it, or install without Caddy: --no-web"
  fi
}

choose_domain() {
  # An installed server keeps the address its apps and pairing links already use.
  DOMAIN=${DOMAIN:-$(get_env OPENRUSTBOT_DOMAIN)}
  [ "$EDGE" = caddy ] || { [ -z "$DOMAIN" ] || normalize_domain; return 0; }
  local ip
  ip=$(public_ipv4 || true)
  if [ -z "$DOMAIN" ]; then
    [ -n "$ip" ] ||
      die "Bu makinenin genel IPv4 adresi bulunamadı (NAT arkasında olabilir). --domain ile bu makineyi gösteren bir ad verin; alan adınız yoksa genel adresinizden: 1-2-3-4.sslip.io gibi." \
        "Could not find this machine's public IPv4 address (it may be behind NAT). Give a name that points at it with --domain; without a domain, one made from the public address works: like 1-2-3-4.sslip.io."
    DOMAIN="${ip//./-}.sslip.io"
  fi
  normalize_domain
  if [ -n "$ip" ] && command -v getent >/dev/null 2>&1; then
    local resolved
    resolved=$( (getent ahostsv4 "$DOMAIN" 2>/dev/null || true) | awk '{print $1}' | sort -u | tr '\n' ' ')
    case " $resolved " in
      *" $ip "*) ;;
      *) warn "$DOMAIN şu an bu makineyi ($ip) göstermiyor (${resolved:-kayıt yok}). DNS kaydı düzelince HTTPS sertifikası kendiliğinden alınır." \
        "$DOMAIN does not point at this machine ($ip) yet (${resolved:-no record}). Once the DNS record is right, the HTTPS certificate is fetched by itself." ;;
    esac
  fi
}

normalize_domain() {
  DOMAIN=$(printf '%s' "$DOMAIN" | tr '[:upper:]' '[:lower:]')
  DOMAIN=${DOMAIN#https://}
  DOMAIN=${DOMAIN#http://}
  DOMAIN=${DOMAIN%%/*}
  [[ $DOMAIN =~ ^[a-z0-9]([a-z0-9-]*[a-z0-9])?(\.[a-z0-9]([a-z0-9-]*[a-z0-9])?)+$ ]] ||
    die "Geçersiz alan adı: $DOMAIN" "Not a valid domain name: $DOMAIN"
}

# The loopback port the server listens on: the saved one, else 7420, else the first free one above it, so another
# program on the machine that holds 7420 does not stop the install.
server_port() {
  local port
  port=$(get_env OPENRUSTBOT_PORT)
  if [ -z "$port" ]; then
    port=7420
    while port_taken "$port"; do port=$((port + 1)); done
  fi
  printf '%s' "$port"
}

# Keeps this script in the installation folder, for the `openrustbot` command and later updates. A run from a
# file copies that file; a run piped from the internet fetches the script again from where it came.
save_script() {
  local tmp
  tmp=$(mktemp "$DIR/.install.sh.XXXXXX")
  # Read from stdin, bash may still name a source ("main" in some versions), so the file must also be this script.
  local self=${BASH_SOURCE[0]:-}
  if [ -n "$self" ] && [ -f "$self" ] && grep -q '^SCRIPT_URL=' "$self"; then
    cat "$self" >"$tmp"
  else
    curl -fsSL "$SCRIPT_URL" -o "$tmp" || { rm -f "$tmp"; die "$SCRIPT_URL indirilemedi." "Could not download $SCRIPT_URL."; }
  fi
  bash -n "$tmp" || { rm -f "$tmp"; die "İndirilen betik bozuk." "The downloaded script is broken."; }
  chmod 755 "$tmp"
  # A new file put in place, not the old one written over: a bash already running the old one keeps reading it.
  mv "$tmp" "$DIR/install.sh"
  cat >/usr/local/bin/openrustbot <<EOF
#!/bin/sh
# Manages the OpenRustBot installation in $DIR; see $DIR/install.sh --help.
exec bash "$DIR/install.sh" "\$@"
EOF
  chmod 755 /usr/local/bin/openrustbot
}

# The address of a release asset: the newest release's, or the one VERSION names.
asset_url() {
  local tag=$1 name=$2
  if [ "$tag" = latest ]; then printf '%s/latest/download/%s' "$RELEASES" "$name"; else printf '%s/download/%s/%s' "$RELEASES" "$tag" "$name"; fi
}

# Downloads the server and the computer service for this machine, checks them against the release's checksums, and
# unpacks them into a folder of their own under releases/, named by the version the server says. RELEASE_DIR is set
# to it. A version already there is kept as it is.
RELEASE_DIR=
download_programs() {
  local tag=$1 name work said version
  name=openrustbot-server-linux-$ARCH.tar.gz
  step "Sunucu indiriliyor ($tag, $ARCH)" "Downloading the server ($tag, $ARCH)"
  work=$(mktemp -d "$DIR/.download.XXXXXX")
  if ! curl -fsSL "$(asset_url "$tag" "$name")" -o "$work/$name" ||
    ! curl -fsSL "$(asset_url "$tag" openrustbot-server-linux.sha256)" -o "$work/sums"; then
    rm -rf "$work"
    die "Sunucu indirilemedi: $(asset_url "$tag" "$name"). Bu sürümde Docker'sız kurulum dosyaları olmayabilir; daha yeni bir sürümle deneyin (--version)." \
      "The server could not be downloaded: $(asset_url "$tag" "$name"). This release may not have the files for an installation without Docker; try a newer one (--version)."
  fi
  if ! (cd "$work" && grep " $name\$" sums | sha256sum -c --status -); then
    rm -rf "$work"
    die "İndirilen sunucu, sürümün sağlama toplamını tutmuyor; kurulmadı." "The downloaded server does not match the release's checksum; nothing was installed."
  fi
  tar -xzf "$work/$name" -C "$work"
  said=$("$work/openrustbot-server-linux-$ARCH/openrustbot-server" --version 2>/dev/null) || {
    rm -rf "$work"
    die "İndirilen sunucu bu makinede çalışmadı." "The downloaded server did not run on this machine."
  }
  version=${said##* }
  [[ $version =~ ^[0-9A-Za-z.+-]+$ ]] || { rm -rf "$work"; die "Sunucunun sürümü okunamadı: $said" "The server's version could not be read: $said"; }
  RELEASE_DIR=$DIR/releases/$version
  if [ ! -x "$RELEASE_DIR/openrustbot-server" ]; then
    install -d -m 0755 "$DIR/releases"
    rm -rf "$RELEASE_DIR"
    mv "$work/openrustbot-server-linux-$ARCH" "$RELEASE_DIR"
    chown -R root:root "$RELEASE_DIR"
    chmod 0755 "$RELEASE_DIR" "$RELEASE_DIR"/openrustbot-*
    # The server finds the computer service's client by this name (see apps/computer).
    ln -sfn openrustbot-computer "$RELEASE_DIR/orb-docker"
  fi
  rm -rf "$work"
  say "Sürüm: $version" "Version: $version"
}

# Points `current` at RELEASE_DIR and `previous` at what current was, in one rename each, so a service starting at
# that moment sees one or the other.
switch_release() {
  local was=
  [ -L "$DIR/current" ] && was=$(readlink "$DIR/current")
  # A copy an earlier run left (it stopped before the new release answered) is older than the data now.
  rm -rf "$BEFORE_UPDATE"
  if [ -n "$was" ] && [ "$was" != "$RELEASE_DIR" ]; then
    keep_database
    ln -sfn "$was" "$DIR/.previous" && mv -T "$DIR/.previous" "$DIR/previous"
  fi
  ln -sfn "$RELEASE_DIR" "$DIR/.current" && mv -T "$DIR/.current" "$DIR/current"
}

# Copies the database while the server is stopped, before a new release migrates it.
keep_database() {
  [ -f "$DATA/$DB_FILE" ] || return 0
  systemctl stop openrustbot 2>/dev/null || true
  install -d -m 0700 "$BEFORE_UPDATE"
  local f
  for f in "$DATA/$DB_FILE" "$DATA/$DB_FILE-wal" "$DATA/$DB_FILE-shm"; do
    [ ! -f "$f" ] || cp -p "$f" "$BEFORE_UPDATE/" || { rm -rf "$BEFORE_UPDATE"; return 0; }
  done
  KEPT_DB=1
}

# Puts the database back as it was before the update. What the new release wrote in its minutes goes with it.
restore_database() {
  [ "$KEPT_DB" = 1 ] && [ -f "$BEFORE_UPDATE/$DB_FILE" ] || return 1
  systemctl stop openrustbot 2>/dev/null || true
  rm -f "$DATA/$DB_FILE" "$DATA/$DB_FILE-wal" "$DATA/$DB_FILE-shm"
  cp -p "$BEFORE_UPDATE/$DB_FILE"* "$DATA/"
}

# Keeps the current and the previous release; older ones go.
prune_releases() {
  local keep_current keep_previous=
  keep_current=$(readlink "$DIR/current")
  [ -L "$DIR/previous" ] && keep_previous=$(readlink "$DIR/previous")
  local d
  for d in "$DIR"/releases/*; do
    [ -d "$d" ] || continue
    [ "$d" = "$keep_current" ] || [ "$d" = "$keep_previous" ] || rm -rf "$d"
  done
}

# The bots' computers: a Linux desktop with a browser for each bot, every one in a bubblewrap sandbox of its own over
# the desktop's file system, run by the computer service as a user of its own. --computer and --no-computer choose,
# and the choice is kept for updates; without one they run where the machine has 8 GB, which leaves room for a few
# desktops beside the server. Whatever this machine lacks for them leaves the server installed without them, its bots
# browsing with the server's own Chrome, and says what to change: the next install or update tries again.
COMPUTERS=0
prepare_computer() {
  local chosen want mem_mb disk_gb
  mem_mb=$(awk '/^MemTotal:/ { print int($2 / 1024) }' /proc/meminfo)
  # Only a choice made with the options is kept; the memory is looked at again each time.
  [ -z "$COMPUTER" ] || set_env OPENRUSTBOT_COMPUTER "$COMPUTER"
  chosen=$(get_env OPENRUSTBOT_COMPUTER)
  want=$chosen
  if [ -z "$want" ]; then
    want=0
    [ "${mem_mb:-0}" -lt 7400 ] || want=1
  fi
  COMPUTERS=0
  if [ "$want" != 1 ]; then
    [ -n "$chosen" ] ||
      say "Botların bilgisayarı kapalı (${mem_mb} MB bellek; 8 GB'tan başlayarak kendiliğinden açılır). Açmak için: sudo openrustbot update --computer" \
        "The bots' computers are off (${mem_mb} MB of memory; on by themselves from 8 GB). To turn them on: sudo openrustbot update --computer"
    return 0
  fi
  step "Botların bilgisayarı hazırlanıyor" "Preparing the bots' computers"
  [ "${mem_mb:-0}" -ge 3600 ] ||
    warn "${mem_mb} MB bellek: botların bilgisayarı en az 2 GB alır, sunucuya az yer kalır; 8 GB önerilir." \
      "${mem_mb} MB of memory: the bots' computers take at least 2 GB, which leaves the server little; 8 GB is recommended."
  computer_host_ready || return 0
  if ! apt_has passt; then
    warn "Bu sistemde pasta (passt paketi) yok; botların bilgisayarı ağsız kalacağı için onlarsız kuruluyor. Ubuntu 24.04 ya da Debian 12 ve sonrasında vardır." \
      "This system has no pasta (the passt package); without it the bots' computers have no network, so they are left out. Ubuntu 24.04 and Debian 12 and later have it."
    return 0
  fi
  apt_install bubblewrap passt util-linux
  disk_gb=$(df -Pk /var/lib | awk 'NR == 2 { print int($4 / 1048576) }')
  if [ ! -d "$COMPUTER_STATE/root" ] && [ "${disk_gb:-0}" -lt 4 ]; then
    warn "Diskte ${disk_gb} GB boş yer var; botların masaüstü yaklaşık 3 GB ister. Onlarsız kuruluyor." \
      "The disk has ${disk_gb} GB free; the bots' desktop needs about 3 GB. Installing without them."
    return 0
  fi
  ensure_computer_user
  # The desktop built with the release installed; a release from before the desktop was published as a file system
  # of its own has none, and takes the newest.
  local layer
  layer=$(root_layer "${RELEASE_DIR##*/}") || layer=$(root_layer latest) || {
    warn "Botların masaüstü ($ROOT_REPO, $OCI_ARCH) bulunamadı; botların bilgisayarı olmadan kuruluyor." \
      "The bots' desktop ($ROOT_REPO, $OCI_ARCH) was not found; installing without the bots' computers."
    return 0
  }
  download_root "$layer" || return 0
  size_computer "$mem_mb"
  COMPUTERS=1
}

# What the sandboxes need of the kernel: user namespaces for an unprivileged user, and a TUN device for each
# sandbox's own network.
computer_host_ready() {
  local max clone
  max=$(cat /proc/sys/user/max_user_namespaces 2>/dev/null || echo 1)
  clone=$(cat /proc/sys/kernel/unprivileged_userns_clone 2>/dev/null || echo 1)
  if [ "$max" = 0 ] || [ "$clone" = 0 ]; then
    warn "Bu makinede kullanıcı ad alanları kapalı; botların bilgisayarı olmadan kuruluyor. Açıp yeniden kurmak için:
  printf 'user.max_user_namespaces=63000\nkernel.unprivileged_userns_clone=1\n' > /etc/sysctl.d/90-openrustbot.conf && sysctl --system && openrustbot update" \
      "User namespaces are off on this machine; installing without the bots' computers. To turn them on and install again:
  printf 'user.max_user_namespaces=63000\nkernel.unprivileged_userns_clone=1\n' > /etc/sysctl.d/90-openrustbot.conf && sysctl --system && openrustbot update"
    return 1
  fi
  if [ ! -c /dev/net/tun ]; then
    warn "/dev/net/tun yok (bazı kapsayıcı tabanlı VPS'lerde olmaz); botların bilgisayarı olmadan kuruluyor." \
      "There is no /dev/net/tun (some container-based VPSes lack it); installing without the bots' computers."
    return 1
  fi
}

# The registry's token for reading the desktop image, which anyone may read: the image is public.
registry_token() {
  curl -fsS "$REGISTRY/token?scope=repository:$ROOT_REPO:pull" | jq -r '.token // empty'
}

# The digest of the single layer of the desktop image (docker/computer-root.Dockerfile) TAG names for this processor,
# or a failure when there is none.
root_layer() {
  local tag=$1 token index manifest layer
  token=$(registry_token 2>/dev/null) || return 1
  index=$(curl -fsS -H "Authorization: Bearer $token" -H 'Accept: application/vnd.oci.image.index.v1+json' \
    "$REGISTRY/v2/$ROOT_REPO/manifests/$tag" 2>/dev/null) || return 1
  manifest=$(printf '%s' "$index" | jq -r --arg a "$OCI_ARCH" '.manifests[]? | select(.platform.architecture == $a and .platform.os == "linux") | .digest' 2>/dev/null | head -n 1)
  [ -n "$manifest" ] || return 1
  layer=$(curl -fsS -H "Authorization: Bearer $token" -H 'Accept: application/vnd.oci.image.manifest.v1+json' \
    "$REGISTRY/v2/$ROOT_REPO/manifests/$manifest" 2>/dev/null | jq -r '.layers | if length == 1 then .[0].digest else empty end' 2>/dev/null)
  [[ $layer =~ ^sha256:[0-9a-f]{64}$ ]] || return 1
  printf '%s' "$layer"
}

# Downloads the desktop's file system, the layer LAYER, checks it against its digest and unpacks it beside the one in
# use, then puts it in place. A layer already in place is not downloaded again. Called where a failure is handled, so
# errexit is off here: every step is checked by hand.
download_root() {
  local layer=$1 token have work
  step "Botların masaüstü hazırlanıyor" "Preparing the bots' desktop"
  have=$(cat "$COMPUTER_STATE/root.digest" 2>/dev/null || true)
  if [ "$have" = "$layer" ] && [ -x "$COMPUTER_STATE/root/usr/local/bin/orb-session" ]; then
    say "Botların masaüstü güncel." "The bots' desktop is up to date."
    return 0
  fi
  work=$(mktemp -d "$COMPUTER_STATE/.download.XXXXXX") || return 1
  token=$(registry_token 2>/dev/null) || token=
  if ! curl -fsSL -H "Authorization: Bearer $token" "$REGISTRY/v2/$ROOT_REPO/blobs/$layer" -o "$work/layer.tar.gz" ||
    ! printf '%s  %s\n' "${layer#sha256:}" "$work/layer.tar.gz" | sha256sum -c --status -; then
    rm -rf "$work"
    warn "Botların masaüstü indirilemedi ya da özeti tutmadı; botların bilgisayarı olmadan kuruluyor." \
      "The bots' desktop could not be downloaded or did not match its digest; installing without the bots' computers."
    return 1
  fi
  # The sandbox binds its name server's file over etc/resolv.conf, which a read-only root must already hold, and
  # gives the desktop a hosts file of its own; Docker made both as a container ran. Whatever the layer holds there
  # goes first: a link would have them written outside the root.
  if ! mkdir "$work/root" || ! tar -xzf "$work/layer.tar.gz" -C "$work/root" --numeric-owner ||
    ! rm -f "$work/root/etc/resolv.conf" "$work/root/etc/hosts" || ! : >"$work/root/etc/resolv.conf" ||
    ! printf '127.0.0.1 localhost\n::1 localhost ip6-localhost ip6-loopback\n' >"$work/root/etc/hosts" ||
    ! chmod 0755 "$work/root"; then
    rm -rf "$work"
    warn "Botların masaüstü açılamadı (disk dolu olabilir); botların bilgisayarı olmadan kuruluyor." \
      "The bots' desktop could not be unpacked (the disk may be full); installing without the bots' computers."
    return 1
  fi
  rm -f "$work/layer.tar.gz"
  local running=
  systemctl is-active --quiet openrustbot-computer 2>/dev/null && running=1
  [ -z "$running" ] || systemctl stop openrustbot-computer
  rm -rf "$COMPUTER_STATE/root.old"
  if [ -d "$COMPUTER_STATE/root" ] && ! mv "$COMPUTER_STATE/root" "$COMPUTER_STATE/root.old"; then
    rm -rf "$work"
    [ -z "$running" ] || systemctl start openrustbot-computer
    warn "Eski masaüstü yerinden alınamadı; o kalıyor." "The old desktop could not be moved aside; it stays."
    return 1
  fi
  if ! mv "$work/root" "$COMPUTER_STATE/root"; then
    [ ! -d "$COMPUTER_STATE/root.old" ] || mv "$COMPUTER_STATE/root.old" "$COMPUTER_STATE/root"
    rm -rf "$work"
    [ -z "$running" ] || systemctl start openrustbot-computer
    warn "Yeni masaüstü yerine konamadı; botların bilgisayarı olmadan kuruluyor." \
      "The new desktop could not be put in place; installing without the bots' computers."
    return 1
  fi
  printf '%s\n' "$layer" >"$COMPUTER_STATE/root.digest"
  rm -rf "$work" "$COMPUTER_STATE/root.old"
  [ -z "$running" ] || systemctl start openrustbot-computer
  return 0
}

# The computer service's memory and how many desktops run at once, from this machine: half of what is left after a
# gigabyte for the system and the server, and a gigabyte for each desktop, which leaves its browser room for a few
# tabs. Worked out again at every install and update, so a server moved to a bigger machine grows with it;
# OPENRUSTBOT_SIZING=manual in .env keeps numbers set there by hand.
size_computer() {
  [ "$(get_env OPENRUSTBOT_SIZING)" != manual ] || return 0
  local usable=$(($1 - 1024)) memory desktops
  memory=$((usable / 2))
  [ "$memory" -ge 2048 ] || memory=2048
  desktops=$((memory / 1024))
  [ "$desktops" -le 16 ] || desktops=16
  set_env ORB_COMPUTER_MEMORY "${memory}M"
  set_env ORB_COMPUTER_MAX "$desktops"
}

# Ubuntu 23.10 and later keep unprivileged programs from making user namespaces unless an AppArmor profile lets them,
# and bubblewrap (the agents' sandboxes, the computers) and Chrome's sandbox make them. The services then run under
# openrustbot-userns, a profile that confines nothing and allows that. Where AppArmor is off or leaves user namespaces
# alone (Ubuntu 22.04, Debian), none is needed. APPARMOR is the profile's name, or empty.
APPARMOR=
host_apparmor() {
  local enabled restricted
  APPARMOR=
  enabled=$(cat /sys/module/apparmor/parameters/enabled 2>/dev/null || echo N)
  restricted=$(cat /proc/sys/kernel/apparmor_restrict_unprivileged_userns 2>/dev/null || echo 0)
  [ "$enabled" = Y ] && [ "$restricted" = 1 ] || return 0
  local profile
  profile=$(mktemp)
  cat >"$profile" <<'EOF'
# Written by the OpenRustBot installer. The OpenRustBot services run under it: it confines nothing, and lets them
# and what they start make the user namespaces their sandboxes are made of, which this system otherwise refuses.
abi <abi/4.0>,
include <tunables/global>

profile openrustbot-userns flags=(unconfined) {
  userns,

  include if exists <local/openrustbot-userns>
}
EOF
  if ! command -v apparmor_parser >/dev/null 2>&1 || ! apparmor_parser -QK "$profile" >/dev/null 2>&1; then
    rm -f "$profile"
    warn "AppArmor openrustbot-userns profilini kabul etmedi; botların komutları kendi sandbox'larında çalışamayabilir." \
      "AppArmor did not take the openrustbot-userns profile; bots' commands may not run in their sandboxes."
    return 0
  fi
  install -m 0644 "$profile" /etc/apparmor.d/openrustbot-userns
  rm -f "$profile"
  if apparmor_parser -r /etc/apparmor.d/openrustbot-userns >/dev/null 2>&1; then
    APPARMOR=openrustbot-userns
  else
    warn "openrustbot-userns profili yüklenemedi; botların komutları kendi sandbox'larında çalışamayabilir." \
      "The openrustbot-userns profile could not be loaded; bots' commands may not run in their sandboxes."
  fi
}

# The settings both services read, and their units. Written at every install and update; changes there are lost:
# settings go in .env.
write_services() {
  step "Servisler yazılıyor" "Writing the services"
  local port
  port=$(server_port)
  set_env OPENRUSTBOT_EDGE "$EDGE"
  set_env OPENRUSTBOT_PORT "$port"
  set_env OPENRUSTBOT_DOMAIN "$DOMAIN"
  set_env OPENRUSTBOT_INSTALL_LANG "$UI"
  set_env OPENRUSTBOT_COMPUTER_RUNS "$COMPUTERS"

  # What the server reads. Its agents' home is apart from its data; the agents' own command line tools, installed
  # with the home's .local/bin, come first. The server takes requests for its public name only, and puts that address
  # in the pairing links phones scan; left out without a name.
  {
    printf '# Written by install.sh at every install and update; changes here are lost.\n'
    printf 'OPENRUSTBOT_DATA_DIR=%s\n' "$DATA"
    printf 'OPENRUSTBOT_LISTEN=127.0.0.1:%s\n' "$port"
    printf 'OPENRUSTBOT_DRAIN_SECS=1500\n'
    printf 'HOME=%s\n' "$AGENT_HOME"
    printf 'PATH=%s/.local/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin\n' "$AGENT_HOME"
    printf 'LANG=C.UTF-8\n'
    [ -z "$DOMAIN" ] || printf 'OPENRUSTBOT_PUBLIC_URL=https://%s\n' "$DOMAIN"
    if [ "$COMPUTERS" = 1 ]; then
      printf 'OPENRUSTBOT_DOCKER=%s/current/orb-docker\n' "$DIR"
      printf 'OPENRUSTBOT_COMPUTER_SOCKET=%s/sock\n' "$COMPUTER_SOCKET_DIR"
    fi
  } >"$DIR/server.env"
  chmod 0644 "$DIR/server.env"

  local apparmor_line=
  [ -z "$APPARMOR" ] || apparmor_line="AppArmorProfile=$APPARMOR"
  local after=network-online.target wants=network-online.target door_path=
  if [ "$COMPUTERS" = 1 ]; then
    after="$after openrustbot-computer.service"
    wants="$wants openrustbot-computer.service"
    door_path="ReadWritePaths=-$COMPUTER_SOCKET_DIR"
  fi

  # No ProtectKernelTunables, ProtectProc or private user namespaces: they lay mounts over /proc or take user
  # namespaces away, and bubblewrap then cannot make the sandboxes. The server waits up to 25 minutes for the turns
  # running to end before it stops, so the stop timeout is longer; only the server is asked, the rest is ended after.
  cat >/etc/systemd/system/openrustbot.service <<EOF
# Written by install.sh at every install and update; changes here are lost.
[Unit]
Description=OpenRustBot server
Wants=$wants
After=$after

[Service]
Type=simple
User=$USER_NAME
Group=$USER_NAME
EnvironmentFile=$DIR/server.env
WorkingDirectory=$DATA
ExecStart=$DIR/current/openrustbot-server
Restart=on-failure
RestartSec=5
KillMode=mixed
TimeoutStopSec=30min
UMask=0077
LimitNOFILE=65536
NoNewPrivileges=yes
PrivateTmp=yes
ProtectSystem=strict
ProtectHome=yes
ReadWritePaths=$STATE
$door_path
CapabilityBoundingSet=
RestrictSUIDSGID=yes
LockPersonality=yes
$apparmor_line

[Install]
WantedBy=multi-user.target
EOF

  if [ "$COMPUTERS" = 1 ]; then
    {
      printf '# Written by install.sh at every install and update; changes here are lost.\n'
      printf 'ORB_COMPUTER_DATA=%s/data\n' "$COMPUTER_STATE"
      printf 'ORB_COMPUTER_ROOT=%s/root\n' "$COMPUTER_STATE"
      printf 'OPENRUSTBOT_COMPUTER_SOCKET=%s/sock\n' "$COMPUTER_SOCKET_DIR"
      printf 'ORB_COMPUTER_MAX=%s\n' "$(get_env ORB_COMPUTER_MAX)"
    } >"$DIR/computer.env"
    chmod 0644 "$DIR/computer.env"
    # The filter that keeps the bots' computers off private networks, this machine's own included (see
    # apps/computer/src/fence.rs): systemd keeps it on every process of the service, the sandboxes too. A release
    # from before the filter cannot print it; the computers then run as they did, and the next update brings it.
    local fence
    if ! fence=$("$DIR/current/openrustbot-computer" fence --systemd 2>/dev/null); then
      fence=
      warn "Bu sürümde bot bilgisayarlarının ağ süzgeci yok; bilgisayarlar özel ağlara ulaşabilir. Sonraki güncelleme getirir." \
        "This release has no network filter for the bots' computers; they can reach private networks until the next update."
    fi
    # Its socket folder is shared with the server's group: the server reaches the service's socket there and opens
    # its own door beside it. Kept across restarts of the service, so the server's door stays where it was made.
    cat >/etc/systemd/system/openrustbot-computer.service <<EOF
# Written by install.sh at every install and update; changes here are lost.
[Unit]
Description=OpenRustBot bots' computers
Wants=network-online.target
After=network-online.target

[Service]
Type=simple
User=$COMPUTER_USER
Group=$USER_NAME
EnvironmentFile=$DIR/computer.env
WorkingDirectory=$COMPUTER_STATE/data
ExecStart=$DIR/current/openrustbot-computer serve
Restart=on-failure
RestartSec=5
KillMode=mixed
TimeoutStopSec=30
RuntimeDirectory=openrustbot-computer
RuntimeDirectoryMode=0770
RuntimeDirectoryPreserve=yes
UMask=0077
MemoryMax=$(get_env ORB_COMPUTER_MEMORY)
TasksMax=8192
NoNewPrivileges=yes
PrivateTmp=yes
ProtectSystem=strict
ProtectHome=yes
ReadWritePaths=$COMPUTER_STATE/data
CapabilityBoundingSet=
RestrictSUIDSGID=yes
LockPersonality=yes
$apparmor_line
$fence

[Install]
WantedBy=multi-user.target
EOF
  else
    rm -f "$DIR/computer.env"
  fi
  systemctl daemon-reload
}

write_caddy() {
  [ "$EDGE" = caddy ] || return 0
  ensure_caddy
  cat >/etc/caddy/Caddyfile <<EOF
$OWN_CADDYFILE_MARK at every install and update; changes here are lost.
{
	# The admin API would listen on this machine's loopback, where a bot's commands could change what Caddy serves.
	admin off
}

$DOMAIN {
	# Browsers that have once opened the site go straight to HTTPS from then on, so a network in the middle
	# cannot keep them on plain HTTP and read the session.
	header >Strict-Transport-Security "max-age=31536000"
	reverse_proxy 127.0.0.1:$(get_env OPENRUSTBOT_PORT)
}
EOF
}

# Caddy listens on the machine itself, so its own firewall decides whether 80 and 443 reach it. With ufw on they are
# opened; another firewall is left to its owner.
open_web_ports() {
  [ "$EDGE" = caddy ] || return 0
  command -v ufw >/dev/null 2>&1 && ufw status 2>/dev/null | grep -q '^Status: active' || return 0
  ufw allow 80/tcp >/dev/null
  ufw allow 443/tcp >/dev/null
  ufw allow 443/udp >/dev/null
}

# Whether the computer service runs and has made its socket within twenty seconds. A unit that fails its self-check
# restarts over and over, which systemd reports as started.
computer_answers() {
  for _ in $(seq 20); do
    systemctl is-active --quiet openrustbot-computer && [ -S "$COMPUTER_SOCKET_DIR/sock" ] && return 0
    sleep 1
  done
  return 1
}

start_services() {
  step "Servisler başlatılıyor" "Starting the services"
  if [ "$COMPUTERS" = 1 ]; then
    systemctl enable openrustbot-computer >/dev/null 2>&1
    systemctl restart openrustbot-computer || true
    if ! computer_answers; then
      # The server comes up without them rather than not at all.
      warn "Botların bilgisayarı başlamadı (kayıtlar: sudo openrustbot logs computer); sunucu onsuz başlatılıyor." \
        "The bots' computers did not start (logs: sudo openrustbot logs computer); starting the server without them."
      COMPUTERS=0
      write_services
    fi
  fi
  if [ "$COMPUTERS" = 1 ]; then
    :
  elif [ -f /etc/systemd/system/openrustbot-computer.service ]; then
    # Turned off, or no longer possible here: the service goes, the bots' computers' files stay.
    systemctl disable --now openrustbot-computer >/dev/null 2>&1 || true
    rm -f /etc/systemd/system/openrustbot-computer.service
    systemctl daemon-reload
  fi
  systemctl enable openrustbot >/dev/null 2>&1
  systemctl restart openrustbot
  if [ "$EDGE" = caddy ]; then
    systemctl enable caddy >/dev/null 2>&1
    # A restart, not a reload: the admin API a reload goes through is off.
    systemctl restart caddy
  elif own_caddy; then
    # A Caddy this script set up before, for an installation now without one.
    systemctl disable --now caddy >/dev/null 2>&1 || true
    rm -f /etc/caddy/Caddyfile
  fi
}

# Whether the server answers within TRIES two-second tries.
answers() {
  local tries=$1 port
  port=$(get_env OPENRUSTBOT_PORT)
  for _ in $(seq "$tries"); do
    curl -fsS -o /dev/null "http://127.0.0.1:${port:-7420}/api/health" 2>/dev/null && return 0
    sleep 2
  done
  return 1
}

# Waits up to three minutes for the server. A new release that does not answer is taken back: the previous one is
# put in place and started again.
wait_healthy() {
  step "Sunucunun yanıt vermesi bekleniyor" "Waiting for the server to answer"
  if answers "${OPENRUSTBOT_WAIT_TRIES:-90}"; then
    rm -rf "$BEFORE_UPDATE"
    return 0
  fi
  if [ -L "$DIR/previous" ]; then
    warn "Yeni sürüm yanıt vermedi; önceki sürüme dönülüyor." "The new release did not answer; going back to the previous one."
    [ -z "$AUTO" ] || printf '%s\n' "$VERSION" >>"$SKIPPED"
    local failed
    failed=$(readlink "$DIR/current")
    RELEASE_DIR=$(readlink "$DIR/previous")
    ln -sfn "$RELEASE_DIR" "$DIR/.current" && mv -T "$DIR/.current" "$DIR/current"
    rm -f "$DIR/previous"
    # Gone, so installing the same version again downloads it afresh.
    [ "$failed" = "$RELEASE_DIR" ] || rm -rf "$failed"
    # The computer service started from the new release too.
    [ "$COMPUTERS" != 1 ] || systemctl restart openrustbot-computer || true
    systemctl restart openrustbot
    answers 60 && die "Önceki sürüm çalışıyor; yeni sürüm yanıt vermedi. Kayıtlar: sudo openrustbot logs server" \
      "The previous release is running; the new one did not answer. Logs: sudo openrustbot logs server"
    # The new release changed the database past what the previous one opens: the copy from before the update goes back.
    if restore_database; then
      warn "Önceki sürüm veritabanını açamadı; güncellemeden önceki kopyası geri konuyor." \
        "The previous release could not open the database; its copy from before the update is put back."
      systemctl restart openrustbot
      answers 60 && die "Önceki sürüm, güncellemeden önceki veritabanıyla çalışıyor; yeni sürüm yanıt vermedi. Kayıtlar: sudo openrustbot logs server" \
        "The previous release is running on the database from before the update; the new one did not answer. Logs: sudo openrustbot logs server"
    fi
  fi
  die "Sunucu yanıt vermedi; kayıtlar için: sudo openrustbot logs server" "The server did not answer; see the logs: sudo openrustbot logs server"
}

# Waits up to two minutes for the certificate; DNS that does not point here yet only warns, Caddy keeps trying.
wait_https() {
  step "HTTPS sertifikası bekleniyor ($DOMAIN)" "Waiting for the HTTPS certificate ($DOMAIN)"
  for _ in $(seq 40); do
    curl -fsS -o /dev/null --max-time 5 "https://$DOMAIN/api/health" && return 0
    sleep 3
  done
  warn "https://$DOMAIN henüz yanıt vermiyor. DNS kaydını ve sağlayıcının ya da makinenin güvenlik duvarında 80 ile 443'ün açık olduğunu denetleyin; Caddy denemeyi sürdürür." \
    "https://$DOMAIN does not answer yet. Check the DNS record and that the provider's or the machine's firewall lets 80 and 443 in; Caddy keeps trying."
}

# Runs a program as the server's user, in the agents' home with the server's settings and nothing else of this
# shell's environment. Extra variables to pass are named in PASS. They are set with the shell's own export, not given
# to a program on its command line, so `ps` never shows a value (the install code is one).
as_server_user() {
  local keep=() name
  for name in ${PASS:-}; do keep+=("$name=${!name:-}"); done
  (
    for name in $(compgen -e); do unset "$name" 2>/dev/null || true; done
    export HOME="$AGENT_HOME" OPENRUSTBOT_DATA_DIR="$DATA" LANG=C.UTF-8 PATH=/usr/local/bin:/usr/bin:/bin
    for name in ${keep[@]+"${keep[@]}"}; do export "$name"; done
    cd "$AGENT_HOME"
    exec setpriv --reuid="$USER_NAME" --regid="$USER_NAME" --init-groups "$@"
  )
}

# The installed server program's own commands (`link`, `login`), as the server's user.
as_server() { as_server_user "$DIR/current/openrustbot-server" "$@"; }

server_url() { printf 'http://127.0.0.1:%s' "$(get_env OPENRUSTBOT_PORT)"; }

valid_code() { [[ $1 =~ ^[A-Za-z0-9]{5}(-?[A-Za-z0-9]{5}){3}$ ]]; }

# Redeems CODE on the running server. The code goes to the program in the environment, so `ps` does not show it.
redeem_code() {
  OPENRUSTBOT_LINK_TOKEN=$1 PASS=OPENRUSTBOT_LINK_TOKEN as_server link --server "$(server_url)"
}

# Redeems the install code the command came with. A code lasts 15 minutes and the install may take longer, so a
# code that no longer works never fails the install: the summary then points at `openrustbot link`.
link_account() {
  [ -n "$INSTALL_CODE" ] || return 0
  step "Sunucu openrustbot.com hesabınıza bağlanıyor" "Linking the server to your openrustbot.com account"
  if ! valid_code "$INSTALL_CODE"; then
    warn "Komuttaki kurulum kodu geçersiz." "The install code in the command is not valid."
    return 0
  fi
  if redeem_code "$INSTALL_CODE"; then
    LINKED=1
  else
    warn "Sunucu hesabınıza bağlanamadı. Kurulum tamam; bağlamak için: sudo openrustbot link" \
      "The server could not be linked to your account. The install is complete; to link it: sudo openrustbot link"
  fi
}

require_running() {
  systemctl is-active --quiet openrustbot || die "Sunucu çalışmıyor: sudo openrustbot restart" "The server is not running: sudo openrustbot restart"
}

# `openrustbot link`: asks for a code from the account's "Add a server" page, at the terminal.
link_interactive() {
  local code=${INSTALL_CODE:-}
  if [ -z "$code" ]; then
    has_tty || die "Kod sorulacak terminal yok; komutu bir terminalden çalıştırın." "No terminal to ask for the code on; run the command from a terminal."
    say "openrustbot.com'da hesabınızın \"Sunucu ekle\" sayfası bir kurulum kodu verir." \
      "Your account's \"Add a server\" page on openrustbot.com gives an install code."
    printf '%s ' "$(t 'Kurulum kodu:' 'Install code:')" >/dev/tty
    IFS= read -r code </dev/tty
  fi
  code=$(printf '%s' "$code" | tr -d '[:space:]')
  valid_code "$code" || die "Bu bir kurulum kodu değil (XXXXX-XXXXX-XXXXX-XXXXX)." "That is not an install code (XXXXX-XXXXX-XXXXX-XXXXX)."
  require_running
  redeem_code "$code" || exit 1
}

# `openrustbot login`: the server asks for the person's email and the code the account sends, and links itself.
login_interactive() {
  has_tty || die "E-posta ve kod sorulacak terminal yok; komutu bir terminalden çalıştırın." "No terminal to ask for the email and code on; run the command from a terminal."
  require_running
  as_server login --server "$(server_url)" </dev/tty
}

access_key() { cat "$DATA/access-key"; }

# `openrustbot access-key --rotate`: the running server makes another key, so what the old one opened closes at once.
access_key_command() {
  if [ -z "$ROTATE" ]; then access_key; return; fi
  require_running
  as_server access-key --rotate --server "$(server_url)"
}

# `openrustbot second-factor-off`: for an owner who lost both the phone and the recovery codes.
second_factor_off() {
  require_running
  as_server second-factor --off --server "$(server_url)"
}

claude_login() {
  local claude
  claude=$( (ls -d "$DATA"/runtimes/claude/*/package/claude 2>/dev/null || true) | tail -n 1)
  [ -n "$claude" ] ||
    die "Claude Code henüz kurulmadı; sunucu ilk açılışta indirir. Birkaç dakika sonra yeniden deneyin (kayıtlar: sudo openrustbot logs server)." \
      "Claude Code is not installed yet; the server downloads it on its first start. Try again in a few minutes (logs: sudo openrustbot logs server)."
  has_tty || die "Giriş için bir terminal gerekir." "The login needs a terminal."
  say "Claude Code açılıyor; içinde /login yazın, bitince /exit." "Opening Claude Code; type /login in it, then /exit."
  # In the agents' home, where the server's Claude Code reads its login.
  TERM=${TERM:-xterm-256color} DISABLE_AUTOUPDATER=1 PASS='TERM DISABLE_AUTOUPDATER' as_server_user "$claude" </dev/tty
}

units() {
  local all=(openrustbot)
  [ ! -f /etc/systemd/system/openrustbot-computer.service ] || all+=(openrustbot-computer)
  [ "$(get_env OPENRUSTBOT_EDGE)" != caddy ] || all+=(caddy)
  printf '%s\n' "${all[@]}"
}

status() {
  local unit
  for unit in $(units); do
    printf '%-22s %s\n' "$unit" "$(systemctl is-active "$unit" 2>/dev/null || true)"
  done
  say "Sürüm: $(basename "$(readlink "$DIR/current")")" "Version: $(basename "$(readlink "$DIR/current")")"
  if [ "$(get_env OPENRUSTBOT_AUTO_UPDATE)" = on ]; then
    say "Kendiliğinden güncelleme: açık" "Updates by themselves: on"
  else
    say "Kendiliğinden güncelleme: kapalı (açmak için: sudo openrustbot update --auto-update)" \
      "Updates by themselves: off (to turn them on: sudo openrustbot update --auto-update)"
  fi
  if answers 1; then
    say "Sunucu yanıt veriyor." "The server answers."
  else
    say "Sunucu yanıt vermiyor; kayıtlar için: sudo openrustbot logs server" "The server does not answer; see the logs: sudo openrustbot logs server"
  fi
}

logs() {
  local args=() name
  for name in "${REST[@]}"; do
    case $name in
      server) args+=(-u openrustbot) ;;
      computer) args+=(-u openrustbot-computer) ;;
      caddy) args+=(-u caddy) ;;
    esac
  done
  if [ ${#args[@]} -eq 0 ]; then
    for name in $(units); do args+=(-u "$name"); done
  fi
  # Followed at a terminal; without one the last lines are printed and the command returns.
  if [ -t 1 ]; then journalctl "${args[@]}" -n 200 -f; else journalctl "${args[@]}" -n 200 --no-pager; fi
}

# `openrustbot update`: fetches the newest script and hands over to it, so the new steps go with the new server.
# The tag of the newest release, from where the releases' latest/ address leads; nothing when it cannot be read.
latest_tag() {
  curl -fsS -o /dev/null -w '%{redirect_url}' "$RELEASES/latest" 2>/dev/null | sed -n 's#.*/releases/tag/\([0-9A-Za-z.+-]*\)$#\1#p'
}

# The timer that runs `auto-update`, on when the person chose updates by themselves (--auto-update) and off otherwise.
write_update_timer() {
  [ -z "$AUTO_UPDATE" ] || set_env OPENRUSTBOT_AUTO_UPDATE "$AUTO_UPDATE"
  cat >/etc/systemd/system/openrustbot-update.service <<EOF
[Unit]
Description=OpenRustBot: install a newer release when there is one
After=network-online.target
Wants=network-online.target

[Service]
Type=oneshot
# The server's stop waits for the turns running (up to its drain), then the release downloads and starts.
TimeoutStartSec=1h
ExecStart=/bin/bash $DIR/install.sh auto-update
EOF
  cat >/etc/systemd/system/openrustbot-update.timer <<EOF
[Unit]
Description=OpenRustBot: look for a newer release every hour

[Timer]
OnBootSec=15min
OnUnitActiveSec=1h
RandomizedDelaySec=10min

[Install]
WantedBy=timers.target
EOF
  systemctl daemon-reload
  if [ "$(get_env OPENRUSTBOT_AUTO_UPDATE)" = on ]; then
    systemctl enable --now openrustbot-update.timer >/dev/null 2>&1 || true
  else
    systemctl disable --now openrustbot-update.timer >/dev/null 2>&1 || true
  fi
}

# `openrustbot auto-update`, as the timer runs it: one look at the newest release, and nothing changed unless updates
# by themselves are on, the version is not pinned, the release is newer than the one running and has not failed here
# before. Then the release's own script, checked against its checksums, installs it (`upgrade`): the script that runs
# as root comes from the release it installs, not from the site.
auto_update() {
  [ "$(get_env OPENRUSTBOT_AUTO_UPDATE)" = on ] || return 0
  local pinned tag work
  pinned=$(get_env OPENRUSTBOT_VERSION)
  [ -z "$pinned" ] || [ "$pinned" = latest ] || return 0
  tag=$(latest_tag)
  [ -n "$tag" ] || return 0
  local running
  running=$(basename "$(readlink "$DIR/current")")
  # Newer only: a latest/ that points back at an older release does not take the server down to it.
  [ "${tag#v}" != "$running" ] && [ "$(printf '%s\n%s\n' "$running" "${tag#v}" | sort -V | tail -n 1)" = "${tag#v}" ] || return 0
  ! grep -qxF "$tag" "$SKIPPED" 2>/dev/null || return 0
  work=$(mktemp -d "$DIR/.update.XXXXXX")
  if ! curl -fsSL "$(asset_url "$tag" openrustbot-install.sh)" -o "$work/openrustbot-install.sh" ||
    ! curl -fsSL "$(asset_url "$tag" openrustbot-server-linux.sha256)" -o "$work/sums" ||
    ! (cd "$work" && grep ' openrustbot-install.sh$' sums | sha256sum -c --status -) ||
    ! bash -n "$work/openrustbot-install.sh"; then
    rm -rf "$work"
    # A release whose script is not attached yet (it is attached after the release is published) is looked at again.
    warn "$tag kendiliğinden kurulamadı: betiği indirilemedi ya da sağlama toplamını tutmadı." \
      "$tag was not installed by itself: its script could not be downloaded or did not match its checksum."
    return 0
  fi
  install -m 755 "$work/openrustbot-install.sh" "$DIR/install.sh"
  rm -rf "$work"
  exec bash "$DIR/install.sh" upgrade --version "$tag" --yes
}

# `install.sh upgrade --version TAG`, the timer's install: the whole install of that release, as `update` makes it,
# with the settings the last install kept. The version is not pinned by it, and a release that does not answer is
# taken back and not tried again.

# Only one of the commands that change the installation runs at a time: the timer's and a person's `update` would
# otherwise switch releases under each other. The script a command hands on to (`exec`) holds the same lock.
LOCK=/run/openrustbot-install.lock
take_lock() {
  [ -z "${OPENRUSTBOT_LOCKED:-}" ] || return 0
  exec 9>"$LOCK"
  if ! flock -n 9; then
    # The timer looks again in an hour.
    [ -z "$AUTO" ] || exit 0
    die "OpenRustBot'u başka bir kurulum ya da güncelleme değiştiriyor; o bitince yeniden deneyin." \
      "Another install or update is changing OpenRustBot; try again once it ends."
  fi
  export OPENRUSTBOT_LOCKED=1
}

update() {
  local tmp
  tmp=$(mktemp)
  step "En son kurulum betiği indiriliyor" "Fetching the newest installer"
  curl -fsSL "$SCRIPT_URL" -o "$tmp" || { rm -f "$tmp"; die "$SCRIPT_URL indirilemedi." "Could not download $SCRIPT_URL."; }
  bash -n "$tmp" || { rm -f "$tmp"; die "İndirilen betik bozuk." "The downloaded script is broken."; }
  install -m 755 "$tmp" "$DIR/install.sh"
  rm -f "$tmp"
  local args=(--yes)
  [ -z "$VERSION" ] || args+=(--version "$VERSION")
  case $WEB in caddy) args+=(--web) ;; none) args+=(--no-web) ;; esac
  case $COMPUTER in 1) args+=(--computer) ;; 0) args+=(--no-computer) ;; esac
  case $AUTO_UPDATE in on) args+=(--auto-update) ;; off) args+=(--no-auto-update) ;; esac
  [ -z "$DOMAIN" ] || args+=(--domain "$DOMAIN")
  [ -z "$LANG_GIVEN" ] || args+=(--lang "$UI")
  exec bash "$DIR/install.sh" install "${args[@]}"
}

# `openrustbot uninstall`: the services, their units and the programs go; the data stays unless --purge is given.
uninstall() {
  local purge=
  case " ${REST[*]:-} " in *" --purge "*) purge=1 ;; esac
  if [ -z "$ASSUME_YES" ]; then
    has_tty || die "Onay sorulacak terminal yok; --yes ile çalıştırın." "No terminal to confirm on; run it with --yes."
    if [ -n "$purge" ]; then
      printf '%s ' "$(t "OpenRustBot ve BÜTÜN verisi ($STATE, $COMPUTER_STATE) silinsin mi? [e/H]" "Remove OpenRustBot and ALL its data ($STATE, $COMPUTER_STATE)? [y/N]")" >/dev/tty
    else
      printf '%s ' "$(t 'OpenRustBot kaldırılsın mı (veriler kalır)? [e/H]' 'Remove OpenRustBot (the data stays)? [y/N]')" >/dev/tty
    fi
    local answer
    IFS= read -r answer </dev/tty
    case $answer in [eEyY]*) ;; *) exit 1 ;; esac
  fi
  step "Kaldırılıyor" "Removing"
  systemctl disable --now openrustbot openrustbot-computer openrustbot-update.timer >/dev/null 2>&1 || true
  rm -f /etc/systemd/system/openrustbot.service /etc/systemd/system/openrustbot-computer.service \
    /etc/systemd/system/openrustbot-update.service /etc/systemd/system/openrustbot-update.timer
  systemctl daemon-reload
  if own_caddy; then
    systemctl disable --now caddy >/dev/null 2>&1 || true
    rm -f /etc/caddy/Caddyfile
  fi
  if [ -f /etc/apparmor.d/openrustbot-userns ]; then
    apparmor_parser -R /etc/apparmor.d/openrustbot-userns >/dev/null 2>&1 || true
    rm -f /etc/apparmor.d/openrustbot-userns
  fi
  rm -f /usr/local/bin/openrustbot
  rm -rf "$DIR"
  if [ -n "$purge" ]; then
    rm -rf "$STATE" "$COMPUTER_STATE"
    userdel "$COMPUTER_USER" >/dev/null 2>&1 || true
    userdel "$USER_NAME" >/dev/null 2>&1 || true
    groupdel "$USER_NAME" >/dev/null 2>&1 || true
    say "OpenRustBot ve verisi kaldırıldı." "OpenRustBot and its data were removed."
  else
    say "OpenRustBot kaldırıldı. Veriler duruyor: $STATE ve $COMPUTER_STATE (silmek için: sudo rm -rf $STATE $COMPUTER_STATE)." \
      "OpenRustBot was removed. The data stays: $STATE and $COMPUTER_STATE (to delete it: sudo rm -rf $STATE $COMPUTER_STATE)."
  fi
  say "Kurulumun eklediği paketler (Chrome, Caddy ve diğerleri) yerinde bırakıldı." "The packages the install added (Chrome, Caddy and others) were left in place."
}

summary() {
  printf '\n'
  say "OpenRustBot hazır." "OpenRustBot is ready."
  if [ "$EDGE" = caddy ]; then
    say "  Adres:           https://$DOMAIN" "  Address:     https://$DOMAIN"
  else
    say "  Adres:           $(server_url) (yalnızca bu makineden)" "  Address:     $(server_url) (from this machine only)"
  fi
  if [ "$COMPUTERS" = 1 ]; then
    say "  Botların bilgisayarı: açık, aynı anda $(get_env ORB_COMPUTER_MAX) masaüstü" \
      "  Bots' computers: on, $(get_env ORB_COMPUTER_MAX) desktops at once"
  else
    say "  Botların bilgisayarı: kapalı; botlar sunucunun tarayıcısıyla gezinir" \
      "  Bots' computers: off; bots browse with the server's browser"
  fi
  # Shown only at a terminal: from cloud-init the output lands in a log file.
  if [ -t 1 ]; then
    say "  Erişim anahtarı: $(access_key)" "  Access key:  $(access_key)"
  else
    say "  Erişim anahtarı: sudo openrustbot access-key ile görün" "  Access key:  see it with sudo openrustbot access-key"
  fi
  printf '\n'
  if [ -n "$LINKED" ]; then
    say "Sunucu openrustbot.com hesabınıza bağlandı; davet ettiğiniz kişiler hesaplarıyla girebilir." \
      "The server is linked to your openrustbot.com account; people you invite sign in with their accounts."
  else
    say "İsteğe bağlı: davet ettiğiniz kişilerin hesaplarıyla girmesi için openrustbot.com hesabınıza bağlayın: sudo openrustbot login" \
      "Optional: to let people you invite sign in with their accounts, link it to your openrustbot.com account: sudo openrustbot login"
  fi
  say "Claude Code girişi için (sunucu ilk açılışta indirdikten sonra): sudo openrustbot claude-login" \
    "For Claude Code's login (once the server has downloaded it on its first start): sudo openrustbot claude-login"
  say "Komutlar: openrustbot status | logs | update | restart | access-key | login | link | claude-login | uninstall" \
    "Commands: openrustbot status | logs | update | restart | access-key | login | link | claude-login | uninstall"
  say "Yedek: uygulamadaki şifreli yedek, ya da sunucu dururken $DATA klasörü." \
    "Backups: the sealed backup in the app, or the $DATA folder while the server is stopped."
}

install_server() {
  check_os
  check_arch
  ensure_base_packages
  check_resources
  install -d -m 0755 "$DIR"
  save_script
  choose_edge
  choose_domain
  local tag
  tag=${VERSION:-$(get_env OPENRUSTBOT_VERSION)}
  tag=${tag:-latest}
  if [ -n "$AUTO" ]; then
    [ -n "$VERSION" ] || die "upgrade --version ister" "upgrade needs --version"
  else
    set_env OPENRUSTBOT_VERSION "$tag"
  fi
  download_programs "$tag"
  # A tag that names the release already running (its programs say the same version) changes nothing.
  if [ -n "$AUTO" ] && [ "$(readlink -f "$RELEASE_DIR")" = "$(readlink -f "$DIR/current")" ]; then
    say "$VERSION zaten kurulu." "$VERSION is already installed."
    return 0
  fi
  step "Sunucunun paketleri kuruluyor" "Installing the server's packages"
  server_packages
  ensure_chrome
  ensure_users
  host_apparmor
  prepare_computer
  switch_release
  write_services
  write_update_timer
  write_caddy
  start_services
  open_web_ports
  wait_healthy
  prune_releases
  # Before the certificate: the code's 15 minutes are not spent waiting for it.
  link_account
  [ "$EDGE" != caddy ] || wait_https
  summary
}

main() {
  parse_args "$@"
  require_root
  # Before any command reads or changes the folder: a Docker installation's `update` has already put this script in
  # it, and every command would otherwise say that nothing is installed.
  refuse_docker_install
  # An installed server keeps the language it was installed in, unless --lang says otherwise.
  if [ -z "$LANG_GIVEN" ]; then
    local saved
    saved=$(get_env OPENRUSTBOT_INSTALL_LANG)
    [ -z "$saved" ] || UI=$saved
  fi
  case $COMMAND in
    install) take_lock; install_server ;;
    update) require_installed; take_lock; update ;;
    upgrade) require_installed; AUTO=1; take_lock; install_server ;;
    auto-update) require_installed; AUTO=1; take_lock; AUTO=; auto_update ;;
    status) require_installed; status ;;
    logs) require_installed; logs ;;
    restart) require_installed; systemctl restart openrustbot ;;
    access-key) require_installed; access_key_command ;;
    second-factor-off) require_installed; second_factor_off ;;
    login) require_installed; login_interactive ;;
    link) require_installed; link_interactive ;;
    claude-login) require_installed; claude_login ;;
    uninstall) require_installed; uninstall ;;
  esac
}

main "$@"
