#!/bin/sh
# Puts the computer service's AppArmor profile on the host, for a server that runs docker/compose.dokploy.yaml as it
# is and so has no installer to do it (docker/install.sh does the same on the servers it sets up). Without the profile
# Docker cannot start the computer service at all on a host whose AppArmor is on.
#
# It runs in a one-shot privileged container that shares the host's processes, and does its work in the host's mount
# namespace: the host's own apparmor_parser is the one that has to understand the profile, and the profile is written
# to /etc/apparmor.d, from where the host loads it again at boot, when Docker restarts the computer service without
# running this first.
set -eu

name=openrustbot-userns
if [ "${OPENRUSTBOT_APPARMOR:-}" != "$name" ]; then
  echo "OPENRUSTBOT_APPARMOR is '${OPENRUSTBOT_APPARMOR:-}': the computer service does not use the $name profile, so it is not loaded."
  exit 0
fi

host_script=$(cat <<'EOF'
set -eu
name=$1
profile=$2
target=/etc/apparmor.d/$name

# With AppArmor off Docker gives a container no profile, whatever the compose file names.
if [ "$(cat /sys/module/apparmor/parameters/enabled 2>/dev/null || echo N)" != Y ]; then
  echo "AppArmor is off on this host: the computer service runs without a profile, and none is needed."
  exit 0
fi

# Left alone when it is already there, so a deploy does not touch the host for nothing.
if [ -f "$target" ] && [ "$(cat "$target")" = "$profile" ] &&
  grep -q "^$name (" /sys/kernel/security/apparmor/profiles 2>/dev/null; then
  echo "The $name AppArmor profile is loaded and up to date."
  exit 0
fi

if ! command -v apparmor_parser >/dev/null 2>&1; then
  echo "AppArmor is on, but this host has no apparmor_parser to load the $name profile with." >&2
  echo "Install the apparmor package on the host and deploy again." >&2
  exit 1
fi

tmp=$(mktemp)
trap 'rm -f "$tmp"' EXIT
printf '%s\n' "$profile" > "$tmp"
# Tried without loading first, so a host whose AppArmor cannot take the profile is left as it was.
if ! out=$(apparmor_parser -QK "$tmp" 2>&1); then
  echo "This host's AppArmor does not take the $name profile (its user namespace rule needs AppArmor 4):" >&2
  echo "$out" >&2
  if [ "$(cat /proc/sys/kernel/apparmor_restrict_unprivileged_userns 2>/dev/null || echo 0)" = 1 ]; then
    echo "The host restricts user namespaces, so the bots' computers cannot run on it." >&2
  else
    echo "The host does not restrict user namespaces, so the computer service needs no profile:" >&2
    echo "set OPENRUSTBOT_APPARMOR=unconfined in the service's Environment tab and deploy again." >&2
  fi
  exit 1
fi

install -m 0644 "$tmp" "$target"
apparmor_parser -r "$target"
echo "Loaded the $name AppArmor profile from $target."
EOF
)

exec nsenter --target 1 --mount -- sh -c "$host_script" sh "$name" "$(cat "/opt/orb/host/$name")"
