#!/usr/bin/env bash
# Builds the helper's own small ffmpeg: it only joins MP4 files (plan D-10, H12).
#
# What it is: ffmpeg's official source, built with the options below and
# nothing else. No GPL part, no "nonfree" part and no "version 3" part is
# switched on, so the result is under the LGPL, version 2.1 or later. These
# options and the source's name and checksum are the "exact build settings"
# that ffmpeg.org/legal.html asks to be offered; they are also written into
# the bundle's notices (tools/make-bundle.sh).
#
# Run it in MSYS2's MINGW64 shell (gcc, make, diff and pkg-config; no nasm
# is needed, the assembler parts are off):
#
#   MSYSTEM=MINGW64 CHERE_INVOKING=1 /c/msys64/usr/bin/bash.exe -lc \
#     "tools/build-ffmpeg.sh <ffmpeg-X.Y.Z.tar.xz> <work folder> <output folder>"
#
# It writes <output folder>/ffmpeg.exe and <output folder>/ffmpeg-build.txt.
set -euo pipefail

SOURCE_VERSION="9.0.3"
SOURCE_SHA256="ca9648b3add91f598ae8fecdddc18d8e58adc210efff22fd14a3ed39664aa7da"

# Everything is off, then only what a stream copy from MP4 to MP4 needs:
# reading and writing files, the MP4 reader and writer, and the H.264 and
# AAC readers that tell the writer where frames begin.
CONFIGURE_FLAGS=(
  --disable-everything
  --disable-autodetect
  --disable-network
  --disable-doc
  --disable-debug
  --disable-ffplay
  --disable-ffprobe
  --disable-avdevice
  --disable-x86asm
  --disable-pthreads
  --enable-w32threads
  --enable-small
  --enable-static
  --disable-shared
  --enable-protocol=file
  --enable-demuxer=mov
  --enable-muxer=mp4
  --enable-parser=h264
  --enable-parser=aac
  --enable-bsf=aac_adtstoasc
  --enable-bsf=h264_mp4toannexb
  --extra-ldflags=-static
)

tarball="${1:?the source tarball}"
work="${2:?a work folder}"
out="${3:?an output folder}"

got="$(sha256sum "$tarball" | cut -d' ' -f1)"
if [ "$got" != "$SOURCE_SHA256" ]; then
  echo "build-ffmpeg: the source's checksum is $got, not $SOURCE_SHA256" >&2
  exit 1
fi

mkdir -p "$work" "$out"
src="$work/ffmpeg-$SOURCE_VERSION"
rm -rf "$src"
tar -xf "$tarball" -C "$work"

cd "$src"
./configure "${CONFIGURE_FLAGS[@]}"
make -j"$(nproc)" ffmpeg.exe
strip ffmpeg.exe

cp ffmpeg.exe "$out/ffmpeg.exe"
{
  echo "ffmpeg $SOURCE_VERSION, built for Offcut Helper"
  echo "source: https://ffmpeg.org/releases/ffmpeg-$SOURCE_VERSION.tar.xz"
  echo "source sha256: $SOURCE_SHA256"
  echo "compiler: $(gcc --version | head -1)"
  echo "configure: ./configure ${CONFIGURE_FLAGS[*]}"
  echo "licence, as ffmpeg's configure reports it: $(grep -m1 '^#define FFMPEG_LICENSE' config.h | cut -d'"' -f2)"
  echo "ffmpeg.exe sha256: $(sha256sum "$out/ffmpeg.exe" | cut -d' ' -f1)"
} > "$out/ffmpeg-build.txt"
cat "$out/ffmpeg-build.txt"
