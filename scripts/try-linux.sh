#!/bin/bash
# Installs the finished package on Linux and uses the app as a person would. Fails when something does not work.
# xvfb-run scripts/try-linux.sh <ovisha-snip .deb> <folder for the pictures>
set -u; out="$2"; mkdir -p "$out"
sudo apt-get install -y -qq "$(realpath "$1")" > /dev/null || exit 1
data="$HOME/.local/share/com.ovishatech.snip"
openbox & sleep 1
pulseaudio --start --exit-idle-time=-1; pactl load-module module-null-sink sink_name=out > /dev/null; pactl set-default-sink out
xterm -geometry 90x30+40+300 -e top & sleep 1
SNIP_TRY=1 ovisha-snip > "$out/app.log" 2>&1 & pid=$!
see() { sleep "$2"; import -window root "$out/$1.png"; }
drag() { xdotool mousemove 60 400 mousedown 1 mousemove 200 500 mousemove 500 650; sleep 0.3; xdotool mouseup 1; }
see 1-home 8
ovisha-snip --do area; sleep 3; see 2-capture 0; drag; see 3-snip 3
ovisha-snip --do record; sleep 3; drag; see 4-recording 7; ovisha-snip --do record; see 5-recorded 4
cat "$out/app.log" "$data/timing.log" 2>/dev/null | grep -v '^$\|dbind'
kill -0 $pid || { echo "::error::The app stopped"; exit 1; }
ls "$data"/captures/*.orig.png > /dev/null || { echo "::error::The snip was not saved"; exit 1; }
ffprobe -v error -show_entries stream=codec_name,width,height,duration -of csv=p=0 "$data"/captures/*.mp4 | tee "$out/video.txt"
grep -q h264 "$out/video.txt" && grep -q aac "$out/video.txt" || { echo "::error::The recording has no picture or no sound"; exit 1; }
ovisha-snip --quit; sleep 3
! kill -0 $pid 2>/dev/null || { echo "::error::The app did not quit"; exit 1; }
