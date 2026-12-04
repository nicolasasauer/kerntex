# KernTeX for phones and tablets (Flutter shell)

A native user interface around the same Rust core as the desktop app. It is
**experimental**: the released Android app is still the Tauri one
(`src-tauri/gen/android`). How it is built, what works and what is missing:
[docs/flutter.md](../docs/flutter.md).

```sh
npm run build:embed                              # the editor page → assets/editor/
node scripts/flutter/build-rust.mjs x86_64 --debug   # the core → android/app/src/main/jniLibs/
cd mobile && flutter run
```

Tests need no device:

```sh
cd src-tauri && cargo build -p kerntex-ffi       # for the tests against the real core
cd ../mobile && flutter analyze && flutter test
```
