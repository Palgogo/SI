#!/bin/bash
# Builds sigame-<version>-linux-x64.tar.gz in deploy/linux. Needs the .NET 10 SDK.
set -euo pipefail
here=$(dirname "$(realpath "$0")"); root=$(realpath "$here/../..")
version=$(grep -oP '(?<=<SImulatorAvaloniaVersion>)[^<]+' "$root/Directory.Build.props")
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
out=$work/sigame-$version; mkdir "$out"
dotnet publish "$root/src/SImulator/SImulator.Avalonia/SImulator.Avalonia.csproj" -c Release -r linux-x64 --self-contained -o "$out/app"
cp "$here"/{sigame,open-board,sigame.desktop,sigame.svg,sigame-mime.xml} "$root/LICENSE" "$out/"
tar -C "$work" --owner=0 --group=0 -czf "$here/sigame-$version-linux-x64.tar.gz" "sigame-$version"
echo "$here/sigame-$version-linux-x64.tar.gz"
