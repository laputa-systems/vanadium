#!/bin/sh
# Protocol fixture. The control uses fresh ASCII hex names on each invocation.
set -eu
case $1 in --root=*) root=${1#--root=} ;; *) exit 2 ;; esac
case $2 in --document=*) page=${2#--document=} ;; *) exit 2 ;; esac
[ "$3" = --dump=tests ] || exit 2
[ "$#" -eq 3 ] || exit 2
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
