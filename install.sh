#!/usr/bin/env bash
# Startar installationswizarden från WSL. Appen installeras på Windows, inte i WSL.
# Extra argument skickas vidare, t.ex. ./install.sh --silent  eller  ./install.sh --uninstall
set -euo pipefail
installer="$(dirname "$(readlink -f "$0")")/dist/installer.exe"

if [ ! -f "$installer" ]; then
  echo "Hittar inte dist/installer.exe. Bygg först med scripts/build.sh" >&2
  exit 1
fi
cd /mnt/c  # undvik UNC-sökväg som arbetskatalog
exec "$installer" "$@"
