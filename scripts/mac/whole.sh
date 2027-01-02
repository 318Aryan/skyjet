#!/bin/bash
# Speaks to the built app on GitHub's Mac and looks at what it does: whole.sh Skyjet.app folder-for-logs
# "BlackHole 2ch" is the microphone and "BlackHole 16ch" the speakers; both only pass sound on. Nobody signs in anywhere.
set -u
app=$1 out=$2 here=$(cd "$(dirname "$0")" && pwd)
export SKYJET_TRIAL=1 SKYFALL_DATA_DIR=$out/data SKYFALL_LOG=info,skyfall=trace,skyjet=trace,skyfall_voice=debug
log=$SKYFALL_DATA_DIR/skyfall.log folder="$HOME/Documents/Skyjet trial" failed=0
check() { if eval "$2"; then echo "whole: PASS $1"; else echo "whole: FAIL $1"; failed=1; fi; }
within() { local end=$((SECONDS + $1)); until eval "$2"; do [ $SECONDS -lt $end ] || return 1; sleep 0.2; done; }
picture() { screencapture -x "$out/$1.png" || true; }
say_to() { say -v Samantha -a "$1" "$2"; }
runs() { pgrep -xq "$1"; }
mkdir -p "$SKYFALL_DATA_DIR"; rm -rf "$folder"

cat > "$out/press.swift" <<'S'
import CoreGraphics
import Foundation
func key(_ c: CGKeyCode, _ d: Bool, _ f: CGEventFlags) { let e = CGEvent(keyboardEventSource: nil, virtualKey: c, keyDown: d); e?.flags = f; e?.post(tap: .cghidEventTap); usleep(20000) }
let to = CommandLine.arguments.dropFirst().compactMap { Double($0) }
if to.count == 2 {
  for t in [CGEventType.mouseMoved, .leftMouseDown, .leftMouseUp] { CGEvent(mouseEventSource: nil, mouseType: t, mouseCursorPosition: CGPoint(x: to[0], y: to[1]), mouseButton: .left)?.post(tap: .cghidEventTap); usleep(200000) }
  exit(0)
}
key(59, true, .maskControl); key(58, true, [.maskControl, .maskAlternate]); key(1, true, [.maskControl, .maskAlternate]); key(1, false, [.maskControl, .maskAlternate]); key(58, false, .maskControl); key(59, false, [])
S
swiftc -o "$out/press" "$out/press.swift"

python3 "$here/fake_ai.py" "$folder" > "$out/fake.log" 2>&1 & fake=$!
"$app/Contents/MacOS/skyjet" > "$out/first.log" 2>&1 & p=$!
within 30 "[ -n \"\$(sqlite3 '$SKYFALL_DATA_DIR/skyfall.db' \"SELECT name FROM sqlite_master WHERE name='settings'\" 2>/dev/null)\" ]"
sleep 6; "$out/press" 512 327; sleep 4; picture permissions; kill $p; wait $p 2>/dev/null
sqlite3 "$SKYFALL_DATA_DIR/skyfall.db" "INSERT OR REPLACE INTO settings VALUES(1, '{\"onboarded\":true,\"provider\":\"local\"}')"
"$app/Contents/MacOS/skyjet" > "$out/app.log" 2>&1 & p=$!
trap 'kill $p $fake 2>/dev/null' EXIT
# The models take a while to load.
sleep 40; picture start
"$out/press"
check "the shortcut opens the microphone" "within 15 \"grep -q 'microphone opened' '$log'\""
sleep 3; picture listening

check "TextEdit is not open yet" "! runs TextEdit"
t=$SECONDS; say_to "BlackHole 2ch" "Open TextEdit."
check "\"Open TextEdit\" opens it" "within 20 'runs TextEdit'"; echo "whole: $((SECONDS - t)) s with speaking"
sleep 4; picture textedit

# What the Mac itself plays is no request: now the speakers are heard by the microphone.
SwitchAudioSource -t output -s "BlackHole 2ch"; sleep 4
say "Open Calculator."
check "the Mac's own sound is not obeyed" "! within 12 'runs Calculator'"
SwitchAudioSource -t output -s "BlackHole 16ch"; sleep 4
say_to "BlackHole 2ch" "Open Calculator."
check "the same words from a person are" "within 20 'runs Calculator'"
sleep 3; picture calculator

say_to "BlackHole 2ch" "Write a short note about the rain in July and save it in my documents."
within 60 "grep -q 'Showing 1 marks' '$log'"
for i in 1 2 3 4 5 6 7 8; do picture closer$i; done
echo "whole: less motion is asked for: $(defaults read com.apple.universalaccess reduceMotion 2>/dev/null || echo no)"
# The desktop beside the window is black, also when the screen is dimmed, until the window is enlarged over it.
moved() {
  for i in 1 2 3 4 5 6 7 8; do
    sips -s format bmp "$out/closer$i.png" --out "$out/data/closer.bmp" > /dev/null && python3 - "$out/data/closer.bmp" <<'P' && return 0
import struct, sys
b = open(sys.argv[1], 'rb').read()
at, (w, h), n = struct.unpack_from('<I', b, 10)[0], struct.unpack_from('<ii', b, 18), struct.unpack_from('<H', b, 28)[0] // 8
row = (w * n + 3) // 4 * 4
px = [b[at + (y if h < 0 else h - 1 - y) * row + x * n + 1] for y in range(120, 680, 8) for x in range(740, 1000, 8)]
part = sum(p > 60 for p in px) / len(px)
print(f'whole: beside the window {part:.0%} is bright')
sys.exit(part < 0.3)
P
  done
  return 1
}
check "the view moves in on a control" moved
check "the AI task reaches the file" "within 90 \"[ -f '$folder/rain.txt' ]\""
sleep 8; picture approval
check "deleting waits for a yes" "[ -f '$folder/rain.txt' ]"
say_to "BlackHole 2ch" "Yes."; sleep 5
check "a yes in a voice that Skyjet does not know is not enough" "[ -f '$folder/rain.txt' ]"
# Where the button Allow is on the runner's screen of 1024 by 768.
"$out/press" 578 413
check "a click on Allow lets it go on" "within 20 \"[ ! -e '$folder/rain.txt' ]\""
check "into the Trash" "[ -e '$HOME/.Trash/rain.txt' ]"
check "the AI goes on in the app behind" "within 20 \"grep 'Typed 8 characters' '$out/fake.log' | grep -q 'verified[^,}]*true'\""
sleep 3; picture end
check "a recording of the screen is saved" "ls \"$HOME/Movies/Skyjet/\"*.mp4"
check "it still runs" "kill -0 $p"
cp "$log" "$out/skyfall.txt"
exit $failed
