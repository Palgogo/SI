#!/bin/sh
set -eu
cd "$(dirname "$0")"
case "$(docker info --format '{{json .SecurityOptions}}')" in
  *'"name=rootless"'*) ;;
  *) printf '%s\n' 'Refusing rootless-only preview against a rootful daemon.' >&2; exit 1 ;;
esac
docker network inspect bridge >/dev/null
mkdir -p studio-data
if [ ! -w studio-data ] || [ -L studio-data ]; then
  printf '%s\n' 'studio-data must be a writable local directory, not a symlink.' >&2
  exit 1
fi
docker compose -p sigamemaker-studio-preview -f compose.studio-preview-rootless.yaml up -d --build --wait --wait-timeout 90
docker compose -p sigamemaker-studio-preview -f compose.studio-preview-rootless.yaml ps
printf '%s\n' 'Private preview: http://127.0.0.1:4174 (SSH local forwarding recommended). Existing editor on 4173 is untouched.'
