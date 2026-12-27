#!/bin/sh
set -eu

fail() {
    printf 'libweb-probe: %s\n' "$*" >&2
    exit 1
}

for tool in clang clang++ ld.lld git jaq realpath cmp; do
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
compile() {
    unit=$1
    object=$2
    probe=$3
    shift 3
    jaq -er --arg root "$root" --arg build "$build" --arg cxx "$cxx" \
        --arg unit "$unit" --arg object "$object" -f "$src/flags.jq" \
        "$build/compile_commands.json" > flags || fail "unexpected $unit compile command"
    while IFS= read -r argument; do
        set -- "$@" "$argument"
    done < flags
    "$cxx" "$@" -fPIC -c "$src/$probe.cpp" -o "$probe.o"
}

test "$#" -le 2 || fail "expected checkout and optional --pixels or --local-pixels"
rpath=$build/lib:$deps/lib
raster=raster
web=-llagom-web
case ${2:-} in
    '') set -- ;;
    --pixels) set -- -DLB_PIXELS ;;
    --local-pixels)
        variant=$TMPDIR/libweb-variant
        case "$variant" in
            *[!a-zA-Z0-9_./+-]*) fail "use a variant path without spaces or special characters" ;;
            /*) ;;
            *) fail "expected absolute TMPDIR" ;;
        esac
        web=$variant/liblagom-web.so
        cmp -s "$web" "$web.0" || fail "missing local replay variant or SONAME"
        rpath=$variant:$rpath
        raster=local-raster
        set -- -DLB_PIXELS -DLB_LOCAL_PIXELS ;;
    *) fail "expected optional --pixels or --local-pixels" ;;
esac
compile Tests/LibWeb/TestInlineStyle.cpp Tests/LibWeb/CMakeFiles/TestLibWeb.dir/TestInlineStyle.cpp.o probe \
    -DLB_FONT_URI="\"file://$build/share/Lagom/fonts\"" "$@"
name="web-probe"
if test "$#" -gt 0; then
    name="web-probe-pixels"
    service=$build/lib/libcompositorservice.a
    core=$build/cargo/build/x86_64-unknown-linux-musl/release/libcompositor_core.a
    for archive in "$service" "$core"; do
        test -r "$archive" || fail "missing compositor archive $archive"
    done
    compile Services/Compositor/ConnectionFromWebContent.cpp \
        Services/Compositor/CMakeFiles/compositorservice.dir/ConnectionFromWebContent.cpp.o "$raster"
    set -- "$raster.o" -Wl,--exclude-libs,ALL "$service" "$core" \
        -llagom-compositing -llagom-webcommon -llagom-mediacodecs -llagom-platformfeatures \
        -llagom-threading -lharfbuzz -lfreetype -licuuc -llibEGL_angle -llibGLESv2_angle \
        -lskia -lfontconfig -lexpat -ldl -lpthread -lvulkan
fi
"$cxx" -shared -fuse-ld=lld -Wl,-z,defs,-rpath,"$rpath" -L"$build/lib" -L"$deps/lib" \
    -o "lib$name.so" probe.o "$@" "$web" -llagom-gc -llagom-gfx -llagom-ipc -llagom-core -llagom-url -llagom-ak
build_test() {
    clang -std=c11 -Wall -Wextra -Werror "$src/$1.c" -o "$1" -L. "-l$name" \
        -Wl,-rpath,\$ORIGIN -Wl,-rpath-link,"$rpath"
}
build_test smoke
if test "$name" = web-probe-pixels; then
    build_test pixels
fi
