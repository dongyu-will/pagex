#!/bin/sh
set -eu

root=${PAGEX_RESOURCES:-resources}
if [ -e "$root/fonts" ]; then
    echo "Already exists: $root/fonts. Choose a new PAGEX_RESOURCES directory." >&2
    exit 1
fi

noto_sha="f8d157532fbfaeda587e826d4cd5b21a49186f7c"
katex_version="v0.16.22"
katex_url="https://github.com/KaTeX/KaTeX/releases/download/${katex_version}/katex.tar.gz"
katex_license_url="https://raw.githubusercontent.com/KaTeX/KaTeX/${katex_version}/LICENSE"
newcm_url="https://mirrors.ctan.org/fonts/newcomputermodern/otf/NewCMMath-Regular.otf"
newcm_sha256="d66ac1cc91c55c24d3636ae2df1238076debdff51841f9893fc5419cc2df3df7"
noto_base="https://raw.githubusercontent.com/notofonts/noto-cjk/${noto_sha}"

mkdir -p "$root/figs"
tmp=$(mktemp -d "$root/.fonts.XXXXXX")
dl=$(mktemp -d "${TMPDIR:-/tmp}/pagex-fonts.XXXXXX")
cleanup() {
    rm -rf "$dl"
    if [ -d "$tmp" ]; then
        rm -f "$tmp"/*.ttf "$tmp"/*.otf "$tmp"/*.txt
        rmdir "$tmp" 2>/dev/null || true
    fi
}
trap cleanup EXIT

fetch() {
    curl --fail --show-error --location --retry 3 --connect-timeout 15 --max-time 180 \
        --output "$2" "$1"
}

sha256_file() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | awk '{print $1}'
    else
        shasum -a 256 "$1" | awk '{print $1}'
    fi
}

echo "Fetching KaTeX ${katex_version} fonts..."
fetch "$katex_url" "$dl/katex.tar.gz"
tar -xzf "$dl/katex.tar.gz" -C "$dl"
cp "$dl"/katex/fonts/KaTeX_*.ttf "$tmp/"
fetch "$katex_license_url" "$tmp/KaTeX-LICENSE.txt"

echo "Fetching NewCMMath-Regular.otf..."
fetch "$newcm_url" "$tmp/KaTeX_CM.otf"
actual_sha256=$(sha256_file "$tmp/KaTeX_CM.otf")
if [ "$actual_sha256" != "$newcm_sha256" ]; then
    echo "SHA-256 mismatch for NewCMMath-Regular.otf: expected $newcm_sha256, got $actual_sha256" >&2
    exit 1
fi

echo "Fetching Noto Serif SC & Noto Sans SC (${noto_sha})..."
for family in Serif Sans; do
    for weight in Regular Bold; do
        fetch "${noto_base}/${family}/SubsetOTF/SC/Noto${family}SC-${weight}.otf" \
            "$tmp/Noto${family}SC-${weight}.otf"
    done
    fetch "${noto_base}/${family}/LICENSE" "$tmp/Noto${family}SC-LICENSE.txt"
done

for file in \
    NotoSansSC-Regular.otf \
    NotoSansSC-Bold.otf \
    NotoSerifSC-Regular.otf \
    NotoSerifSC-Bold.otf \
    KaTeX_CM.otf \
    KaTeX_Main-Regular.ttf \
    KaTeX_Math-Italic.ttf \
    KaTeX_AMS-Regular.ttf \
    KaTeX_Size1-Regular.ttf
do
    test -s "$tmp/$file" || { echo "Missing or empty font: $file" >&2; exit 1; }
done

chmod 755 "$tmp"
chmod 644 "$tmp"/*
mv "$tmp" "$root/fonts"
trap 'rm -rf "$dl"' EXIT
echo "Installed open-source fonts to $root/fonts"
