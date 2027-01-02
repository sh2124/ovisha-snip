#!/bin/bash
# Uses the finished app on a Mac as a person would, and keeps pictures of it. Fails when something does not appear.
# scripts/try-mac.sh <Ovisha Snip.app> <folder for the pictures>
app="$1/Contents/MacOS/ovisha-snip"; out="$2"; mkdir -p "$out"
data="$HOME/Library/Application Support/com.ovishatech.snip"
SNIP_TRY=1 "$app" > "$out/app.log" 2>&1 &
pid=$!
see() { sleep "$2"; screencapture -x "$out/$1.png"; }
front() { osascript -e 'tell application "TextEdit" to activate'; sleep 1; }
# Waits until the app has said this for the nth time. The Macs at GitHub are slow.
said() { for _ in $(seq 60); do [ "$(grep -c "message: $1" "$out/app.log")" -ge "$2" ] && return; sleep 1; done; echo "::error::The app never said “$1” ($2)"; exit 1; }
do_() { "$app" --do "$1"; }
see 1-home 6
do_ panel; see 2-clipboard 2
do_ panel; sleep 1
do_ full; see 3-after-a-snip 3
do_ area; see 4-capture 3
osascript -e 'tell application "System Events" to key code 53'; sleep 2
do_ record; see 5-choose-recording 3
osascript -e 'tell application "System Events" to key code 53'; sleep 2
do_ settings; see 6-settings 3
# As a person: drag an area, record the screen, make a guide and take a long page.
which cliclick > /dev/null || HOMEBREW_NO_AUTO_UPDATE=1 HOMEBREW_NO_INSTALL_CLEANUP=1 brew install -q cliclick > /dev/null 2>&1
drag() { cliclick -w 60 "dd:$1" "dm:$2" "dm:$3" "du:$3"; }
seq -f "Line %g of a page that is longer than its window" 300 > "$out/page.txt"
open -a TextEdit "$out/page.txt"; sleep 4
osascript -e 'tell application "TextEdit" to set bounds of window 1 to {120, 120, 720, 620}'; front
do_ area; sleep 2; drag 150,200 300,300 600,500; said "Snip copied" 2; see 7-an-area 1
front; do_ steps; sleep 2; front; cliclick c:400,400; sleep 1; cliclick c:300,300; sleep 1; see 8-guide-running 0; do_ steps; see 9-guide 4
front
do_ scroll; sleep 2; drag 140,220 300,300 690,600; said "Snip copied" 3; see 10-long-page 1
front
do_ record; sleep 2; cliclick c:389,37; see 11-recording 6; cliclick c:400,400; sleep 3; do_ record; said "Recording copied" 1; see 12-recorded 1
for f in "$data"/captures/*.mp4; do [ -f "$f" ] || { echo "::error::There is no recording"; break; }; mdls -name kMDItemDurationSeconds -name kMDItemPixelWidth -name kMDItemCodecs "$f"; qlmanage -t -s 1000 -o "$out" "$f" > /dev/null 2>&1; done
sips -g pixelWidth -g pixelHeight "$data"/captures/*.orig.png | grep pixel
echo "--- log"; cat "$out/app.log"; cat "$data/timing.log" 2>/dev/null
echo "--- files"; find "$data" -type f | head -40
kill -0 $pid && echo "still running" || { echo "::error::The app stopped"; exit 1; }
"$app" --quit; sleep 2
if kill -0 $pid 2>/dev/null; then echo "::error::The app did not quit"; exit 1; fi
ls "$data"/*/*.png > /dev/null 2>&1 || ls "$data"/*.png > /dev/null 2>&1 || { echo "::error::The snip was not saved"; exit 1; }
ls "$data"/captures/*.mp4 > /dev/null 2>&1 || { echo "::error::The recording was not saved"; exit 1; }
! grep -q "message: No steps yet" "$out/app.log" || { echo "::error::The guide missed the clicks"; exit 1; }
