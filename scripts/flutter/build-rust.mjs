// Builds the Rust core (src-tauri/ffi) for Android and puts it where the
// Flutter shell packages it: mobile/android/app/src/main/jniLibs/<abi>/.
//
//   node scripts/flutter/build-rust.mjs                 arm64-v8a and x86_64, release
//   node scripts/flutter/build-rust.mjs x86_64 --debug  one ABI, unoptimized (emulator)
//
// Needs the Android NDK (ANDROID_NDK_HOME, or the newest one in the SDK) and
// the Rust targets: rustup target add aarch64-linux-android x86_64-linux-android
import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readdirSync } from "node:fs";
import { delimiter, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../..", import.meta.url));

/** Android ABI → Rust target. */
export const ABIS = { "arm64-v8a": "aarch64-linux-android", x86_64: "x86_64-linux-android" };
/** The oldest Android the app runs on (Android 7), as in the Tauri app. */
export const API = 24;

/** The NDK's folder for this machine's prebuilt tools. */
export function hostTag(platform = process.platform) {
  return { win32: "windows-x86_64", darwin: "darwin-x86_64", linux: "linux-x86_64" }[platform];
}

/** The newest NDK version among folder names like "27.2.12479018". */
export function newest(versions) {
  const parts = (v) => v.split(".").map(Number);
  return versions
    .filter((v) => /^\d+(\.\d+)*$/.test(v))
    .sort((a, b) => {
      const [x, y] = [parts(a), parts(b)];
      for (let i = 0; i < Math.max(x.length, y.length); i++) if ((x[i] ?? 0) !== (y[i] ?? 0)) return (x[i] ?? 0) - (y[i] ?? 0);
      return 0;
    })
    .at(-1);
}

function findNdk(env = process.env) {
  const given = env.ANDROID_NDK_HOME || env.NDK_HOME || env.ANDROID_NDK_ROOT;
  if (given) return given;
  const sdk = env.ANDROID_HOME || env.ANDROID_SDK_ROOT || (env.LOCALAPPDATA && join(env.LOCALAPPDATA, "Android", "Sdk"));
  const dir = sdk && join(sdk, "ndk");
  const version = dir && existsSync(dir) ? newest(readdirSync(dir)) : undefined;
  if (!version) throw new Error("No Android NDK found. Set ANDROID_NDK_HOME, or install one with the SDK manager.");
  return join(dir, version);
}

/** The environment Cargo, the `cc` crate and OpenSSL's build need to cross-compile for `target`. */
export function crossEnv(target, ndk, platform = process.platform, env = process.env) {
  const bin = join(ndk, "toolchains", "llvm", "prebuilt", hostTag(platform), "bin");
  const exe = platform === "win32" ? ".exe" : "";
  // The NDK's compiler wrappers are scripts: .cmd on Windows.
  const clang = join(bin, `${target}${API}-clang${platform === "win32" ? ".cmd" : ""}`);
  const snake = target.replaceAll("-", "_");
  return {
    ...env,
    ANDROID_NDK_HOME: ndk,
    ANDROID_NDK_ROOT: ndk,
    PATH: `${bin}${delimiter}${env.PATH ?? env.Path ?? ""}`,
    [`CARGO_TARGET_${snake.toUpperCase()}_LINKER`]: clang,
    [`CC_${snake}`]: clang,
    [`AR_${snake}`]: join(bin, `llvm-ar${exe}`),
    [`RANLIB_${snake}`]: join(bin, `llvm-ranlib${exe}`),
  };
}

function main(args) {
  const debug = args.includes("--debug");
  const abis = args.filter((a) => !a.startsWith("--"));
  const ndk = findNdk();
  for (const abi of abis.length ? abis : Object.keys(ABIS)) {
    const target = ABIS[abi];
    if (!target) throw new Error(`Unknown ABI “${abi}”. Known: ${Object.keys(ABIS).join(", ")}`);
    console.log(`Building the core for ${abi} (${target}, ${debug ? "debug" : "release"}) with the NDK in ${ndk}`);
    const cargo = ["build", "-p", "kerntex-ffi", "--target", target, ...(debug ? [] : ["--release"])];
    const run = spawnSync("cargo", cargo, { cwd: join(root, "src-tauri"), env: crossEnv(target, ndk), stdio: "inherit" });
    if (run.status !== 0) process.exit(run.status ?? 1);
    const dest = join(root, "mobile", "android", "app", "src", "main", "jniLibs", abi);
    mkdirSync(dest, { recursive: true });
    copyFileSync(join(root, "src-tauri", "target", target, debug ? "debug" : "release", "libkerntex_ffi.so"), join(dest, "libkerntex_ffi.so"));
    console.log(`→ ${join(dest, "libkerntex_ffi.so")}`);
  }
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  try {
    main(process.argv.slice(2));
  } catch (e) {
    console.error(e.message);
    process.exit(1);
  }
}
