#!/bin/bash
# Baut Siril Guide als portables Linux-AppImage.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

BIN=""
for candidate in \
    target/x86_64-unknown-linux-gnu/release/siril-guide \
    target/release/siril-guide \
    binaries/siril-guide-linux-x86_64; do
    if [ -x "$candidate" ]; then
        BIN="$candidate"
        break
    fi
done
if [ -z "$BIN" ]; then
    echo "Keine Linux-Binary gefunden – bitte zuerst cargo build --release" >&2
    exit 1
fi

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

echo "Lade appimagetool …"
curl -fsSL \
    https://github.com/AppImage/AppImageKit/releases/download/continuous/appimagetool-x86_64.AppImage \
    -o "$WORK/appimagetool.AppImage"
chmod +x "$WORK/appimagetool.AppImage"
(cd "$WORK" && ./appimagetool.AppImage --appimage-extract >/dev/null)

APPDIR="$WORK/SirilGuide.AppDir"
mkdir -p "$APPDIR/usr/bin" \
         "$APPDIR/usr/share/applications" \
         "$APPDIR/usr/share/icons/hicolor/256x256/apps"

cp "$BIN" "$APPDIR/usr/bin/siril-guide"
chmod +x "$APPDIR/usr/bin/siril-guide"
cp assets/logo.png "$APPDIR/usr/share/icons/hicolor/256x256/apps/siril-guide.png"
cp assets/logo.png "$APPDIR/siril-guide.png"

cat > "$APPDIR/usr/share/applications/siril-guide.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Siril Guide
GenericName=Astro-Stacking Assistant
Comment=Gefuehrter Astro-Stacking-Assistent auf Basis von siril-cli
Exec=siril-guide
Icon=siril-guide
Terminal=false
Categories=Graphics;
EOF
cp "$APPDIR/usr/share/applications/siril-guide.desktop" "$APPDIR/siril-guide.desktop"

cat > "$APPDIR/AppRun" <<'EOF'
#!/bin/bash
HERE="$(dirname "$(readlink -f "$0")")"
export LD_LIBRARY_PATH="$HERE/usr/lib:${LD_LIBRARY_PATH:-}"
exec "$HERE/usr/bin/siril-guide" "$@"
EOF
chmod +x "$APPDIR/AppRun"

mkdir -p binaries
echo "Baue AppImage …"
PATH="$WORK/squashfs-root/usr/bin:$PATH" \
LD_LIBRARY_PATH="$WORK/squashfs-root/usr/lib:$WORK/squashfs-root/lib" \
    "$WORK/squashfs-root/usr/bin/appimagetool" \
    "$APPDIR" "$ROOT/binaries/siril-guide-linux-x86_64.AppImage"

echo "Fertig: $ROOT/binaries/siril-guide-linux-x86_64.AppImage"
