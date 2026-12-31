#!/bin/sh
set -eu
if [ "$#" -ne 3 ] && [ "$#" -ne 4 ]; then
    echo "Usage: $0 SANS_FONT_OR_NOTO_SANS_DIR KATEX_FONT_DIR NewCMMath-Regular.otf [NOTO_SERIF_DIR]" >&2
    exit 2
fi
root=${PAGEX_RESOURCES:-resources}
if [ -e "$root/fonts" ]; then
    echo "Already exists: $root/fonts. Choose a new PAGEX_RESOURCES directory." >&2
    exit 1
fi
mkdir -p "$root/figs"
tmp=$(mktemp -d "$root/.fonts.XXXXXX")
trap 'rm -f "$tmp"/*.ttf "$tmp"/*.ttc "$tmp"/*.otf "$tmp"/*.txt; rmdir "$tmp"' EXIT
if [ -d "$1" ]; then
    for weight in Regular Bold; do
        cp "$1/SubsetOTF/SC/NotoSansSC-$weight.otf" "$tmp/"
    done
    cp "$1/LICENSE" "$tmp/NotoSansSC-LICENSE.txt"
else
    ext=${1##*.}
    cp "$1" "$tmp/sans.$ext"
fi
cp "$2"/KaTeX_*.ttf "$tmp/"
cp "$3" "$tmp/KaTeX_CM.otf"
if [ "$#" -eq 4 ]; then
    for weight in Regular Bold; do
        cp "$4/SubsetOTF/SC/NotoSerifSC-$weight.otf" "$tmp/"
    done
    cp "$4/LICENSE" "$tmp/NotoSerifSC-LICENSE.txt"
fi
for name in Main-Regular Math-Italic AMS-Regular Size1-Regular; do
    test -s "$tmp/KaTeX_$name.ttf" || { echo "Missing KaTeX_$name.ttf" >&2; exit 1; }
done
chmod 755 "$tmp"
chmod 644 "$tmp"/*
mv "$tmp" "$root/fonts"
trap - EXIT
