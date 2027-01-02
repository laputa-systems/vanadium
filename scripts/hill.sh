#!/bin/sh
# Lands reviewed units, one at a time, from the primary checkout.
# Usage: hill.sh land UNIT (grades the merged tree, then records it)
set -eu

usage() {
	echo "usage: hill.sh land UNIT" >&2
	exit 2
}

die() {
	echo "hill.sh: $*" >&2
	exit 1
}

case ${1:-}/$# in
land/2) ;;
*) usage ;;
esac
unit=$2

common=$(git rev-parse --path-format=absolute --git-common-dir)
root=$(dirname "$common")
cd "$root" || exit
branch=$(git symbolic-ref -q --short HEAD) || branch=
[ "$branch" = main ] || die "the primary checkout must be on main"
mkdir -p .work/wt .work/tmp
lock=$root/.work/hill.lock
mkdir "$lock" 2>/dev/null || die "another claim or landing runs; if none does, remove $lock"

merging=
finish() {
	trap - EXIT INT TERM
	if [ -n "$merging" ]; then
		if git reset -q --hard main && git clean -qfd -- conformance crates; then
			echo "hill.sh: $unit did not land; main is unchanged" >&2
		else
			echo "hill.sh: $unit did not land, and undoing the merge failed; see git status" >&2
		fi
	fi
	rmdir "$lock" || :
}
trap finish EXIT
trap 'finish; kill -INT $$' INT
trap 'finish; kill -TERM $$' TERM

must_be_clean() {
	changes=$(git -C "$1" status --porcelain)
	[ -z "$changes" ] || die "$1 has uncommitted changes"
}

land() {
	must_be_clean "$root"
	git show-ref -q --verify "refs/heads/hill/$unit" || die "no branch hill/$unit"
	lane=$(git for-each-ref --format='%(worktreepath)' "refs/heads/hill/$unit")
	[ -z "$lane" ] || must_be_clean "$lane"
	strays=$(git diff --name-only --no-renames "main...hill/$unit" -- . ':!crates')
	[ -z "$strays" ] || die "hill/$unit changes files outside crates/: $strays"

	make -s build
	grader=$root/.work/tmp/climb-main
	cp target/debug/climb "$grader"

	merging=1
	git merge -q --no-ff --no-commit "hill/$unit" || die "hill/$unit does not merge"
	make -s build || die "the merged tree does not build"
	"$grader" unit "$unit" --land || die "$unit is not accepted"
	make -s check || die "the merged tree fails make check"
	git add -A -- conformance crates
	if [ -f Cargo.lock ]; then
		git add -- Cargo.lock
	fi
	git commit -q -m "feat($unit): land unit"
	merging=
	echo "landed $unit"

	[ -z "$lane" ] || git -C "$lane" switch -q --detach main
	git branch -q -d "hill/$unit"
	if git remote get-url origin >/dev/null 2>&1; then
		git push -q origin main || die "the push failed; run git push origin main"
	fi
}

land
