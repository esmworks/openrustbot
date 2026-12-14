# syntax=docker/dockerfile:1
# The bots' desktop file system as one layer, for a server set up without Docker: its installer downloads this image's
# single layer and unpacks it as the computers' root (ORB_COMPUTER_ROOT), with no layers to put together and no Docker
# to read them. Not a container to run. COMPUTER is the computer image this was made from (docker/computer.Dockerfile),
# by digest, so the two are the same build.
ARG COMPUTER
FROM ${COMPUTER} AS computer

FROM scratch
COPY --from=computer / /
