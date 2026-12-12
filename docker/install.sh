#!/usr/bin/env bash
# Sets up the OpenRustBot server on a fresh Ubuntu or Debian machine in one go: Docker, the server from its
# published image, HTTPS through Caddy, and the link to the owner's openrustbot.com account. Running it again updates
# the installation and keeps its settings and data. See "On a server of your own" in README.md.
#
#   curl -fsSL https://openrustbot.com/install.sh | sudo bash
#   curl -fsSL https://openrustbot.com/install.sh | sudo bash -s -- --domain bot.example.com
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
# restart | access-key | link | claude-login | compose.
#
# Everything below is in functions and the last line calls main: piped into bash, the whole script is read before
# anything runs, so a command that reads standard input (apt, Docker's installer) cannot eat the rest of it.

set -euo pipefail

# Where the script and the server come from. Kept as single settings, so moving either to another address is a
# change of one line.
SCRIPT_URL=${OPENRUSTBOT_SCRIPT_URL:-https://openrustbot.com/install.sh}
IMAGE_REPO=${OPENRUSTBOT_IMAGE_REPO:-ghcr.io/esmworks/openrustbot-server}
COMPUTER_REPO=${OPENRUSTBOT_COMPUTER_REPO:-ghcr.io/esmworks/openrustbot-computer}
# Caddy pinned by digest: an image swapped under the tag cannot change what runs in front of the server.
CADDY_IMAGE=caddy:2.11.9-alpine@sha256:003a97808e781aa9f7e75cc2f43d34d461099031faf5e20faefb9f61126836f0

DIR=/opt/openrustbot
COMMAND=install
DOMAIN=
VERSION=
WEB=
COMPUTER=
ASSUME_YES=
LANG_GIVEN=
# An install code from openrustbot.com (see the top of the file); LINKED says whether it was redeemed.
INSTALL_CODE=${OPENRUSTBOT_INSTALL_CODE:-}
LINKED=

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
OpenRustBot sunucusunu kurar ya da günceller.

Kullanım: install.sh [komut] [seçenekler]

Komutlar:
  install        Kurar ya da kurulu sunucuyu yeniden kurar (varsayılan)
  update         Betiğin ve sunucunun en son sürümünü getirir; ayarlar ve veriler kalır
  status         Kapsayıcılar ve sunucunun yanıtı
  logs [servis]  Kayıtlar (openrustbot, caddy, computer)
  restart        Sunucuyu yeniden başlatır
  access-key     Masaüstü uygulamasının istediği erişim anahtarı
  login          Sunucuyu openrustbot.com hesabınıza bağlar: e-postanızı ve ona gelen kodu sorar
  link           openrustbot.com'daki "Sunucu ekle" sayfasından alınan kurulum koduyla sunucuyu hesaba bağlar
  claude-login   Claude Code girişini açar; içinde /login yazın
  compose ...    Bu kurulumun dosyalarıyla docker compose

Seçenekler:
  --domain AD    Sunucunun alan adı (varsayılan: genel IP adresinden bir sslip.io adı)
  --version ETİKET  Sunucu imajının etiketi (varsayılan: latest)
  --no-web       Caddy'siz kurar; sunucu yalnızca makinenin loopback adresinde dinler
  --web          Caddy'yi açar
  --computer     Botların bilgisayarını açar (8 GB bellekten başlayarak kendiliğinden açılır)
  --no-computer  Botların bilgisayarını kapatır; botlar sunucunun tarayıcısıyla gezinir
  --dir KLASÖR   Kurulum klasörü (varsayılan: /opt/openrustbot); bir makinede bir kurulum olur
  --yes          Soru sormaz
  --lang tr|en   İletilerin dili
EOF
  else
    cat <<'EOF'
Installs or updates the OpenRustBot server.

Usage: install.sh [command] [options]

Commands:
  install        Installs, or installs an installed server again (default)
  update         Fetches the newest script and server; settings and data stay
  status         Containers and the server's answer
  logs [service] Logs (openrustbot, caddy, computer)
  restart        Restarts the server
  access-key     The access key the desktop app asks for
  login          Links the server to your openrustbot.com account: asks for your email and the code sent to it
  link           Links the server to your account with an install code from openrustbot.com's "Add a server" page
  claude-login   Opens Claude Code's login; type /login in it
  compose ...    docker compose with this installation's files

Options:
  --domain NAME  The server's domain (default: an sslip.io name made from its public IP address)
  --version TAG  The server image's tag (default: latest)
  --no-web       Installs without Caddy; the server listens on the machine's loopback only
  --web          Turns Caddy on
  --computer     Turns the bots' computers on (on by themselves from 8 GB of memory)
  --no-computer  Turns the bots' computers off; bots browse with the server's browser
  --dir FOLDER   The installation folder (default: /opt/openrustbot); a machine holds one installation
  --yes          Asks nothing
  --lang tr|en   The language of the messages
EOF
  fi
}

need_value() { [ "$2" -ge 2 ] || die "$1 bir değer ister" "$1 needs a value"; }

# What follows `compose` and `logs` goes to docker compose as it is.
REST=()

parse_args() {
  # The command is the first bare word, wherever it stands: the `openrustbot` command puts --dir before it.
  local given=
  while [ $# -gt 0 ]; do
    if [ -z "$given" ]; then
      case $1 in
        install | update | status | logs | restart | access-key | login | link | claude-login | compose)
          COMMAND=$1
          given=1
          shift
          continue
          ;;
      esac
    fi
    if [ -n "$given" ] && { [ "$COMMAND" = compose ] || [ "$COMMAND" = logs ]; }; then
      # Only this script's own --dir and --lang are taken out of the compose arguments.
      case $1 in
        --dir) need_value "$1" $#; DIR=$2; shift 2 ;;
        --lang) need_value "$1" $#; UI=$2; LANG_GIVEN=1; shift 2 ;;
        *) REST+=("$1"); shift ;;
      esac
      continue
    fi
    case $1 in
      --domain) need_value "$1" $#; DOMAIN=$2; shift 2 ;;
      --version) need_value "$1" $#; VERSION=$2; shift 2 ;;
      --web) WEB=caddy; shift ;;
      --no-web) WEB=none; shift ;;
      --computer) COMPUTER=1; shift ;;
      --no-computer) COMPUTER=0; shift ;;
      --dir) need_value "$1" $#; DIR=$2; shift 2 ;;
      --yes | -y) ASSUME_YES=1; shift ;;
      --lang) need_value "$1" $#; UI=$2; LANG_GIVEN=1; shift 2 ;;
      -h | --help) usage; exit 0 ;;
      *) die "Bilinmeyen seçenek: $1 (bkz. --help)" "Unknown option: $1 (see --help)" ;;
    esac
  done
  case $UI in tr | en) ;; *) UI=en ;; esac
}

ENV_FILE() { printf '%s/.env' "$DIR"; }

# The last value of KEY in the env file, or nothing.
get_env() {
  local file
  file=$(ENV_FILE)
  [ -f "$file" ] || return 0
  sed -n "s/^$1=//p" "$file" | tail -n 1
}

# Replaces KEY's line in the env file, or appends it. The file may come to hold secrets, so it stays 0600.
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

require_root() {
  [ "$(id -u)" -eq 0 ] || die "Root olarak çalıştırın: sudo bash install.sh" "Run it as root: sudo bash install.sh"
}

require_installed() {
  [ -f "$DIR/compose.yaml" ] ||
    die "$DIR altında kurulum yok. Kurmak için: curl -fsSL $SCRIPT_URL | sudo bash" \
      "No installation in $DIR. To install: curl -fsSL $SCRIPT_URL | sudo bash"
}

compose() {
  local profiles=()
  [ "$(get_env OPENRUSTBOT_EDGE)" != caddy ] || profiles=(--profile caddy)
  docker compose --project-directory "$DIR" -f "$DIR/compose.yaml" --env-file "$(ENV_FILE)" "${profiles[@]}" "$@"
}

# The server's container id, or nothing when it is not running.
server_container() { compose ps -q openrustbot 2>/dev/null | head -n 1; }

check_os() {
  [ -r /etc/os-release ] || die "/etc/os-release yok; Ubuntu ya da Debian gerekir." "No /etc/os-release; Ubuntu or Debian is needed."
  # Read in a subshell: the file sets VERSION, which would replace the tag chosen with --version.
  local id major pretty
  # shellcheck disable=SC1091
  id=$(. /etc/os-release && printf '%s' "${ID:-}")
  # shellcheck disable=SC1091
  major=$(. /etc/os-release && v=${VERSION_ID:-} && printf '%s' "${v%%.*}")
  # shellcheck disable=SC1091
  pretty=$(. /etc/os-release && printf '%s' "${PRETTY_NAME:-}")
  case "$id" in
    ubuntu) [ "${major:-0}" -ge 22 ] || die "Ubuntu 22.04 ya da sonrası gerekir." "Ubuntu 22.04 or later is needed." ;;
    debian) [ "${major:-0}" -ge 12 ] || die "Debian 12 ya da sonrası gerekir." "Debian 12 or later is needed." ;;
    *) die "Yalnızca Ubuntu (22.04+) ve Debian (12+) destekleniyor; bu sistem: ${pretty:-$id}" \
      "Only Ubuntu (22.04+) and Debian (12+) are supported; this system: ${pretty:-$id}" ;;
  esac
}

ensure_packages() {
  local missing=()
  command -v curl >/dev/null 2>&1 || missing+=(curl)
  [ -f /etc/ssl/certs/ca-certificates.crt ] || missing+=(ca-certificates)
  command -v ip >/dev/null 2>&1 || missing+=(iproute2)
  [ ${#missing[@]} -eq 0 ] && return 0
  step "Gerekli paketler kuruluyor: ${missing[*]}" "Installing required packages: ${missing[*]}"
  DEBIAN_FRONTEND=noninteractive apt-get update -qq
  DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends "${missing[@]}" >/dev/null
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

ensure_docker() {
  if ! command -v docker >/dev/null 2>&1; then
    step "Docker kuruluyor" "Installing Docker"
    # Docker's own installer: adds Docker's apt repository and installs Engine and the compose plugin. A fresh
    # private file, not a fixed name in /tmp, where another user could have put a file or link of their own.
    local installer
    installer=$(mktemp)
    curl -fsSL https://get.docker.com -o "$installer"
    sh "$installer" >/dev/null </dev/null
    rm -f "$installer"
  fi
  systemctl enable --now docker >/dev/null 2>&1 || true
  local version
  version=$(docker version --format '{{.Server.Version}}' 2>/dev/null) ||
    die "Docker çalışmıyor: systemctl status docker" "Docker is not running: systemctl status docker"
  # Engine 24 is the oldest release Docker still patches.
  [ "${version%%.*}" -ge 24 ] ||
    die "Docker $version kurulu; 24 ya da sonrası gerekir. Güncelleyip yeniden deneyin." \
      "Docker $version is installed; 24 or later is needed. Update it and try again."
  docker compose version >/dev/null 2>&1 ||
    die "docker compose eklentisi yok: apt-get install docker-compose-plugin" \
      "The docker compose plugin is missing: apt-get install docker-compose-plugin"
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

# Whether TCP port PORT on the host is in use: by a listening socket, or published by a container (with Docker's
# userland proxy off a published port holds no socket, and Docker still refuses to publish it twice).
port_taken() {
  local port=$1
  if ss -ltnH 2>/dev/null | awk '{print $4}' | grep -Eq "[:.]$port\$"; then
    return 0
  fi
  docker ps --format '{{.Ports}}' 2>/dev/null | tr ',' '\n' | grep -Eq ":$port->[0-9]+/tcp"
}

# This installation's own container of SERVICE, also a stopped one, found by the labels Docker Compose sets.
own_container() {
  docker ps -aq --filter "label=com.docker.compose.project=openrustbot" --filter "label=com.docker.compose.service=$1" 2>/dev/null | head -n 1
}

# Compose knows a project by its name only, and compose.yaml fixes the name, so containers of that name started
# from another folder would be taken for this installation's and replaced, data volume included. The install
# stops instead; one machine runs one installation.
check_project_free() {
  local id dir
  id=$(own_container openrustbot)
  [ -n "$id" ] || return 0
  dir=$(docker inspect --format '{{index .Config.Labels "com.docker.compose.project.working_dir"}}' "$id" 2>/dev/null || true)
  [ -z "$dir" ] || [ "$(realpath -m "$dir")" = "$DIR" ] ||
    die "Bu makinede $dir klasöründen kurulmuş bir OpenRustBot zaten var; onu yönetin: sudo bash $dir/install.sh status" \
      "This machine already has OpenRustBot installed from $dir; manage that one: sudo bash $dir/install.sh status"
}

# Caddy runs on the host's network, so the host's own firewall decides whether 80 and 443 reach it (a port Docker
# publishes would pass it by). With ufw on they are opened; another firewall is left to its owner.
open_web_ports() {
  [ "$EDGE" = caddy ] || return 0
  command -v ufw >/dev/null 2>&1 && ufw status 2>/dev/null | grep -q '^Status: active' || return 0
  ufw allow 80/tcp >/dev/null
  ufw allow 443/tcp >/dev/null
  ufw allow 443/udp >/dev/null
}

# Whether ports 80 and 443 can go to this installation's Caddy: free, or held by that Caddy already.
web_ports_free() {
  [ -z "$(own_container caddy)" ] || return 0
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

# The loopback port the server is published on: the saved one, else 7420, else the first free one above it, so a
# second program on the machine that holds 7420 does not stop the install.
server_port() {
  local port
  port=$(get_env OPENRUSTBOT_PORT)
  if [ -z "$port" ]; then
    port=7420
    if [ -z "$(own_container openrustbot)" ]; then
      while port_taken "$port"; do port=$((port + 1)); done
    fi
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
exec bash "$DIR/install.sh" --dir "$DIR" "\$@"
EOF
  chmod 755 /usr/local/bin/openrustbot
}

# The bots' computers (docker/computer.Dockerfile): a Linux desktop with a browser for each bot, every one in a
# bubblewrap sandbox of its own inside one unprivileged container. --computer and --no-computer choose, and the choice
# is kept for updates; without one they run where the machine has 8 GB, which leaves room for a few desktops beside
# the server, so a smaller server does not take on a large image and a new container at an update nobody chose.
# Whatever this host lacks for them leaves the server installed without them, its bots browsing with the server's own
# Chromium, and says what to change: the next install or update tries again.
prepare_computer() {
  local chosen want mem_mb
  mem_mb=$(awk '/^MemTotal:/ { print int($2 / 1024) }' /proc/meminfo)
  # Only a choice made with the options is kept; the memory is looked at again each time.
  [ -z "$COMPUTER" ] || set_env OPENRUSTBOT_COMPUTER "$COMPUTER"
  chosen=$(get_env OPENRUSTBOT_COMPUTER)
  want=$chosen
  if [ -z "$want" ]; then
    want=0
    [ "${mem_mb:-0}" -lt 7400 ] || want=1
  fi
  # Whether this install set them up, which the compose file is written from.
  set_env OPENRUSTBOT_COMPUTER_RUNS 0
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
  local tag image box
  tag=${VERSION:-$(get_env OPENRUSTBOT_VERSION)}
  image=$COMPUTER_REPO:${tag:-latest}
  if ! docker pull --quiet "$image" >/dev/null 2>&1; then
    warn "$image indirilemedi (yayınlanmamış ya da herkese açık değil olabilir); botların bilgisayarı olmadan kuruluyor." \
      "Could not pull $image (it may not be published or not public); installing without the bots' computers."
    return 0
  fi
  # The container's seccomp and AppArmor profiles, from the image they were made for.
  box=$(docker create "$image" 2>/dev/null) || box=
  if [ -z "$box" ] || ! { docker cp "$box:/opt/orb/host/seccomp.json" "$DIR/seccomp.json" &&
    docker cp "$box:/opt/orb/host/openrustbot-userns" "$DIR/openrustbot-userns"; } >/dev/null 2>&1; then
    [ -z "$box" ] || docker rm -f "$box" >/dev/null
    warn "$image içinde ana makine dosyaları yok (bu betikten eski bir imaj); botların bilgisayarı olmadan kuruluyor." \
      "$image has no host files (an image older than this script); installing without the bots' computers."
    return 0
  fi
  docker rm -f "$box" >/dev/null
  host_apparmor || return 0
  size_computer "$mem_mb"
  set_env OPENRUSTBOT_COMPUTER_RUNS 1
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

# The AppArmor profile the container runs under, kept as OPENRUSTBOT_APPARMOR. Without AppArmor none is given. Where
# AppArmor is on but leaves user namespaces alone (Debian 12), `unconfined`: Docker's default profile refuses the
# mounts bubblewrap makes. Where it restricts them (Ubuntu 23.10 and later), the restriction covers unconfined
# processes too, so only a profile that allows them works: openrustbot-userns, loaded here.
host_apparmor() {
  local enabled restricted value=
  enabled=$(cat /sys/module/apparmor/parameters/enabled 2>/dev/null || echo N)
  restricted=$(cat /proc/sys/kernel/apparmor_restrict_unprivileged_userns 2>/dev/null || echo 0)
  if [ "$enabled" != Y ]; then
    value=
  elif [ "$restricted" != 1 ]; then
    value=unconfined
  else
    # Tried first without loading, so a host whose AppArmor is too old for the profile keeps its state.
    if ! command -v apparmor_parser >/dev/null 2>&1 || ! apparmor_parser -QK "$DIR/openrustbot-userns" >/dev/null 2>&1; then
      warn "AppArmor openrustbot-userns profilini kabul etmedi (AppArmor 4 ister: Ubuntu 24.04 ve sonrası); botların bilgisayarı olmadan kuruluyor." \
        "AppArmor did not take the openrustbot-userns profile (it needs AppArmor 4: Ubuntu 24.04 and later); installing without the bots' computers."
      return 1
    fi
    install -m 0644 "$DIR/openrustbot-userns" /etc/apparmor.d/openrustbot-userns
    if ! apparmor_parser -r /etc/apparmor.d/openrustbot-userns >/dev/null 2>&1; then
      warn "openrustbot-userns profili yüklenemedi; botların bilgisayarı olmadan kuruluyor." \
        "The openrustbot-userns profile could not be loaded; installing without the bots' computers."
      return 1
    fi
    value=openrustbot-userns
  fi
  set_env OPENRUSTBOT_APPARMOR "$value"
}

# The container's memory and how many desktops run at once, from this machine: half of what is left after a gigabyte
# for the system, Docker and Caddy, and a gigabyte for each desktop, which leaves its browser room for a few tabs.
# Worked out again at every install and update, so a server moved to a bigger machine grows with it;
# OPENRUSTBOT_SIZING=manual in .env keeps numbers set there by hand.
size_computer() {
  [ "$(get_env OPENRUSTBOT_SIZING)" != manual ] || return 0
  local usable=$(($1 - 1024)) memory desktops
  memory=$((usable / 2))
  [ "$memory" -ge 2048 ] || memory=2048
  desktops=$((memory / 1024))
  [ "$desktops" -le 16 ] || desktops=16
  set_env ORB_COMPUTER_MEMORY "${memory}m"
  set_env ORB_COMPUTER_MAX "$desktops"
}

# The computer service's part of compose.yaml, with APPARMOR (a security_opt line, or nothing) in it. seccomp.json
# is Docker's default profile with the calls bubblewrap, pasta and nsenter make; /dev/net/tun is pasta's.
computer_service() {
  cat <<EOF

  computer:
    image: $COMPUTER_REPO:\${OPENRUSTBOT_VERSION:-latest}
    pull_policy: always
    restart: unless-stopped
    security_opt:
      - no-new-privileges:true
      - seccomp=$DIR/seccomp.json
      - systempaths=unconfined
$1    cap_drop: [ALL]
    devices:
      - /dev/net/tun:/dev/net/tun
    environment:
      ORB_COMPUTER_MAX: \${ORB_COMPUTER_MAX:-2}
    volumes:
      - computer-data:/data
      - computer-socket:/run/orb-computer
    networks: [computer]
    mem_limit: \${ORB_COMPUTER_MEMORY:-2048m}
    memswap_limit: \${ORB_COMPUTER_MEMORY:-2048m}
    pids_limit: 8192
    shm_size: 1g
    stop_grace_period: 20s
EOF
}

write_files() {
  step "Ayarlar yazılıyor ($DIR)" "Writing the settings ($DIR)"
  local port tag
  port=$(server_port)
  tag=${VERSION:-$(get_env OPENRUSTBOT_VERSION)}
  tag=${tag:-latest}
  set_env OPENRUSTBOT_EDGE "$EDGE"
  set_env OPENRUSTBOT_PORT "$port"
  set_env OPENRUSTBOT_VERSION "$tag"
  set_env OPENRUSTBOT_DOMAIN "$DOMAIN"
  set_env OPENRUSTBOT_INSTALL_LANG "$UI"

  # The server takes requests for its public name only, and puts that address in the pairing links phones scan.
  # Left out without a name: an empty value would be read as a name. The image sets everything else.
  local environment=''
  [ -z "$DOMAIN" ] || environment=$'    environment:\n      OPENRUSTBOT_PUBLIC_URL: https://${OPENRUSTBOT_DOMAIN}\n'

  # The bots' computers, when prepare_computer set them up. The server reaches the service only through the socket in
  # the volume they share; the service is on a network of its own, with the internet the desktops browse and nothing
  # of the server's. Left out otherwise, so a service from an earlier install goes as an orphan, its files kept.
  local computer_mount='' computer='' computer_volumes='' computer_networks=''
  if [ "$(get_env OPENRUSTBOT_COMPUTER_RUNS)" = 1 ]; then
    local apparmor
    apparmor=$(get_env OPENRUSTBOT_APPARMOR)
    computer_mount=$'      - computer-socket:/run/orb-computer\n'
    computer=$(computer_service "${apparmor:+      - apparmor=$apparmor
}")$'\n'
    computer_volumes=$'  # Every bot\'s computer\'s files.\n  computer-data:\n  computer-socket:\n'
    computer_networks=$'\n\nnetworks:\n  computer: {}'
  fi
  cat >"$DIR/compose.yaml" <<EOF
# Written by install.sh at every install and update; changes here are lost. Settings go in .env.
name: openrustbot
services:
  openrustbot:
    image: $IMAGE_REPO:\${OPENRUSTBOT_VERSION:-latest}
    pull_policy: always
    restart: unless-stopped
    security_opt:
      - no-new-privileges:true
    # The server waits up to 25 minutes for the turns running to end before it stops; this has to be longer.
    stop_grace_period: 30m
${environment}    # The loopback only: Caddy (or the machine's own proxy) brings the internet to it, so the server's plain HTTP
    # never faces the internet.
    ports:
      - "127.0.0.1:\${OPENRUSTBOT_PORT:-7420}:7420"
    volumes:
      - openrustbot-data:/data
${computer_mount}${computer}
  caddy:
    profiles: [caddy]
    image: $CADDY_IMAGE
    restart: unless-stopped
    # On the host's network, so it reaches the server's loopback port and sees the visitors' own addresses.
    network_mode: host
    environment:
      OPENRUSTBOT_DOMAIN: \${OPENRUSTBOT_DOMAIN:-}
      OPENRUSTBOT_PORT: \${OPENRUSTBOT_PORT:-7420}
    volumes:
      - ./Caddyfile:/etc/caddy/Caddyfile:ro
      - caddy-data:/data
      - caddy-config:/config
    read_only: true
    tmpfs:
      - /tmp:size=64m
    cap_drop: [ALL]
    cap_add: [NET_BIND_SERVICE]
    security_opt:
      - no-new-privileges:true
    mem_limit: 256m
    pids_limit: 128

volumes:
  openrustbot-data:
${computer_volumes}  caddy-data:
  caddy-config:${computer_networks}
EOF

  cat >"$DIR/Caddyfile" <<'EOF'
# Written by install.sh at every install and update; changes here are lost.
{
	# Caddy runs on the host's network; its admin API would otherwise listen on the host's loopback.
	admin off
}

{$OPENRUSTBOT_DOMAIN} {
	# Browsers that have once opened the site go straight to HTTPS from then on, so a network in the middle
	# cannot keep them on plain HTTP and read the session.
	header >Strict-Transport-Security "max-age=31536000"
	reverse_proxy 127.0.0.1:{$OPENRUSTBOT_PORT:7420}
}
EOF
}

start_containers() {
  step "Sunucu imajı indiriliyor ve başlatılıyor" "Pulling the server image and starting it"
  compose pull --quiet ||
    die "$IMAGE_REPO:$(get_env OPENRUSTBOT_VERSION) indirilemedi. İmaj yayınlanmamış ya da herkese açık değil olabilir." \
      "Could not pull $IMAGE_REPO:$(get_env OPENRUSTBOT_VERSION). The image may not be published or not public."
  # A Caddy left from an install that had one goes when this one has none.
  [ "$EDGE" = caddy ] || [ -z "$(own_container caddy)" ] || docker rm -f "$(own_container caddy)" >/dev/null
  if ! compose up -d --remove-orphans; then
    [ "$(get_env OPENRUSTBOT_COMPUTER_RUNS)" = 1 ] ||
      die "Kapsayıcılar başlatılamadı (nedeni yukarıda)." "The containers could not be started (see above)."
    # Docker can refuse the computer service's limits on a host the checks above let through: the server comes up
    # without it rather than not at all.
    warn "Botların bilgisayarı başlatılamadı (nedeni yukarıda); sunucu onsuz başlatılıyor." \
      "The bots' computers could not be started (see above); starting the server without them."
    set_env OPENRUSTBOT_COMPUTER_RUNS 0
    write_files
    compose up -d --remove-orphans
  fi
}

# Whether the server answers within TRIES two-second tries (three minutes by default).
wait_healthy() {
  local tries=${1:-90} port
  port=$(get_env OPENRUSTBOT_PORT)
  step "Sunucunun yanıt vermesi bekleniyor" "Waiting for the server to answer"
  for _ in $(seq "$tries"); do
    if curl -fsS -o /dev/null "http://127.0.0.1:${port:-7420}/api/health"; then
      return 0
    fi
    sleep 2
  done
  die "Sunucu yanıt vermedi; kayıtlar için: sudo openrustbot logs" "The server did not answer; see the logs: sudo openrustbot logs"
}

# Waits up to two minutes for the certificate; DNS that does not point here yet only warns, Caddy keeps trying.
wait_https() {
  step "HTTPS sertifikası bekleniyor ($DOMAIN)" "Waiting for the HTTPS certificate ($DOMAIN)"
  for _ in $(seq 40); do
    if curl -fsS -o /dev/null --max-time 5 "https://$DOMAIN/api/health"; then
      return 0
    fi
    sleep 3
  done
  warn "https://$DOMAIN henüz yanıt vermiyor. DNS kaydını ve sağlayıcının ya da makinenin güvenlik duvarında 80 ile 443'ün açık olduğunu denetleyin; Caddy denemeyi sürdürür." \
    "https://$DOMAIN does not answer yet. Check the DNS record and that the provider's or the machine's firewall lets 80 and 443 in; Caddy keeps trying."
}

valid_code() { [[ $1 =~ ^[A-Za-z0-9]{5}(-?[A-Za-z0-9]{5}){3}$ ]]; }

# Redeems CODE on the running server. The code goes to the container in the environment, passed on by name from
# this process's own, so neither `ps` nor the container's settings show it.
redeem_code() {
  local container
  container=$(server_container)
  [ -n "$container" ] || return 1
  OPENRUSTBOT_LINK_TOKEN=$1 docker exec -e OPENRUSTBOT_LINK_TOKEN "$container" openrustbot-server link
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

# `openrustbot link`: asks for a code from the account's "Add a server" page, at the terminal.
link_interactive() {
  local code=${INSTALL_CODE:-}
  if [ -z "$code" ]; then
    [ -r /dev/tty ] || die "Kod sorulacak terminal yok; komutu bir terminalden çalıştırın." "No terminal to ask for the code on; run the command from a terminal."
    say "openrustbot.com'da hesabınızın \"Sunucu ekle\" sayfası bir kurulum kodu verir." \
      "Your account's \"Add a server\" page on openrustbot.com gives an install code."
    printf '%s ' "$(t 'Kurulum kodu:' 'Install code:')" >/dev/tty
    IFS= read -r code </dev/tty
  fi
  code=$(printf '%s' "$code" | tr -d '[:space:]')
  valid_code "$code" || die "Bu bir kurulum kodu değil (XXXXX-XXXXX-XXXXX-XXXXX)." "That is not an install code (XXXXX-XXXXX-XXXXX-XXXXX)."
  [ -n "$(server_container)" ] || die "Sunucu çalışmıyor: sudo openrustbot restart" "The server is not running: sudo openrustbot restart"
  redeem_code "$code" || exit 1
}

# `openrustbot login`: the server asks for the person's email and the code the account sends, and links itself.
login_interactive() {
  local container status=0
  [ -r /dev/tty ] || die "E-posta ve kod sorulacak terminal yok; komutu bir terminalden çalıştırın." "No terminal to ask for the email and code on; run the command from a terminal."
  container=$(server_container)
  [ -n "$container" ] || die "Sunucu çalışmıyor: sudo openrustbot restart" "The server is not running: sudo openrustbot restart"
  docker exec -it "$container" openrustbot-server login </dev/tty || status=$?
  case $status in
    0) ;;
    # An image from before `login` was there: the newest one has it.
    126 | 127) die "Bu sunucu sürümünde login yok; önce güncelleyin: sudo openrustbot update" "This server version has no login; update it first: sudo openrustbot update" ;;
    *) exit "$status" ;;
  esac
}

access_key() {
  local container
  container=$(server_container)
  [ -n "$container" ] || die "Sunucu çalışmıyor: sudo openrustbot restart" "The server is not running: sudo openrustbot restart"
  docker exec "$container" cat /data/access-key
}

claude_login() {
  local container
  container=$(server_container)
  [ -n "$container" ] || die "Sunucu çalışmıyor: sudo openrustbot restart" "The server is not running: sudo openrustbot restart"
  docker exec "$container" sh -c 'ls -d /data/runtimes/claude/*/package/claude' >/dev/null 2>&1 ||
    die "Claude Code henüz kurulmadı; sunucu ilk açılışta indirir. Birkaç dakika sonra yeniden deneyin (kayıtlar: sudo openrustbot logs)." \
      "Claude Code is not installed yet; the server downloads it on its first start. Try again in a few minutes (logs: sudo openrustbot logs)."
  say "Claude Code açılıyor; içinde /login yazın, bitince /exit." "Opening Claude Code; type /login in it, then /exit."
  # Claude Code strips login secrets from a bot's commands only through bubblewrap, which cannot run in the
  # container; the container is the boundary instead (see the image's Dockerfile).
  docker exec -it -e DISABLE_AUTOUPDATER=1 -e CLAUDE_CODE_SUBPROCESS_ENV_SCRUB=0 "$container" \
    sh -c 'exec "$(ls -d /data/runtimes/claude/*/package/claude | tail -n 1)"'
}

status() {
  compose ps
  local port
  port=$(get_env OPENRUSTBOT_PORT)
  if curl -fsS -o /dev/null "http://127.0.0.1:${port:-7420}/api/health"; then
    say "Sunucu yanıt veriyor." "The server answers."
  else
    say "Sunucu yanıt vermiyor; kayıtlar için: sudo openrustbot logs" "The server does not answer; see the logs: sudo openrustbot logs"
  fi
}

# `openrustbot update`: fetches the newest script and hands over to it, so the new compose file and steps go with
# the new server.
update() {
  local tmp
  tmp=$(mktemp)
  step "En son kurulum betiği indiriliyor" "Fetching the newest installer"
  curl -fsSL "$SCRIPT_URL" -o "$tmp" || { rm -f "$tmp"; die "$SCRIPT_URL indirilemedi." "Could not download $SCRIPT_URL."; }
  bash -n "$tmp" || { rm -f "$tmp"; die "İndirilen betik bozuk." "The downloaded script is broken."; }
  install -m 755 "$tmp" "$DIR/install.sh"
  rm -f "$tmp"
  local args=(--dir "$DIR" --yes)
  [ -z "$VERSION" ] || args+=(--version "$VERSION")
  case $WEB in caddy) args+=(--web) ;; none) args+=(--no-web) ;; esac
  case $COMPUTER in 1) args+=(--computer) ;; 0) args+=(--no-computer) ;; esac
  [ -z "$DOMAIN" ] || args+=(--domain "$DOMAIN")
  [ -z "$LANG_GIVEN" ] || args+=(--lang "$UI")
  exec bash "$DIR/install.sh" install "${args[@]}"
}

summary() {
  printf '\n'
  say "OpenRustBot hazır." "OpenRustBot is ready."
  if [ "$EDGE" = caddy ]; then
    say "  Adres:           https://$DOMAIN" "  Address:     https://$DOMAIN"
  else
    say "  Adres:           http://127.0.0.1:$(get_env OPENRUSTBOT_PORT) (yalnızca bu makineden)" \
      "  Address:     http://127.0.0.1:$(get_env OPENRUSTBOT_PORT) (from this machine only)"
  fi
  if [ "$(get_env OPENRUSTBOT_COMPUTER_RUNS)" = 1 ]; then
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
    say "İsteğe bağlı: davet ettiğiniz kişilerin hesaplarıyla girmesi için openrustbot.com hesabınıza bağlayın: sudo openrustbot link" \
      "Optional: to let people you invite sign in with their accounts, link it to your openrustbot.com account: sudo openrustbot link"
  fi
  say "Claude Code girişi için (sunucu ilk açılışta indirdikten sonra): sudo openrustbot claude-login" \
    "For Claude Code's login (once the server has downloaded it on its first start): sudo openrustbot claude-login"
  say "Komutlar: openrustbot status | logs | update | restart | access-key | link | claude-login | compose" \
    "Commands: openrustbot status | logs | update | restart | access-key | link | claude-login | compose"
  say "Yedek: $DIR/.env ile openrustbot_openrustbot-data Docker birimi, ya da uygulamadaki şifreli yedek." \
    "Backups: $DIR/.env together with the openrustbot_openrustbot-data Docker volume, or the sealed backup in the app."
}

install_server() {
  check_os
  ensure_packages
  check_resources
  ensure_docker
  check_project_free
  install -d -m 700 "$DIR"
  save_script
  choose_edge
  choose_domain
  prepare_computer
  write_files
  start_containers
  open_web_ports
  wait_healthy
  # Before the certificate: the code's 15 minutes are not spent waiting for it.
  link_account
  [ "$EDGE" != caddy ] || wait_https
  summary
}

main() {
  parse_args "$@"
  DIR=$(realpath -m "$DIR")
  require_root
  # An installed server keeps the language it was installed in, unless --lang says otherwise.
  if [ -z "$LANG_GIVEN" ]; then
    local saved
    saved=$(get_env OPENRUSTBOT_INSTALL_LANG)
    [ -z "$saved" ] || UI=$saved
  fi
  case $COMMAND in
    install) install_server ;;
    update) require_installed; update ;;
    status) require_installed; status ;;
    logs)
      require_installed
      # Followed at a terminal; without one the last lines are printed and the command returns.
      if [ -t 1 ]; then compose logs -f --tail 200 "${REST[@]}"; else compose logs --tail 200 "${REST[@]}"; fi
      ;;
    restart) require_installed; compose restart ;;
    access-key) require_installed; access_key ;;
    login) require_installed; login_interactive ;;
    link) require_installed; link_interactive ;;
    claude-login) require_installed; claude_login ;;
    compose) require_installed; compose "${REST[@]}" ;;
  esac
}

main "$@"
