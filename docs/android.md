# KernTeX for Android

The Android app is the same KernTeX — the Svelte UI and the Rust core — built
with Tauri 2 for phones and tablets. LaTeX compiles **on the device** with a
bundled Tectonic, Typst with the built-in Typst compiler, and Git is built in
too. Nothing goes to a server, except the LaTeX packages Tectonic downloads on
first use (as on the desktop) and the Git remotes you push to.

An experimental second interface for the same core, written in Flutter, lives
in `mobile/`: see [flutter.md](flutter.md). It isn't released.

## What's different from the desktop

| | Desktop | Android |
|---|---|---|
| Projects | Any folder | Stored inside the app (`Projects` on the start screen). Get them in with **New project**, **Clone from Git** or **Import ZIP**; get them out with Git, **Share** or **Export** |
| Layout | Tree · editor · PDF | Phone: one panel at a time with a tab bar (Files, Edit, PDF, Problems, Git). Tablet: side by side; in portrait the sidebar slides over the editor |
| LaTeX engine | Tectonic or latexmk | Tectonic (bundled) |
| Git sign-in | Your system's Git (credential manager, SSH) | **Git sign-ins**: *Sign in with GitHub* (confirm a code in the browser, no token to create), or user name + access token per server (GitLab, Overleaf, Codeberg …), stored in the app's private storage |
| Deleting | System trash | The app's own trash, emptied after 30 days |
| Exports | Save dialog | **Save to device** (choose a place) or **Share** (any app) |
| AI assistants (MCP) | Yes | No |

Extras on Android: **Open with / Share → KernTeX** on a ZIP (an Overleaf
download from Files, Gmail or Drive) imports it as a project; the system fonts
(Roboto, Noto …) work in Typst (`#set text(font: "Roboto")`) and LaTeX
(`\setmainfont{Roboto}`); pinch to zoom the PDF; open files are saved
whenever the app leaves the screen; a key bar above the keyboard (`\ { } $ [ ] _ ^ & % …`, undo,
redo, ⇥ to take a suggestion or indent, cursor keys), the back button closes dialogs and panels, then the
project, and the status/navigation bars follow the app's theme.

## How Tectonic and Git run on Android

Neither exists for Android, so `scripts/android/` cross-compiles them with the
NDK:

- `build-tectonic.sh <target>` builds zlib, libpng, FreeType, Graphite2, expat,
  Fontconfig and ICU as static libraries, then Tectonic 0.17 against them
  (OpenSSL is vendored). Result: one executable that only needs Android's libc.
- `build-git.sh <target>` builds OpenSSL and curl, then Git 2.47 (`git` and its
  HTTPS helper `git-remote-http`).

Android only lets an app execute files from its native library folder, so the
executables ship in the APK as `libtectonic.so`, `libgit.so` and
`libgit-remote-http.so` (`jniLibs`, unpacked at install time:
`extractNativeLibs`/`useLegacyPackaging`). At start-up
`src-tauri/src/mobile.rs` points KernTeX at them and prepares their
environment: Tectonic's package cache, a Fontconfig configuration for the
system fonts (`\setmainfont{Roboto}` works), Android's CA certificates, Git's
exec path (symlinks under the real helper names), and a credential store for the
Git sign-ins. The Rust code that runs them (`core/compile.rs`, `core/git.rs`) is
the same as on the desktop.

Sizes: the APK for one architecture is about 45 MB (Tectonic with ICU's data is
the largest part); Google Play delivers only the device's architecture. The
LaTeX packages are downloaded on demand and cached (typically 50–200 MB).

## Building in GitHub Actions

`.github/workflows/android.yml` runs on pushes to `main` and `android/**`, on
pull requests, on `v*` tags, from **Actions → Android → Run
workflow**, and as part of **Ship release** (`ship.yml`). It

1. builds Tectonic and Git for `arm64-v8a` and `x86_64` (cached until the build
   scripts change),
2. builds the signed **APKs** (`…_android_arm64.apk` for phones and tablets,
   `…_android_x86_64.apk` for Chromebooks and emulators) and the **AAB** for
   Google Play,
3. runs the end-to-end test on a **phone and a tablet emulator**
   (`scripts/android/e2e.mjs`, see below),
4. for releases: attaches the APK to the GitHub release and uploads the AAB to
   Google Play.

Artifacts of every run: `KernTeX-android` (APK + AAB), `e2e-phone` /
`e2e-tablet` (report, screenshots, PDFs, logcat).

### Secrets

Add them under **Settings → Secrets and variables → Actions → New repository
secret**:

| Secret | Value |
|---|---|
| `ANDROID_KEYSTORE_BASE64` | The upload keystore, base64-encoded (see below) |
| `ANDROID_KEYSTORE_PASSWORD` | Its password |
| `ANDROID_KEY_ALIAS` | The key's alias, e.g. `upload` |
| `ANDROID_KEY_PASSWORD` | The key's password (leave out if it's the keystore password) |
| `PLAY_SERVICE_ACCOUNT_JSON` | *Optional.* JSON key of a Google Play service account; enables the automatic upload |

Without the keystore secrets the workflow still works but signs with a
throwaway key — fine for testing, not for the Play Store and not installable
over a Play version.

### Create the upload keystore (once)

```bash
keytool -genkeypair -v -keystore kerntex-upload.jks -alias upload -keyalg RSA -keysize 4096 -validity 10000
```

```bash
base64 -w0 kerntex-upload.jks > kerntex-upload.jks.b64
```

Paste the content of `kerntex-upload.jks.b64` into `ANDROID_KEYSTORE_BASE64`.
Keep the `.jks` file and its passwords safe and **never commit them**. With
Play App Signing (the default) Google keeps the real signing key; this key only
proves that uploads come from you, and Google can reset it if it is lost.

### Google Play

1. In the [Play Console](https://play.google.com/console) create the app
   (package name `io.github.nicolasasauer.kerntex`).
2. **Upload the first AAB by hand** (Google requires it before the API may
   upload): run the workflow, download `KernTeX-android`, and upload the `.aab`
   under **Testing → Internal testing → Create release**.
3. For automatic uploads: Play Console → **Users and permissions** → invite a
   Google Cloud service account (created in Google Cloud → IAM → Service
   accounts, with a JSON key) and give it **Release** permissions for the app.
   Store the JSON key as `PLAY_SERVICE_ACCOUNT_JSON`.
4. Uploads go to the **internal** track for tags; choose another track when
   running the workflow by hand, or with **Ship release → Google Play track**.
   Promote releases in the Play Console.

Store listing material: `docs/android/play-icon-512.png` (icon); take
screenshots from the `e2e-phone` / `e2e-tablet` artifacts. The privacy policy
is `PRIVACY.md` (the app collects no data).

Version codes: CI uses `major·10⁷ + minor·10⁵ + patch·10³ + (run number mod 1000)`,
so every build is higher than the previous one of the same version.

## End-to-end test on the emulator

`scripts/android/e2e.mjs` starts the app (a test build with WebView debugging,
Cargo feature `e2e`), connects over the DevTools protocol and drives the real
backend:

- every project in `tests/android/projects/` (LaTeX: math, babel, TikZ/pgfplots,
  beamer, BibTeX/natbib, biblatex, multi-file with figures, Fontconfig system
  font, KOMA-Script/siunitx, unicode-math, listings/tcolorbox, an expected
  error; Typst: basics, figures/tables, bibliography, a Typst Universe package,
  multi-file, an expected error) is created, compiled twice and checked
  against its `expect.json`;
- all built-in templates and both tours;
- spell checking, PDF/ZIP export;
- Git: version, init, commit, diff, sign-in store, clone over HTTPS, project
  list and delete;
- UI screenshots in portrait, landscape and dark mode.

To add a test project, add a folder with the files and an `expect.json`
(`{"main": "main.tex", "ok": true}`; `"errorLine": n` for expected errors;
`"binary": {"img/x.png": "png"}` for generated images).

Locally, with an emulator or a device connected:

```bash
npx tauri android build --apk --target x86_64 --features e2e
```

```bash
adb install -r src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release.apk
```

```bash
npm i --no-save playwright-core && node scripts/android/e2e.mjs --out e2e-out
```

## Building locally

Needs the Android SDK (platform 36), NDK r27, Java 17+, Rust with the Android
targets, plus `cmake`, `ninja`, `gperf` and `make`.

```bash
rustup target add aarch64-linux-android x86_64-linux-android
```

```bash
export ANDROID_HOME=$HOME/Android/Sdk NDK_HOME=$ANDROID_HOME/ndk/27.2.12479018 ANDROID_NDK_HOME=$ANDROID_HOME/ndk/27.2.12479018
```

```bash
export PATH=$NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin:$PATH RANLIB_aarch64_linux_android=llvm-ranlib AR_aarch64_linux_android=llvm-ar RANLIB_x86_64_linux_android=llvm-ranlib AR_x86_64_linux_android=llvm-ar
```

```bash
scripts/android/build-tectonic.sh aarch64-linux-android && scripts/android/build-git.sh aarch64-linux-android
```

```bash
npx tauri android dev
```

The first native build takes 20–30 minutes (ICU is large); results are cached
in `~/.cache/kerntex-android`. For a signed release build set
`KERNTEX_KEYSTORE_PATH`, `KERNTEX_KEYSTORE_PASSWORD`, `KERNTEX_KEY_ALIAS` and
`KERNTEX_KEY_PASSWORD`, then run `npx tauri android build --apk --aab`.

In the browser mock, `npm run dev` and open `http://localhost:1420/?mobile` to
work on the Android UI (resize the window to phone size).
