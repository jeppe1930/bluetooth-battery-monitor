#!/usr/bin/env bash
# Startar installationswizarden från WSL. Appen installeras på Windows, inte i WSL.
# Extra argument skickas vidare, t.ex. ./install.sh --silent  eller  ./install.sh --uninstall
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")"

if ! command -v python.exe >/dev/null 2>&1; then
  echo "Hittar inte python.exe. Installera Python på Windows först:" >&2
  echo "  winget.exe install Python.Python.3.12" >&2
  exit 1
fi

script="$(wslpath -w "$PWD/installer.py")"
cd /mnt/c  # undvik UNC-sökväg som arbetskatalog
exec python.exe "$script" "$@"
