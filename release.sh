#!/usr/bin/env bash
# Build dvd.vox for Windows (VST3 + CLAP) and put the zips in an output folder.
#   ./release.sh            build, package, copy to the project folder
#   ./release.sh --shots    also take fresh screenshots (needs the Xorg dummy, see README)
# The version comes from Cargo.toml.
set -euo pipefail
cd "$(dirname "$0")"

OUT="${DVD_OUT:-dist}"
V=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
NAME="dvd.vox-$V"
PKG="$(mktemp -d)"
echo "== dvd.vox $V"

echo "== Windows bundle (VST3 + CLAP)"
rm -rf target/bundled
cargo xtask bundle dvd_vox --release --target x86_64-pc-windows-gnu > "$PKG/build.log" 2>&1 || { tail -40 "$PKG/build.log"; exit 1; }
for f in target/bundled/dvd.vox.clap target/bundled/dvd.vox.vst3/Contents/x86_64-win/dvd.vox.vst3; do
  file "$f" | grep -q "PE32+" || { echo "not a Windows DLL: $f"; exit 1; }
done

echo "== package"
mkdir -p "$PKG/$NAME-windows" "$PKG/src/dvd-vox-source"
cp -r target/bundled/dvd.vox.vst3 target/bundled/dvd.vox.clap README.md LICENSE assets/FONTS.txt "$PKG/$NAME-windows/"
(cd "$PKG" && zip -qr "$NAME-windows.zip" "$NAME-windows")
cp -r src examples xtask assets .cargo Cargo.toml Cargo.lock bundler.toml README.md LICENSE release.sh "$PKG/src/dvd-vox-source/"
[ -f .gitignore ] && cp .gitignore "$PKG/src/dvd-vox-source/"
(cd "$PKG/src" && zip -qr "../$NAME-source.zip" dvd-vox-source)

if [ "${1:-}" = "--shots" ]; then
  echo "== screenshots"
  S="${DVD_SCRATCH:?set DVD_SCRATCH to the folder with nihp/ and xorg.conf}"
  cargo build --release --features standalone,demo --bin dvd_vox_standalone --target-dir target-shot \
    --config "patch.'https://github.com/robbert-vdh/nih-plug.git'.nih_plug.path='$S/nihp'" \
    --config "patch.'https://github.com/robbert-vdh/nih-plug.git'.nih_plug_egui.path='$S/nihp/nih_plug_egui'" >> "$PKG/build.log" 2>&1
  pgrep Xorg > /dev/null || { setsid Xorg :5 -config "$S/xorg.conf" -logfile "$S/xorg.log" -noreset > /dev/null 2>&1 < /dev/null & sleep 2; }
  mkdir -p "$OUT/$V-preview"
  for m in default spell radio box carrier six pmenu fft formant csine cgsm morph lfo readdev singer; do
    DISPLAY=:5 DVD_SHOT=$m timeout 12 target-shot/release/dvd_vox_standalone --backend dummy > /dev/null 2>&1 &
    APP=$!
    sleep 8
    DISPLAY=:5 import -window root -crop 1280x852+0+0 "$OUT/$V-preview/$m.png"
    wait $APP || true
  done
  cp "$OUT/$V-preview/default.png" "$OUT/dvd-vox-screenshot.png"
fi

echo "== copy to $OUT"
mkdir -p "$OUT"
cp "$PKG/$NAME-windows.zip" "$PKG/$NAME-source.zip" "$OUT/"
ls -la "$OUT/$NAME-windows.zip" "$OUT/$NAME-source.zip"
rm -rf "$PKG"
echo "== done: $NAME"
