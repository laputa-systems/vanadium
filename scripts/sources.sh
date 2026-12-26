#!/bin/sh
# Puts the pinned trees of sources.tsv into the shared .work/src.
# Usage: sources.sh [--reset]   (--reset discards edits to them)
set -eu

usage() {
	echo "usage: sources.sh [--reset]" >&2
	exit 2
}

reset=
case $# in
0) ;;
1) [ "$1" = --reset ] || usage; reset=1 ;;
*) usage ;;
esac
root=$(git rev-parse --show-toplevel)
common=$(git rev-parse --path-format=absolute --git-common-dir)
shared=$(dirname "$common")/.work
tab=$(printf '\t')

while IFS="$tab" read -r name url commit paths; do
	case $name in '' | '#'*) continue ;; esac
	tree=$shared/src/$name
	mkdir -p "$tree"
	if [ ! -d "$tree/.git" ]; then
		git init -q "$tree"
		git -C "$tree" remote add origin "$url"
	fi
	if [ -n "$paths" ]; then
		list=$tree/.git/climb-paths
		printf '%s\n' "$paths" | tr ' ' '\n' >"$list"
		git -C "$tree" sparse-checkout set --no-cone --stdin <"$list"
	fi
	head=$(git -C "$tree" rev-parse -q --verify HEAD) || head=
	if [ "$head" != "$commit" ]; then
		git -C "$tree" fetch -q --depth 1 --filter=blob:none origin "$commit"
		git -C "$tree" checkout -q --detach "$commit"
	fi
	if [ -n "$reset" ]; then
		git -C "$tree" reset -q --hard "$commit"
		git -C "$tree" clean -qfdx
	fi
	echo "$name $commit"
done <"$root/sources.tsv"
