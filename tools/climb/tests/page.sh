#!/bin/sh
# Protocol fixture. The control uses fresh ASCII hex names on each invocation.
set -eu
[ "$#" -ge 3 ] || exit 2
case $1 in --root=*) root=${1#--root=} ;; *) exit 2 ;; esac
case $2 in --document=*) page=${2#--document=} ;; *) exit 2 ;; esac
if [ "$3" = --dump=pixels ]; then
	[ "$#" -eq 4 ] || exit 2
	case $4 in --font=/*/wpt-font.ttf) face=${4#--font=} ;; *) exit 2 ;; esac
	contents=$(cat "$face")
	[ "$contents" = 'WPT default face' ] || exit 2
	[ -f "$root/$page" ] || exit 1
	width=1
	case $page in
	strip.html | pixel.html)
		text=$(cat "$root/$page")
		case $text in *width:2px*) width=2 ;; esac
		color=${text#*background:\#}
		color=${color%%\"*}
		rgb=$((0x$color))
		;;
	dom/sample.html | css/a.html | css/ref.html) rgb=128 ;;
	css/b.html) rgb=OTHER ;;
	*) exit 2 ;;
	esac
	bytes=$(printf '\\0%03o\\0%03o\\0%03o' "$((rgb >> 16))" "$(((rgb >> 8) & 255))" "$((rgb & 255))")
	printf '%b\377' "$bytes"
	if [ "$width" = 2 ]; then printf '%b\377' "$bytes"; fi
	LC_ALL=C awk -v pixels="$width" 'BEGIN {
		white = sprintf("%c", 255)
		while (length(white) < 4096) white = white white
		for (n = (800 * 600 - pixels) * 4; n >= length(white); n -= length(white))
			printf "%s", white
		printf "%s", substr(white, 1, n)
	}'
	exit 0
fi
[ "$#" -eq 3 ] && [ "$3" = --dump=tests ] || exit 2
case $page in
page.html)
	awk -F '"' '
	/^test\(/ {
		status = ($0 ~ /1 \+ 1, 2/) ? 0 : CANARY
		printf "case\t%d\t", status
		for (i = 1; i <= length($2); i++) {
			n = index("0123456789abcdef", substr($2, i, 1)) - 1
			printf "%04x", (n < 10 ? 48 : 87) + n
		}
		printf "\n"
	}' "$root/$page"
	printf 'done\t0\n'
	;;
dom/sample.html)
	[ -f "$root/$page" ] || exit 1
	printf 'case\t1\td800\ncase\tSTANDARD\t0042\ncase\t0\t0041\ndone\t0\n'
	;;
*) exit 2 ;;
esac
