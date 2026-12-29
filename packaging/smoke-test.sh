#!/bin/bash
# Starts the application on a folder, waits, takes a picture of the screen
# and fails if the process ended. For Linux (under xvfb-run), macOS and
# Windows (Git Bash).
#   smoke-test.sh <program> <picture.png>
set -uo pipefail

app=$1 picture=$2
wait_for=${SMOKE_WAIT:-20}
mkdir -p "$(dirname "$picture")"
dir=$(mktemp -d)
mkdir -p "$dir/folder/Documents" "$dir/folder/Pictures"
echo hello > "$dir/folder/hello.txt"
python=$(command -v python3 || command -v python)
"$python" "$(dirname "$0")/icon.py" "$dir/folder/icon.png" 256
folder=$dir/folder
export FEN_DB=$dir/test.db
if command -v cygpath >/dev/null; then
    folder=$(cygpath -w "$folder")
    FEN_DB=$(cygpath -w "$FEN_DB")
fi

"$app" --new-process "$folder" > "$dir/log.txt" 2>&1 &
pid=$!
sleep "$wait_for"

case $(uname -s) in
Darwin) screencapture -x "$picture" ;;
Linux) import -window root "$picture" ;;
*) PICTURE=$(cygpath -w "$picture") powershell -NoProfile -Command '
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $i = New-Object System.Drawing.Bitmap $b.Width, $b.Height
    [System.Drawing.Graphics]::FromImage($i).CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
    $i.Save($env:PICTURE)' ;;
esac || echo "warning: no picture"

alive=0
kill -0 "$pid" 2>/dev/null && alive=1
echo "--- output of the application"
cat "$dir/log.txt"
if [ "$alive" = 0 ]; then
    wait "$pid"
    echo "FAILED: the application ended by itself (code $?)"
    exit 1
fi
kill "$pid"
echo "OK: still running after $wait_for s"
