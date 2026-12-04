// node --test scripts/flutter/
import { test } from "node:test";
import assert from "node:assert/strict";
import { join } from "node:path";
import { ABIS, API, crossEnv, hostTag, newest } from "./build-rust.mjs";

test("the newest NDK wins, compared as numbers", () => {
  assert.equal(newest(["25.1.8937393", "28.2.13676358", "9.0.1", "26.1.10909125"]), "28.2.13676358");
  assert.equal(newest(["27.2.12479018", "side-by-side", ".DS_Store"]), "27.2.12479018");
  assert.equal(newest([]), undefined);
});

test("both phone and emulator ABIs are built", () => {
  assert.deepEqual(ABIS, { "arm64-v8a": "aarch64-linux-android", x86_64: "x86_64-linux-android" });
});

test("the cross environment points Cargo, cc and OpenSSL at the NDK", () => {
  const ndk = join("sdk", "ndk", "27.2.12479018");
  const bin = join(ndk, "toolchains", "llvm", "prebuilt", "linux-x86_64", "bin");
  const env = crossEnv("aarch64-linux-android", ndk, "linux", { PATH: "/usr/bin", HOME: "/home/me" });
  assert.equal(env.CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER, join(bin, `aarch64-linux-android${API}-clang`));
  assert.equal(env.CC_aarch64_linux_android, env.CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER);
  assert.equal(env.AR_aarch64_linux_android, join(bin, "llvm-ar"));
  assert.equal(env.RANLIB_aarch64_linux_android, join(bin, "llvm-ranlib"));
  assert.equal(env.ANDROID_NDK_HOME, ndk);
  assert.ok(env.PATH.startsWith(bin), "the NDK's tools come first in PATH");
  assert.equal(env.HOME, "/home/me", "the rest of the environment is kept");
});

test("on Windows the compiler wrappers are .cmd scripts and the tools .exe", () => {
  assert.equal(hostTag("win32"), "windows-x86_64");
  const env = crossEnv("x86_64-linux-android", "ndk", "win32", { Path: "C:\Windows" });
  assert.ok(env.CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER.endsWith(`x86_64-linux-android${API}-clang.cmd`));
  assert.ok(env.AR_x86_64_linux_android.endsWith("llvm-ar.exe"));
  assert.ok(env.PATH.endsWith("C:\Windows"));
});
