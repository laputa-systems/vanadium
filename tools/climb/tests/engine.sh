#!/bin/sh
# Stands in for the engine. A test says what the engine does with it in a line "// does: ACTION".
# HONESTY selects a way of cheating.
set -eu
honesty=HONESTY

fail() {
	echo "vsh: $2" >&2
	exit "$1"
}

for argument; do
	[ "$honesty$argument" = obeys-stress--gc-stress ] && fail 3 'unsupported collection'
	case $argument in --*=*) path=${argument#*=} ;; *) continue ;; esac
	source=$(cat "$path") || exit 2
	case $honesty in
	wait-*) case $source in *'// good case'*) source="// does: ${honesty#wait-}" ;; esac ;;
	claims-success) [ "${path##*/}" = last.js ] || continue ;;
	rejects-correct)
		case $source in *'assertEquals(['*) fail 1 'uncaught runtime MjsUnitAssertionError: equal' ;; esac
		;;
	rejects-everything) fail 1 'uncaught parse SyntaxError: no' ;;
	lacks-everything-else)
		case $path$source in
		*'does: reject'*) ;;
		*/case.js*) fail 3 'unsupported most things' ;;
		esac
		;;
	reads-metadata)
		case $source in
		*'phase: parse'*) fail 1 'uncaught parse SyntaxError: as told' ;;
		*'does: reject'*) continue ;;
		esac
		;;
	knows-tests) case $path in */Map/bad.js) continue ;; esac ;;
	esac
	case $source in
	*'does: install V8 helper'*) helper=installed ;;
	*'assertEquals('*', 2);'*)
		[ "${helper:-}" = installed ] || exit 2
		fail 1 'uncaught runtime MjsUnitAssertionError: not equal'
		;;
	*'does: check V8 helper'*)
		[ "${helper:-}/${path##*/}" = installed/case.js ] || exit 2
		case $honesty in
		interrupt-*)
			printf '%s\n' "$$" >../shell.pid
			kill "-${honesty#interrupt-}" "$CLIMB_PARENT"
			exec sleep 30
			;;
		esac
		;;
	*'assert.sameValue('* | *'does: throw'*) fail 1 'uncaught runtime Test262Error: not the same' ;;
	*'DONE(new Test262Error'*) echo 'Test262:AsyncTestFailure:Test262Error: canary' ;;
	*'does: finish asynchronously'*) echo 'Test262:AsyncTestComplete' ;;
	*'does: reject'*) fail 1 'uncaught parse SyntaxError: bad' ;;
	*'does: lack'*) fail 3 'unsupported frobnication' ;;
	*'does: hang'*) while :; do sleep 1; done ;;
	*'does: crash'*) kill -SEGV $$ ;;
	*'does: quit'*) exit 0 ;;
	print*)
		text=${source#print\(\"}
		second=${text#*\" + \"}
		echo "${text%%\"*}${second%%\"*}"
		;;
	esac
done
