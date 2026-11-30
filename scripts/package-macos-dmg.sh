#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP_NAME="Image Uploader"
BUNDLE_ID="com.image-bucket.uploader"
BIN_NAME="image-bucket-tray"

VERSION="${VERSION:-0.1.0}"
BINARY_PATH="${BINARY_PATH:-${ROOT_DIR}/target/release/${BIN_NAME}}"
OUT_DIR="${OUT_DIR:-${ROOT_DIR}/dist}"
ARCH="$(uname -m)"

if [[ ! -f "${BINARY_PATH}" ]]; then
  echo "Error: binary not found at ${BINARY_PATH}" >&2
  echo "Run: cargo build --release -p ${BIN_NAME}" >&2
  exit 1
fi

STAGING_DIR="$(mktemp -d)"
trap 'rm -rf "${STAGING_DIR}"' EXIT

APP_DIR="${STAGING_DIR}/${APP_NAME}.app"
mkdir -p "${APP_DIR}/Contents/MacOS" "${APP_DIR}/Contents/Resources"

cp "${BINARY_PATH}" "${APP_DIR}/Contents/MacOS/${BIN_NAME}"
chmod +x "${APP_DIR}/Contents/MacOS/${BIN_NAME}"

ICON_PLIST_ENTRY=""
ICON_SVG="${ROOT_DIR}/assets/icon.svg"
if [[ -f "${ICON_SVG}" ]] && command -v iconutil >/dev/null 2>&1 && command -v sips >/dev/null 2>&1; then
  ICONSET_DIR="${STAGING_DIR}/AppIcon.iconset"
  PNG_1024="${STAGING_DIR}/icon_1024.png"
  mkdir -p "${ICONSET_DIR}"

  if command -v rsvg-convert >/dev/null 2>&1; then
    rsvg-convert -w 1024 -h 1024 "${ICON_SVG}" -o "${PNG_1024}"
  elif command -v qlmanage >/dev/null 2>&1; then
    qlmanage -t -s 1024 -o "${STAGING_DIR}" "${ICON_SVG}" >/dev/null 2>&1 || true
    if [[ -f "${STAGING_DIR}/icon.svg.png" ]]; then
      mv "${STAGING_DIR}/icon.svg.png" "${PNG_1024}"
    fi
  fi

  if [[ -f "${PNG_1024}" ]]; then
    for size in 16 32 128 256 512; do
      sips -z "${size}" "${size}" "${PNG_1024}" --out "${ICONSET_DIR}/icon_${size}x${size}.png" >/dev/null
      double=$((size * 2))
      sips -z "${double}" "${double}" "${PNG_1024}" --out "${ICONSET_DIR}/icon_${size}x${size}@2x.png" >/dev/null
    done
    iconutil -c icns "${ICONSET_DIR}" -o "${APP_DIR}/Contents/Resources/AppIcon.icns"
    ICON_PLIST_ENTRY="    <key>CFBundleIconFile</key>
    <string>AppIcon</string>"
  fi
fi

cat > "${APP_DIR}/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>${APP_NAME}</string>
    <key>CFBundleDisplayName</key>
    <string>${APP_NAME}</string>
    <key>CFBundleIdentifier</key>
    <string>${BUNDLE_ID}</string>
    <key>CFBundleVersion</key>
    <string>${VERSION}</string>
    <key>CFBundleShortVersionString</key>
    <string>${VERSION}</string>
    <key>CFBundleExecutable</key>
    <string>${BIN_NAME}</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
${ICON_PLIST_ENTRY}
    <key>LSMinimumSystemVersion</key>
    <string>12.0</string>
    <key>LSUIElement</key>
    <true/>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
EOF

# Ad-hoc sign so Apple Silicon Macs accept the bundle without a Developer ID cert.
codesign --force --deep --sign - "${APP_DIR}"

DMG_ROOT="${STAGING_DIR}/dmg-root"
mkdir -p "${DMG_ROOT}" "${OUT_DIR}"
cp -R "${APP_DIR}" "${DMG_ROOT}/"
ln -s /Applications "${DMG_ROOT}/Applications"

DMG_PATH="${OUT_DIR}/Image-Uploader-${VERSION}-macos-${ARCH}.dmg"
hdiutil create \
  -volname "${APP_NAME}" \
  -srcfolder "${DMG_ROOT}" \
  -ov \
  -format UDZO \
  "${DMG_PATH}"

echo "Packaged ${DMG_PATH}"
