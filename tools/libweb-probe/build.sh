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
test "$#" -le 2 || fail "expected checkout and at most one variant"
mode=${2:-}
out=${TMPDIR:?set TMPDIR to checkout scratch}/libweb-probe
fonts="file://$build/share/Lagom/fonts"
if [ "$mode" = --static-page ]; then
    : "${CPU_SLOT_COUNT:?run under agent-admit and cpu-slot}"
    machine=$(uname -n)
    test "$machine" = threadripper || fail "static page requires Threadripper"
    case "$TMPDIR" in /*/.work/tmp|*/.work/tmp/*) ;; *) fail "expected absolute checkout scratch" ;; esac
    for tool in llvm-ar llvm-nm patch; do
        command -v "$tool" >/dev/null || fail "missing $tool"
    done
    out=$TMPDIR/libweb-static
    fonts=resource://manganese/fonts
fi
script=$(realpath "$0")
src=$(dirname "$script")
revision=$(git -C "$root" rev-parse HEAD)
case $mode in
    --pixels) expected=1f8ec02e2e85d75e49e53f60400306f667f28ce9 ;;
    *) expected=495196aa4ade6d55b10223dcad6c07cdad18138d ;;
esac
test "$revision" = "$expected" || fail "unexpected revision $revision"
case "$root" in
    *[!a-zA-Z0-9_./+-]*) fail "use a checkout path without spaces or special characters" ;;
esac
for file in "$root/Tests/LibWeb/TestInlineStyle.cpp" "$root/Tests/LibWeb/TestPageClient.h" \
    "$build/compile_commands.json" "$build/Libraries/LibWeb/DOM/RustFFI.h" \
    "$build/share/Lagom/fonts/SerenitySans-Regular.ttf" "$deps/include" "$deps/lib"; do
    test -r "$file" || fail "missing prerequisite $file"
done
if [ "$mode" != --static-page ]; then
    for library in web gc gfx ipc core url ak; do
        test -r "$build/lib/liblagom-$library.so" || fail "missing liblagom-$library"
    done
fi

# Reject command strings requiring shell interpretation before splitting.
mkdir -p "$out"
if [ "$mode" = --static-page ]; then
    stage=
    cleanup() {
        if [ -n "$stage" ]; then
            rm -rf "$stage" || echo "libweb-probe: could not remove $stage" >&2
        fi
    }
    interrupted() {
        trap ':' HUP INT QUIT TERM
        trap - EXIT
        cleanup
        echo 'libweb-probe interrupted. Kept the last complete archive if present. Rerun to rebuild.' >&2
        trap - "$1"
        exec kill "-$1" "$$"
    }
    trap cleanup EXIT
    trap 'interrupted HUP' HUP
    trap 'interrupted INT' INT
    trap 'interrupted QUIT' QUIT
    trap 'interrupted TERM' TERM
    stage=$(mktemp -d "$out/build.XXXXXXXX")
    cd "$stage"
    mkdir -p Tests/LibWeb
    cp "$root/Tests/LibWeb/TestPageClient.h" Tests/LibWeb/
    patch -s --batch --forward -F0 -p1 <"$src/client.patch"
else
    cd "$out"
fi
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
        if [ "$mode" = --static-page ]; then
            case "$argument" in -DUSE_VULKAN=1|-DSK_VULKAN|-DUSE_FONTCONFIG=1|-DSK_FONTMGR_FCI_AVAILABLE|-DSK_FONTMGR_FONTCONFIG_AVAILABLE) continue ;; esac
        fi
        set -- "$@" "$argument"
    done < flags
    if [ "$mode" = --static-page ]; then
        # Assertions in the patched header include its temporary absolute path.
        set -- "$@" "-ffile-prefix-map=$stage=libweb-probe" "-ffile-prefix-map=$src=libweb-probe"
    fi
    "$cxx" "$@" -fPIC -c "$src/$probe.cpp" -o "$probe.o"
}

rpath=$build/lib:$deps/lib
web=-llagom-web
raster=
name="web-probe"
case $mode in
    '') set -- ;;
    --requests) set -- ;;
    --pixels) raster=raster; set -- -DLB_PIXELS ;;
    --static-page) raster=local-raster; set -- -DLB_PIXELS -DLB_LOCAL_PIXELS -DLB_REQUESTS -DLB_MANUAL_TICK -I"$stage" -I"$build/Libraries/LibGC" ;;
    --local-pixels|--local-page)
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
    *) fail "expected --pixels, --requests, --local-pixels, --local-page or --static-page" ;;
esac
case $mode in
    --requests|--local-page) set -- "$@" -DLB_REQUESTS ;;
esac
compile_web() {
    compile Tests/LibWeb/TestInlineStyle.cpp Tests/LibWeb/CMakeFiles/TestLibWeb.dir/TestInlineStyle.cpp.o "$@"
}
compile_web probe -DLB_FONT_URI="\"$fonts\"" "$@"
set --
if [ -n "$raster" ]; then
    if [ "$mode" = --static-page ]; then set -- -DLB_MANUAL_TICK; fi
    compile Services/Compositor/CompositorState.cpp \
        Services/Compositor/CMakeFiles/compositorservice.dir/CompositorState.cpp.o "$raster" "$@"
    if [ "$mode" = --static-page ]; then
        compile_web requests -DLB_MANUAL_TICK
        compile_web dedicated -DLB_MANUAL_TICK
        compile_web service -DLB_MANUAL_TICK
        compile_web inspect-page -DLB_RUST_DOM
        compile_web lifetime -DLB_MANUAL_TICK -I"$build/Libraries/LibGC"
        llvm-ar rcs libweb-probe.a probe.o "$raster.o" requests.o inspect-page.o dedicated.o service.o
        llvm-nm --defined-only libweb-probe.a >symbols
        awk '$NF ~ /^manganese_page_/ { exit 1 }' symbols || fail "page imports belong to the host"
        mv lifetime.o "$out/"
        mv libweb-probe.a "$out/"
        exit 0
    fi
    name="web-probe-pixels"
    service=$build/lib/libcompositorservice.a
    core=$build/cargo/build/x86_64-unknown-linux-musl/release/libcompositor_core.a
    for archive in "$service" "$core"; do
        test -r "$archive" || fail "missing compositor archive $archive"
    done
    set -- "$raster.o" -Wl,--exclude-libs,ALL "$service" "$core" \
        -llagom-compositing -llagom-webcommon -llagom-mediacodecs -llagom-platformfeatures \
        -llagom-threading -lharfbuzz -lfreetype -licuuc -llibEGL_angle -llibGLESv2_angle \
        -lskia -lfontconfig -lexpat -ldl -lpthread -lvulkan
fi
case $mode in
    --requests|--local-page)
        name="web-probe-${mode#--}"
        compile_web requests
        compile_web inspect-page
        set -- "$@" requests.o inspect-page.o -llagom-fetch -llagom-http -llagom-requests ;;
esac
"$cxx" -shared -fuse-ld=lld -Wl,-z,defs,-rpath,"$rpath" -L"$build/lib" -L"$deps/lib" \
    -o "lib$name.so" probe.o "$@" "$web" -llagom-gc -llagom-gfx -llagom-ipc -llagom-core -llagom-url -llagom-ak
build_test() {
    test_name=$1
    shift
    clang -std=c11 -Wall -Wextra -Werror "$src/$test_name.c" -o "$test_name" "$@" -L. "-l$name" \
        -Wl,-rpath,\$ORIGIN -Wl,-rpath-link,"$rpath"
}
case $mode in
    --requests|--local-page) build_test smoke -DLB_REQUESTS ;;
    *) build_test smoke ;;
esac
if [ -n "$raster" ]; then build_test pixels; fi
case $mode in --requests|--local-page) build_test requests ;; esac
if [ "$mode" = --local-page ]; then
    build_test navigation "$web" "-Wl,-rpath,$variant"
    build_test scroll
fi
