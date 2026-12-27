#!/bin/sh
set -eu

fail() {
    printf 'libweb-probe: %s\n' "$*" >&2
    exit 1
}

for tool in clang clang++ ld.lld git jaq realpath; do
    command -v "$tool" >/dev/null || fail "missing $tool"
done
root=$(realpath "${1:?pass the Ladybird checkout}")
build=$root/Build/release
deps=$root/Build/release-deps/x64-linux-dynamic
out=${TMPDIR:?set TMPDIR to checkout scratch}/libweb-probe
script=$(realpath "$0")
src=$(dirname "$script")
revision=$(git -C "$root" rev-parse HEAD)
test "$revision" = 1f8ec02e2e85d75e49e53f60400306f667f28ce9 || fail "unexpected revision $revision"
case "$root" in
    *[!a-zA-Z0-9_./+-]*) fail "use a checkout path without spaces or special characters" ;;
esac
for file in "$root/Tests/LibWeb/TestInlineStyle.cpp" "$root/Tests/LibWeb/TestPageClient.h" \
    "$build/compile_commands.json" "$build/Libraries/LibWeb/DOM/RustFFI.h" \
    "$build/share/Lagom/fonts/SerenitySans-Regular.ttf" "$deps/include" "$deps/lib"; do
    test -r "$file" || fail "missing prerequisite $file"
done
for library in web gc gfx ipc core url ak; do
    test -r "$build/lib/liblagom-$library.so" || fail "missing liblagom-$library"
done

# Reject command strings requiring shell interpretation before splitting.
mkdir -p "$out"
cd "$out"
cxx=$(command -v clang++)
jaq -er --arg root "$root" --arg build "$build" --arg cxx "$cxx" -f "$src/flags.jq" "$build/compile_commands.json" > flags || fail "unexpected TestInlineStyle compile command"
set --
while IFS= read -r argument; do
    set -- "$@" "$argument"
done < flags
"$cxx" "$@" -DLB_FONT_URI="\"file://$build/share/Lagom/fonts\"" -fPIC -c "$src/probe.cpp" -o probe.o
rpath=$build/lib:$deps/lib
clang++ -shared -fuse-ld=lld -Wl,-z,defs,-rpath,"$rpath" -L"$build/lib" -L"$deps/lib" \
    -o libweb-probe.so probe.o -llagom-web -llagom-gc -llagom-gfx -llagom-ipc -llagom-core -llagom-url -llagom-ak
clang -std=c11 -Wall -Wextra -Werror "$src/smoke.c" -o smoke -L. -lweb-probe \
    -Wl,-rpath,\$ORIGIN -Wl,-rpath-link,"$build/lib" -Wl,-rpath-link,"$deps/lib"
