#!/bin/sh
# The computer service's start in the image: as root, put the filter that keeps the bots' computers off private
# networks on this container's network (openrustbot-computer fence), then become the service's user with no
# capability left, so nothing the service or a sandbox runs can take the filter away. The filter failing stops the
# container rather than letting the computers start without it.
set -eu
/usr/local/bin/openrustbot-computer fence
exec setpriv --reuid=orb --regid=orb --init-groups --inh-caps=-all --bounding-set=-all --no-new-privs -- \
  /usr/bin/tini -- /usr/local/bin/openrustbot-computer serve "$@"
