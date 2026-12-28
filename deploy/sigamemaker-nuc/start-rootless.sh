#!/bin/sh
set -eu
cd "$(dirname "$0")"
case "$(docker info --format '{{json .SecurityOptions}}')" in
  *'"name=rootless"'*) ;;
  *) printf '%s\n' 'Refusing rootless-only config against a rootful daemon. Use compose.yaml instead.' >&2; exit 1 ;;
esac
docker network inspect bridge >/dev/null
mkdir -p data
if [ ! -w data ]; then
  printf '%s\n' 'The rootless Docker owner cannot write ./data. Check its ownership.' >&2
  exit 1
fi
docker compose -f compose.nuc-rootless.yaml up -d --build --wait --wait-timeout 90
docker compose -f compose.nuc-rootless.yaml ps
