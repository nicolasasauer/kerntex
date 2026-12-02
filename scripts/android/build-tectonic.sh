#!/usr/bin/env bash
# Builds a self-contained Tectonic executable for Android.
#
#   scripts/android/build-tectonic.sh <rust-target> [out-dir]
#
# rust-target: aarch64-linux-android | x86_64-linux-android | armv7-linux-androideabi | i686-linux-android
#
# Tectonic links against ICU, FreeType, Graphite2, Fontconfig, libpng and zlib.
# None of them exist on Android, so this script cross-compiles each one as a
# static library with the NDK, then builds Tectonic against them. The result
# is a single position-independent executable without dependencies beyond
# Android's libc/libm/libdl. The app ships it as `libtectonic.so` in
# jniLibs, because Android only lets apps execute files from their native
# library directory.
#
# Needs: ANDROID_NDK_HOME (r26+), cmake, ninja, make, perl, a host C/C++
# compiler, and the Rust target installed (`rustup target add <target>`).
# Downloads are cached in $KERNTEX_ANDROID_CACHE (default: ~/.cache/kerntex-android).
set -euo pipefail

TARGET="${1:?usage: build-tectonic.sh <rust-target> [out-dir]}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="${2:-$ROOT/src-tauri/gen/android/app/src/main/jniLibs}"
API="${ANDROID_API:-24}"
TECTONIC_VERSION="${TECTONIC_VERSION:-0.17.0}"
NDK="${ANDROID_NDK_HOME:-${ANDROID_NDK_ROOT:-}}"
[ -d "$NDK" ] || { echo "ANDROID_NDK_HOME is not set or does not exist" >&2; exit 1; }

case "$TARGET" in
  aarch64-linux-android)   ABI=arm64-v8a;   CLANG=aarch64-linux-android;    HOST=aarch64-linux-android ;;
  x86_64-linux-android)    ABI=x86_64;      CLANG=x86_64-linux-android;     HOST=x86_64-linux-android ;;
  armv7-linux-androideabi) ABI=armeabi-v7a; CLANG=armv7a-linux-androideabi; HOST=arm-linux-androideabi ;;
  i686-linux-android)      ABI=x86;         CLANG=i686-linux-android;       HOST=i686-linux-android ;;
  *) echo "unknown target $TARGET" >&2; exit 1 ;;
esac

CACHE="${KERNTEX_ANDROID_CACHE:-$HOME/.cache/kerntex-android}"
SRC="$CACHE/src"
WORK="$CACHE/build/$TARGET"
PREFIX="$CACHE/prefix/$TARGET"
mkdir -p "$SRC" "$WORK" "$PREFIX" "$OUT/$ABI"
JOBS="$(nproc 2>/dev/null || echo 4)"

TC="$NDK/toolchains/llvm/prebuilt/linux-x86_64"
export PATH="$TC/bin:$PATH"
export CC="$TC/bin/${CLANG}${API}-clang"
export CXX="$TC/bin/${CLANG}${API}-clang++"
export AR="$TC/bin/llvm-ar"
export RANLIB="$TC/bin/llvm-ranlib"
export STRIP="$TC/bin/llvm-strip"
export CFLAGS="-O2 -fPIC"
export CXXFLAGS="-O2 -fPIC"

CMAKE_ARGS=(
  -G Ninja
  -DCMAKE_TOOLCHAIN_FILE="$NDK/build/cmake/android.toolchain.cmake"
  -DANDROID_ABI="$ABI"
  -DANDROID_PLATFORM="android-$API"
  -DANDROID_STL=c++_static
  -DCMAKE_BUILD_TYPE=Release
  -DCMAKE_INSTALL_PREFIX="$PREFIX"
  -DCMAKE_PREFIX_PATH="$PREFIX"
  -DCMAKE_FIND_ROOT_PATH="$PREFIX"
  -DCMAKE_POSITION_INDEPENDENT_CODE=ON
  -DBUILD_SHARED_LIBS=OFF
)

# name|url|sha256
SOURCES=(
  "zlib-1.3.1.tar.gz|https://github.com/madler/zlib/releases/download/v1.3.1/zlib-1.3.1.tar.gz|9a93b2b7dfdac77ceba5a558a580e74667dd6fede4585b91eefb60f03b72df23"
  "libpng-1.6.44.tar.xz|https://download.sourceforge.net/libpng/libpng-1.6.44.tar.xz|60c4da1d5b7f0aa8d158da48e8f8afa9773c1c8baa5d21974df61f1886b8ce8e"
  "freetype-2.13.3.tar.xz|https://download.sourceforge.net/freetype/freetype-2.13.3.tar.xz|0550350666d427c74daeb85d5ac7bb353acba5f76956395995311a9c6f063289"
  "graphite2-1.3.14.tgz|https://github.com/silnrsi/graphite/releases/download/1.3.14/graphite2-1.3.14.tgz|f99d1c13aa5fa296898a181dff9b82fb25f6cc0933dbaa7a475d8109bd54209d"
  "expat-2.6.4.tar.xz|https://github.com/libexpat/libexpat/releases/download/R_2_6_4/expat-2.6.4.tar.xz|a695629dae047055b37d50a0ff4776d1d45d0a4c842cf4ccee158441f55ff7ee"
  "fontconfig-2.15.0.tar.xz|https://www.freedesktop.org/software/fontconfig/release/fontconfig-2.15.0.tar.xz|63a0658d0e06e0fa886106452b58ef04f21f58202ea02a94c39de0d3335d7c0e"
  "icu4c-76_1-src.tgz|https://github.com/unicode-org/icu/releases/download/release-76-1/icu4c-76_1-src.tgz|dfacb46bfe4747410472ce3e1144bf28a102feeaa4e3875bac9b4c6cf30f4f3e"
  "icu4c-76_1-data.zip|https://github.com/unicode-org/icu/releases/download/release-76-1/icu4c-76_1-data.zip|133ae58a67d68b46f7296822904cd3c30126a0b4b2f65f0f905e7f47c0ef9e47"
)

fetch() {
  local name url sum
  IFS='|' read -r name url sum <<<"$1"
  if [ ! -f "$SRC/$name" ]; then
    echo "→ downloading $name"
    curl -fsSL --retry 4 -o "$SRC/$name.part" "$url"
    mv "$SRC/$name.part" "$SRC/$name"
  fi
  echo "$sum  $SRC/$name" | sha256sum -c --quiet - || { echo "checksum mismatch for $name" >&2; rm -f "$SRC/$name"; exit 1; }
}

unpack() { # archive-name dir-name
  rm -rf "$WORK/$2"
  tar -xf "$SRC/$1" -C "$WORK"
}

stamp() { [ -f "$PREFIX/.done-$1" ]; }
done_() { touch "$PREFIX/.done-$1"; }

for s in "${SOURCES[@]}"; do fetch "$s"; done

# --- zlib ---------------------------------------------------------------
if ! stamp zlib; then
  unpack zlib-1.3.1.tar.gz zlib-1.3.1
  (cd "$WORK/zlib-1.3.1" && CHOST="$HOST" ./configure --static --prefix="$PREFIX" >/dev/null && make -j"$JOBS" libz.a >/dev/null && make install >/dev/null)
  done_ zlib
fi

# --- libpng -------------------------------------------------------------
if ! stamp png; then
  unpack libpng-1.6.44.tar.xz libpng-1.6.44
  cmake -S "$WORK/libpng-1.6.44" -B "$WORK/libpng-1.6.44/b" "${CMAKE_ARGS[@]}" \
    -DPNG_SHARED=OFF -DPNG_STATIC=ON -DPNG_TESTS=OFF -DPNG_TOOLS=OFF -DPNG_EXECUTABLES=OFF \
    -DZLIB_ROOT="$PREFIX" -DZLIB_LIBRARY="$PREFIX/lib/libz.a" -DZLIB_INCLUDE_DIR="$PREFIX/include" >/dev/null
  cmake --build "$WORK/libpng-1.6.44/b" --target install >/dev/null
  done_ png
fi

# --- FreeType -----------------------------------------------------------
if ! stamp freetype; then
  unpack freetype-2.13.3.tar.xz freetype-2.13.3
  cmake -S "$WORK/freetype-2.13.3" -B "$WORK/freetype-2.13.3/b" "${CMAKE_ARGS[@]}" \
    -DFT_DISABLE_HARFBUZZ=ON -DFT_DISABLE_BZIP2=ON -DFT_DISABLE_BROTLI=ON \
    -DFT_REQUIRE_PNG=ON -DFT_REQUIRE_ZLIB=ON \
    -DZLIB_LIBRARY="$PREFIX/lib/libz.a" -DZLIB_INCLUDE_DIR="$PREFIX/include" \
    -DPNG_LIBRARY="$PREFIX/lib/libpng.a" -DPNG_PNG_INCLUDE_DIR="$PREFIX/include" >/dev/null
  cmake --build "$WORK/freetype-2.13.3/b" --target install >/dev/null
  done_ freetype
fi

# --- Graphite2 ----------------------------------------------------------
if ! stamp graphite2; then
  unpack graphite2-1.3.14.tgz graphite2-1.3.14
  # Upstream always builds a shared library and the test suite; build the static one only.
  sed -i 's/add_library(graphite2 SHARED/add_library(graphite2 STATIC/; s/add_library(graphite2$/add_library(graphite2 STATIC/' "$WORK/graphite2-1.3.14/src/CMakeLists.txt"
  sed -i 's/^add_subdirectory(tests)/#&/; s/^add_subdirectory(doc)/#&/; s/^add_subdirectory(gr2fonttest)/#&/' "$WORK/graphite2-1.3.14/CMakeLists.txt"
  cmake -S "$WORK/graphite2-1.3.14" -B "$WORK/graphite2-1.3.14/b" "${CMAKE_ARGS[@]}" -DGRAPHITE2_COMPARE_RENDERER=OFF >/dev/null
  cmake --build "$WORK/graphite2-1.3.14/b" --target install >/dev/null
  # The generated .pc lacks the C++ runtime a static graphite2 needs.
  sed -i 's/^Libs: .*/& -lc++_static -lc++abi/' "$PREFIX/lib/pkgconfig/graphite2.pc"
  done_ graphite2
fi

# --- expat (for Fontconfig) --------------------------------------------
if ! stamp expat; then
  unpack expat-2.6.4.tar.xz expat-2.6.4
  cmake -S "$WORK/expat-2.6.4" -B "$WORK/expat-2.6.4/b" "${CMAKE_ARGS[@]}" \
    -DEXPAT_SHARED_LIBS=OFF -DEXPAT_BUILD_TESTS=OFF -DEXPAT_BUILD_TOOLS=OFF \
    -DEXPAT_BUILD_EXAMPLES=OFF -DEXPAT_BUILD_DOCS=OFF >/dev/null
  cmake --build "$WORK/expat-2.6.4/b" --target install >/dev/null
  done_ expat
fi

export PKG_CONFIG_PATH="$PREFIX/lib/pkgconfig"
export PKG_CONFIG_LIBDIR="$PREFIX/lib/pkgconfig"

# --- Fontconfig ---------------------------------------------------------
if ! stamp fontconfig; then
  unpack fontconfig-2.15.0.tar.xz fontconfig-2.15.0
  (
    cd "$WORK/fontconfig-2.15.0"
    # Fonts on Android live in /system/fonts; the app writes its own fonts.conf
    # and points FONTCONFIG_FILE at it at run time.
    ./configure --host="$HOST" --prefix="$PREFIX" --disable-shared --enable-static \
      --disable-docs --disable-nls --disable-cache-build --enable-libxml2=no \
      --with-default-fonts=/system/fonts --with-baseconfigdir=/system/etc/fonts \
      --sysconfdir=/system/etc --localstatedir=/data/local/tmp >/dev/null
    make -j"$JOBS" -C src >/dev/null
    make -C src install >/dev/null
    make install-pkgconfigDATA >/dev/null
    make -C fontconfig install >/dev/null
  )
  done_ fontconfig
fi

# --- ICU ----------------------------------------------------------------
ICU_HOST="$CACHE/build/icu-host"
if [ ! -f "$ICU_HOST/.done" ]; then
  rm -rf "$ICU_HOST" && mkdir -p "$ICU_HOST"
  tar -xf "$SRC/icu4c-76_1-src.tgz" -C "$ICU_HOST"
  (cd "$ICU_HOST/icu/source" && env -u CC -u CXX -u AR -u RANLIB -u CFLAGS -u CXXFLAGS \
    ./configure --disable-tests --disable-samples --disable-extras >/dev/null && \
    env -u CC -u CXX -u AR -u RANLIB -u CFLAGS -u CXXFLAGS make -j"$JOBS" >/dev/null)
  touch "$ICU_HOST/.done"
fi
# XeTeX uses ICU for line breaking (\XeTeXlinebreaklocale), input encodings
# (converters) and bidi. ICU's full data is ~31 MB; leave out what XeTeX never
# touches (collation, currencies, time zones, language/region names, units …).
ICU_FILTER="$WORK/icu-filter.json"
cat > "$ICU_FILTER" <<'JSON'
{
  "strategy": "subtractive",
  "featureFilters": {
    "coll_tree": "exclude",
    "coll_ucadata": "exclude",
    "curr_tree": "exclude",
    "lang_tree": "exclude",
    "region_tree": "exclude",
    "zone_tree": "exclude",
    "unit_tree": "exclude",
    "rbnf_tree": "exclude",
    "translit": "exclude",
    "confusables": "exclude",
    "unames": "exclude"
  }
}
JSON
if ! stamp icu-filtered; then
  unpack icu4c-76_1-src.tgz icu
  # Filtering needs the data sources instead of the prebuilt .dat.
  rm -rf "$WORK/icu/source/data"
  unzip -q "$SRC/icu4c-76_1-data.zip" -d "$WORK/icu/source"
  mkdir -p "$WORK/icu/b"
  (
    cd "$WORK/icu/b"
    ICU_DATA_FILTER_FILE="$ICU_FILTER" ../source/configure --host="$HOST" --prefix="$PREFIX" \
      --with-cross-build="$ICU_HOST/icu/source" \
      --enable-static --disable-shared --with-data-packaging=static \
      --disable-tests --disable-samples --disable-extras --disable-tools --disable-icuio --disable-layoutex \
      CXXFLAGS="$CXXFLAGS -std=c++17" LIBS="-lc++_static -lc++abi" >/dev/null
    ICU_DATA_FILTER_FILE="$ICU_FILTER" make -j"$JOBS" >/dev/null
    make install >/dev/null
  )
  # Static ICU is C++; whoever links it needs the C++ runtime too.
  grep -q 'lc++abi' "$PREFIX/lib/pkgconfig/icu-uc.pc" || sed -i 's/^Libs: .*/& -lc++_static -lc++abi/' "$PREFIX/lib/pkgconfig/icu-uc.pc"
  ls -la "$PREFIX/lib/libicudata.a"
  done_ icu-filtered
  rm -f "$PREFIX/.done-tectonic-$TECTONIC_VERSION"
fi

# --- Tectonic -----------------------------------------------------------
TRIPLE_ENV="$(echo "$TARGET" | tr 'a-z-' 'A-Z_')"
triple_env="$(echo "$TARGET" | tr '-' '_')"
export "CARGO_TARGET_${TRIPLE_ENV}_LINKER=$CC"
export "CC_${triple_env}=$CC"
export "CXX_${triple_env}=$CXX"
export "AR_${triple_env}=$AR"
export "CXXSTDLIB_${triple_env}=c++_static"
export PKG_CONFIG_ALLOW_CROSS=1
export PKG_CONFIG_ALL_STATIC=1
export TECTONIC_DEP_BACKEND=pkg-config
export ANDROID_NDK_HOME="$NDK"
# Executables on Android must be position independent; libc++abi follows libc++_static.
export "CARGO_TARGET_${TRIPLE_ENV}_RUSTFLAGS=-C link-arg=-lc++abi -C link-arg=-Wl,-z,max-page-size=16384"

INSTALL_ROOT="$WORK/tectonic-install"
if ! stamp "tectonic-$TECTONIC_VERSION" || [ ! -x "$INSTALL_ROOT/bin/tectonic" ]; then
  cargo install tectonic --version "$TECTONIC_VERSION" --locked --target "$TARGET" \
    --features native-tls-vendored --root "$INSTALL_ROOT" --force
  done_ "tectonic-$TECTONIC_VERSION"
fi

cp "$INSTALL_ROOT/bin/tectonic" "$OUT/$ABI/libtectonic.so"
"$STRIP" "$OUT/$ABI/libtectonic.so"
ls -la "$OUT/$ABI/libtectonic.so"
