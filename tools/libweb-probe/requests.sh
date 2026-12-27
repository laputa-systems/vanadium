#!/bin/sh
set -eu

root=$(realpath "${1:?pass the Ladybird checkout}")
script=$(realpath "$0")
src=$(dirname "$script")
build=$root/Build/release
deps=$root/Build/release-deps/x64-linux-dynamic

# Validate the pin and reuse the ordinary build's checked compiler arguments.
"$src/build.sh" "$root"
cd "${TMPDIR:?set TMPDIR to checkout scratch}/libweb-probe"
set --
while IFS= read -r argument; do
    set -- "$@" "$argument"
done < flags
clang++ "$@" -fPIC -c "$src/requests.cpp" -o requests.o
clang++ "$@" -fPIC -DLB_REQUESTS -DLB_FONT_URI="\"file://$build/share/Lagom/fonts\"" \
    -c "$src/probe.cpp" -o probe-requests.o
clang++ -shared -fuse-ld=lld -Wl,-z,defs,-rpath,"$build/lib:$deps/lib" -L"$build/lib" -L"$deps/lib" \
    -o libweb-probe-requests.so probe-requests.o requests.o -llagom-fetch -llagom-http \
    -llagom-requests -llagom-web -llagom-gc -llagom-gfx -llagom-ipc -llagom-core -llagom-url -llagom-ak
clang -std=c11 -Wall -Wextra -Werror "$src/requests.c" -o requests -L. -lweb-probe-requests \
    -Wl,-rpath,\$ORIGIN -Wl,-rpath-link,"$build/lib" -Wl,-rpath-link,"$deps/lib"
