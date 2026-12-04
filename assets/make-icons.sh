#!/bin/sh
# Make the app icons from the emblem (assets/inkreel-logo.png): a square around the trimmed
# artwork with a 4% margin, rounded corners (18%), one PNG per size. Needs ImageMagick 7.
set -eu
cd "$(dirname "$0")"
src=inkreel-logo.png
# Centre and size of the artwork once the cream paper around it is trimmed.
geo=$(magick "$src" -fuzz 12% -trim -format '%w %h %X %Y' info:)
set -- $geo
w=$1 h=$2 x=${3#+} y=${4#+}
side=$(( (w > h ? w : h) * 104 / 100 ))
cx=$(( x + w / 2 )) cy=$(( y + h / 2 ))
r=$(( side * 18 / 100 ))
magick "$src" -background "srgb(246,233,224)" -gravity NorthWest \
    -crop "${side}x${side}+$(( cx - side / 2 ))+$(( cy - side / 2 ))" +repage \
    -extent "${side}x${side}" \
    \( +clone -alpha extract -fill black -colorize 100 -fill white \
       -draw "roundrectangle 0,0 $(( side - 1 )),$(( side - 1 )) $r,$r" \) \
    -alpha off -compose CopyOpacity -composite /tmp/inkreel-icon-master.png
for n in 16 24 32 48 64 128 256 512; do
    magick /tmp/inkreel-icon-master.png -filter Lanczos -resize "${n}x${n}" -strip "icons/inkreel-$n.png"
done
cp icons/inkreel-256.png inkreel-256.png
rm /tmp/inkreel-icon-master.png
