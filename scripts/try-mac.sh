#!/bin/bash
# Uses the finished app on a Mac as a person would, and keeps pictures of it. Fails when something does not appear.
# scripts/try-mac.sh <Ovisha Snip.app> <folder for the pictures>
app="$1/Contents/MacOS/ovisha-snip"; out="$2"; mkdir -p "$out"
data="$HOME/Library/Application Support/com.ovishatech.snip"
"$app" > "$out/app.log" 2>&1 &
pid=$!
see() { sleep "$2"; screencapture -x "$out/$1.png"; }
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
echo "--- log"; cat "$out/app.log"; cat "$data/timing.log" 2>/dev/null
echo "--- files"; find "$data" -type f | head -40
kill -0 $pid && echo "still running" || { echo "::error::The app stopped"; exit 1; }
"$app" --quit; sleep 2
if kill -0 $pid 2>/dev/null; then echo "::error::The app did not quit"; exit 1; fi
ls "$data"/*/*.png > /dev/null 2>&1 || ls "$data"/*.png > /dev/null 2>&1 || { echo "::error::The snip was not saved"; exit 1; }
