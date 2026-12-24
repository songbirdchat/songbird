#!/usr/bin/env bash
# Release QA. A full development FFmpeg creates synthetic fixtures only.
set -euo pipefail
export LC_ALL=C
unset FFREPORT
here=$(cd "$(dirname "$0")" && pwd)
cache="$here/../target/songbird-media"
tools=${1:-"$cache/bin"}
generator=${2:?Pass the absolute path to the test-fixture FFmpeg}
tools=$(cd "$tools" && pwd)
mkdir -p "$cache"
scratch=$(mktemp -d "$cache/test.XXXXXXXX")
trap 'rm -rf "$scratch"' EXIT
cd "$scratch"

# Corrupt cached inputs must fail before configure or any network access.
mkdir -p reject/download
printf 'corrupt' > reject/download/ffmpeg-9.1.tar.xz
if "$here/build-media-tools.sh" "$scratch/reject" >reject/log 2>&1; then
  echo "Unverified source was accepted" >&2
  exit 1
fi
grep -q 'Checksum mismatch for ffmpeg' reject/log
[[ ! -e reject/bin ]]

case "$(uname -s)" in
  MINGW*|MSYS*) ext=.exe ;;
  *) ext= ;;
esac
ffmpeg="$tools/ffmpeg$ext"
ffprobe="$tools/ffprobe$ext"
base=(-hide_banner -v error -max_alloc 67108864)
input=(-protocol_whitelist file -f mov -enable_drefs 0 -use_absolute_path 0 -max_streams 16
  -probesize 8388608 -analyzeduration 5000000 -threads 2 -max_pixels 16777216)
encode=(-nostdin -xerror -filter_threads 2 -ss 250ms -t 1000ms)
map=(-map 0:V:0 -sn -dn -map_metadata -1 -map_metadata:s -1 -map_chapters -1 -threads:v 2)
fixture=(-hide_banner -loglevel error -nostdin -f lavfi -i testsrc2=s=320x240:r=24
  -f lavfi -i sine=sample_rate=44100 -t 2 -threads 2 -c:a aac)
"$generator" "${fixture[@]}" -c:v libx264 -preset ultrafast phone.mp4
"$generator" "${fixture[@]}" -c:v libx265 -preset ultrafast -tag:v hvc1 \
  -x265-params pools=none:frame-threads=1:log-level=error tablet.mov

"$ffmpeg" -hide_banner -protocols > protocols
[[ $(awk 'NF && !/:$/ {print $1}' protocols | sort -u) == file ]]
for clip in phone.mp4 tablet.mov; do
  "$ffprobe" "${base[@]}" -of json -show_entries \
    stream=codec_type,width,height,duration:stream_disposition=attached_pic:stream_side_data=rotation:format=duration \
    "${input[@]}" -i "$clip" >probe.json
  grep -q '"video"' probe.json
  grep -q '"audio"' probe.json
  "$ffmpeg" "${base[@]}" "${encode[@]}" "${input[@]}" -i "$clip" "${map[@]}" \
    -an -vf fps=6:start_time=0:round=up,hflip,vflip,crop=240:240,scale=120:120,setsar=1,hue=s=0 \
    -frames:v 6 -c:v mjpeg -q:v 3 -f image2 "$clip-%02d.jpg"
  [[ -s "$clip-01.jpg" && -s "$clip-06.jpg" ]]
  for audio in on off; do
    if [[ $audio == on ]]; then
      sound=(-map 0:a:0 -c:a aac -ac 2 -b:a 128k -ar 48000)
    else
      sound=(-an)
    fi
    result="$clip-$audio.mp4"
    "$ffmpeg" "${base[@]}" "${encode[@]}" "${input[@]}" -i "$clip" "${map[@]}" \
      "${sound[@]}" -vf 'transpose=clock,crop=240:240,scale=120:120,setsar=1,eq=contrast=0.87:brightness=0.04:saturation=0.8,colorbalance=rm=0.06:bm=-0.06' \
      -c:v libx264 -preset veryfast -crf 21 -pix_fmt yuv420p -fpsmax 30 -maxrate 8000000 \
      -bufsize 8000000 -metadata:s:v:0 rotate=0 -write_tmcd 0 -a53cc 0 -movflags +faststart \
      -fs 16777217 -t 1000ms -f mp4 "$result"
    "$ffprobe" "${base[@]}" -of json -show_entries stream=codec_name,width,height:format=duration \
      "${input[@]}" -i "$result" >result.json
    grep -q '"h264"' result.json
    grep -Eq '"width": *120' result.json
    if [[ $audio == on ]]; then grep -q '"aac"' result.json
    elif grep -q '"aac"' result.json; then echo 'Mute failed' >&2; exit 1; fi
  done
  echo "Passed $clip probe, trim, filters, six JPEG frames, sound and mute"
done
