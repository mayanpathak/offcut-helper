#!/usr/bin/env bash
# Makes the fake YouTube's media templates and stand-in files (contract §10),
# checked in under crates/fake-ytdlp/samples/. Run it again only to change
# them; the tests never run it. Needs ffmpeg on PATH (any recent build with
# libx264, aac and libwebp).
#
# Templates are fragmented MP4 in YouTube's layout: an init part (ftyp +
# moov), then exactly one fragment (moof + mdat). The fake YouTube repeats
# the fragment to make a file of any length and writes the index (sidx).
#   video: 5 s a fragment, keyframe first, no B-frames;
#   sound: 430 AAC frames a fragment (9.984 s, as YouTube's are).
# Joined stand-ins (normal MP4, 10 s, named .standin so no *.mp4 is ever staged) are what `--fake` hands back as a
# joined file, since the fake helper runs without ffmpeg (contract §11).
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
out="$here/crates/fake-ytdlp/samples"
mkdir -p "$out"
cd "$out"
ff() { ffmpeg -nostdin -hide_banner -loglevel error -y "$@"; }
frag="+frag_keyframe+empty_moov+default_base_moof"

for spec in 1080:30 720:30 1080:60 720:60; do
  h="${spec%%:*}"; fps="${spec##*:}"; w=$(( h * 16 / 9 ))
  ff -f lavfi -i "testsrc2=size=${w}x${h}:rate=${fps}" -t 5 \
    -c:v libx264 -profile:v high -pix_fmt yuv420p -preset veryfast \
    -b:v 30k -maxrate 40k -bufsize 80k -g $(( fps * 5 )) -keyint_min $(( fps * 5 )) \
    -sc_threshold 0 -bf 0 -an -map_metadata -1 -movflags "$frag" -f mp4 "v${h}p${fps}.tpl"
done
ff -f lavfi -i "sine=frequency=440:sample_rate=44100" -af "volume=0.1" \
  -frames:a 430 -c:a aac -b:a 24k -ac 2 -map_metadata -1 -movflags "$frag" -f mp4 "a.tpl"

# The joined stand-ins: 10 s of the same picture and sound.
for spec in 1080:30 720:30 1080:60 720:60; do
  h="${spec%%:*}"; fps="${spec##*:}"; w=$(( h * 16 / 9 ))
  ff -f lavfi -i "testsrc2=size=${w}x${h}:rate=${fps}" \
    -f lavfi -i "sine=frequency=440:sample_rate=44100" -t 10 \
    -c:v libx264 -profile:v high -pix_fmt yuv420p -preset veryfast \
    -b:v 30k -maxrate 40k -bufsize 80k -g $(( fps * 5 )) -bf 0 \
    -af "volume=0.1" -c:a aac -b:a 24k -ac 2 -map_metadata -1 -f mp4 "joined${h}p${fps}.standin"
done

# A thumbnail and a still sheet (3 x 3 tiles of 320 x 180).
ff -f lavfi -i "color=c=0x6d28d9:size=320x180" -frames:v 1 -q:v 8 "thumb.jpg"
ff -f lavfi -i "testsrc2=size=960x540:rate=1" -frames:v 1 -c:v libwebp -quality 20 "sheet.webp"
ls -l "$out" | awk '{print $5, $9}'
