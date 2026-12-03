#!/usr/bin/env bash
# Builds Git for Android: `git` and its HTTPS helper `git-remote-http`, both
# statically linked against OpenSSL, curl and zlib.
#
#   scripts/android/build-git.sh <rust-target> [out-dir]
#
# KernTeX's Git integration (src-tauri/src/core/git.rs) runs the git program,
# exactly like on the desktop. The app ships the two executables as
# `libgit.so` and `libgit-remote-http.so` in jniLibs (Android only executes
# files from the native library directory) and links them under their real
# names into a private exec directory at start-up (see core/android.rs).
#
# Needs the same tools as build-tectonic.sh; shares its download cache and
# install prefix (zlib comes from there when it was built already).
set -euo pipefail

TARGET="${1:?usage: build-git.sh <rust-target> [out-dir]}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="${2:-$ROOT/src-tauri/gen/android/app/src/main/jniLibs}"
API="${ANDROID_API:-24}"
NDK="${ANDROID_NDK_HOME:-${ANDROID_NDK_ROOT:-}}"
[ -d "$NDK" ] || { echo "ANDROID_NDK_HOME is not set or does not exist" >&2; exit 1; }

case "$TARGET" in
  aarch64-linux-android)   ABI=arm64-v8a;   CLANG=aarch64-linux-android;    HOST=aarch64-linux-android; OSSL=android-arm64;  UNAME_M=aarch64 ;;
  x86_64-linux-android)    ABI=x86_64;      CLANG=x86_64-linux-android;     HOST=x86_64-linux-android;  OSSL=android-x86_64; UNAME_M=x86_64 ;;
  armv7-linux-androideabi) ABI=armeabi-v7a; CLANG=armv7a-linux-androideabi; HOST=arm-linux-androideabi; OSSL=android-arm;    UNAME_M=armv7l ;;
  i686-linux-android)      ABI=x86;         CLANG=i686-linux-android;       HOST=i686-linux-android;    OSSL=android-x86;    UNAME_M=i686 ;;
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
export ANDROID_NDK_ROOT="$NDK" ANDROID_NDK_HOME="$NDK"
CC_="$TC/bin/${CLANG}${API}-clang"
AR_="$TC/bin/llvm-ar"
STRIP_="$TC/bin/llvm-strip"

CMAKE_ARGS=(
  -G Ninja
  -DCMAKE_TOOLCHAIN_FILE="$NDK/build/cmake/android.toolchain.cmake"
  -DANDROID_ABI="$ABI" -DANDROID_PLATFORM="android-$API"
  -DCMAKE_BUILD_TYPE=Release
  -DCMAKE_INSTALL_PREFIX="$PREFIX" -DCMAKE_PREFIX_PATH="$PREFIX" -DCMAKE_FIND_ROOT_PATH="$PREFIX"
  -DCMAKE_POSITION_INDEPENDENT_CODE=ON -DBUILD_SHARED_LIBS=OFF
)

SOURCES=(
  "zlib-1.3.1.tar.gz|https://github.com/madler/zlib/releases/download/v1.3.1/zlib-1.3.1.tar.gz|9a93b2b7dfdac77ceba5a558a580e74667dd6fede4585b91eefb60f03b72df23"
  "openssl-3.4.0.tar.gz|https://github.com/openssl/openssl/releases/download/openssl-3.4.0/openssl-3.4.0.tar.gz|e15dda82fe2fe8139dc2ac21a36d4ca01d5313c75f99f46c4e8a27709b7294bf"
  "curl-8.11.1.tar.xz|https://github.com/curl/curl/releases/download/curl-8_11_1/curl-8.11.1.tar.xz|c7ca7db48b0909743eaef34250da02c19bc61d4f1dcedd6603f109409536ab56"
  "git-2.47.1.tar.xz|https://mirrors.edge.kernel.org/pub/software/scm/git/git-2.47.1.tar.xz|f3d8f9bb23ae392374e91cd9d395970dabc5b9c5ee72f39884613cd84a6ed310"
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
unpack() { rm -rf "$WORK/$2"; tar -xf "$SRC/$1" -C "$WORK"; }
stamp() { [ -f "$PREFIX/.done-$1" ]; }
done_() { touch "$PREFIX/.done-$1"; }

for s in "${SOURCES[@]}"; do fetch "$s"; done

if ! stamp zlib; then
  unpack zlib-1.3.1.tar.gz zlib-1.3.1
  (cd "$WORK/zlib-1.3.1" && CC="$CC_" AR="$AR_" CFLAGS="-O2 -fPIC" CHOST="$HOST" ./configure --static --prefix="$PREFIX" >/dev/null && make -j"$JOBS" libz.a >/dev/null && make install >/dev/null)
  done_ zlib
fi

if ! stamp openssl; then
  unpack openssl-3.4.0.tar.gz openssl-3.4.0
  (
    cd "$WORK/openssl-3.4.0"
    env -u CC -u CXX -u CFLAGS -u CXXFLAGS ./Configure "$OSSL" -D__ANDROID_API__="$API" no-shared no-tests no-docs no-apps no-module \
      --prefix="$PREFIX" --libdir=lib >/dev/null
    make -j"$JOBS" build_libs >/dev/null
    make install_dev >/dev/null
  )
  done_ openssl
fi

if ! stamp curl; then
  unpack curl-8.11.1.tar.xz curl-8.11.1
  # Android keeps its CA certificates as hashed PEM files, the layout OpenSSL's CApath expects.
  cmake -S "$WORK/curl-8.11.1" -B "$WORK/curl-8.11.1/b" "${CMAKE_ARGS[@]}" \
    -DBUILD_CURL_EXE=OFF -DBUILD_STATIC_LIBS=ON -DBUILD_TESTING=OFF -DBUILD_LIBCURL_DOCS=OFF -DBUILD_MISC_DOCS=OFF -DENABLE_CURL_MANUAL=OFF \
    -DCURL_USE_OPENSSL=ON -DOPENSSL_ROOT_DIR="$PREFIX" -DOPENSSL_USE_STATIC_LIBS=ON \
    -DZLIB_LIBRARY="$PREFIX/lib/libz.a" -DZLIB_INCLUDE_DIR="$PREFIX/include" \
    -DCURL_DISABLE_LDAP=ON -DUSE_LIBIDN2=OFF -DCURL_USE_LIBPSL=OFF -DCURL_USE_LIBSSH2=OFF \
    -DCURL_BROTLI=OFF -DCURL_ZSTD=OFF -DUSE_NGHTTP2=OFF \
    -DCURL_CA_PATH=/system/etc/security/cacerts -DCURL_CA_BUNDLE=none -DCURL_CA_FALLBACK=OFF >/dev/null
  cmake --build "$WORK/curl-8.11.1/b" --target install >/dev/null
  done_ curl
fi

if ! stamp git-2.47.1-16k-nogecos || [ ! -x "$WORK/git-2.47.1/git-remote-http" ]; then
unpack git-2.47.1.tar.xz git-2.47.1
(
  cd "$WORK/git-2.47.1"
  # The build runs its generator scripts with SHELL_PATH; the program must use
  # Android's shell. Compile the latter in without changing the former.
  sed -i "s|^BASIC_CFLAGS += -DSHELL_PATH='\$(SHELL_PATH_CQ_SQ)'|BASIC_CFLAGS += -DSHELL_PATH='\"/system/bin/sh\"'|" Makefile
  # Bionic has no thread cancellation; Git only toggles it around a few calls.
  cat > android-compat.h <<'H'
#include <pthread.h>
#ifndef PTHREAD_CANCEL_DISABLE
#define PTHREAD_CANCEL_ENABLE 0
#define PTHREAD_CANCEL_DISABLE 1
static inline int pthread_setcancelstate(int state, int *old) { (void)state; if (old) *old = PTHREAD_CANCEL_ENABLE; return 0; }
#endif
H
  grep -q 'DSHELL_PATH=."/system/bin/sh' Makefile || { echo "couldn't patch SHELL_PATH" >&2; exit 1; }
  # Bionic (API 24) has no iconv, no gettext, no -lpthread/-lrt and a regex
  # without REG_STARTEND; hooks and aliases run through Android's shell.
  # Bionic's passwd entries have no real name (pw_gecos is NULL on 64 bit).
  # Git reads it for the default identity, which every clone needs for the
  # reflog: without NO_GECOS_IN_PWENT it crashes unless user.name is set.
  make -j"$JOBS" \
    CC="$CC_" AR="$AR_" \
    CFLAGS="-O2 -fPIC -I$PREFIX/include -include $WORK/git-2.47.1/android-compat.h" LDFLAGS="-L$PREFIX/lib -static-libgcc -Wl,-z,max-page-size=16384" \
    uname_S=Linux uname_M="$UNAME_M" uname_O=Android uname_R=1 uname_P=unknown uname_V=1 \
    prefix=/kerntex gitexecdir=/kerntex/libexec/git-core \
    NO_GETTEXT=YesPlease NO_TCLTK=YesPlease NO_PERL=YesPlease NO_PYTHON=YesPlease \
    NO_ICONV=YesPlease NO_EXPAT=YesPlease NO_REGEX=NeedsStartEnd NO_INSTALL_HARDLINKS=YesPlease \
    NO_OPENSSL=YesPlease NO_GITWEB=YesPlease NO_GECOS_IN_PWENT=YesPlease \
    PTHREAD_LIBS= NEEDS_LIBRT= HAVE_SYNC_FILE_RANGE= \
    CURLDIR="$PREFIX" CURL_CONFIG=/bin/false \
    CURL_LDFLAGS="-lcurl -lssl -lcrypto -lz" \
    git git-remote-http >/dev/null
)
done_ git-2.47.1-16k-nogecos
fi

cp "$WORK/git-2.47.1/git" "$OUT/$ABI/libgit.so"
cp "$WORK/git-2.47.1/git-remote-http" "$OUT/$ABI/libgit-remote-http.so"
"$STRIP_" "$OUT/$ABI/libgit.so" "$OUT/$ABI/libgit-remote-http.so"
ls -la "$OUT/$ABI/libgit.so" "$OUT/$ABI/libgit-remote-http.so"
