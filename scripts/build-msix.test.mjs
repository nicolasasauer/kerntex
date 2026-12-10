// npm run test:scripts
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { msixVersion, renderManifest, identityFromEnv, msixArch, withArchitecture, msixFileName, bundleFileName } from "./build-msix.mjs";

test("MSIX version has four parts ending in 0", () => {
  assert.equal(msixVersion("0.1.0"), "0.1.0.0");
  assert.equal(msixVersion("1.12.3-beta.1"), "1.12.3.0");
  assert.throws(() => msixVersion("dev"));
});

test("identity comes from env, else placeholders", () => {
  const real = identityFromEnv({ MSIX_IDENTITY_NAME: "123Nico.KernTeX", MSIX_PUBLISHER: "CN=ABC", MSIX_PUBLISHER_DISPLAY_NAME: "Nicolas Sauer" });
  assert.equal(real.storeReady, true);
  assert.equal(real.IDENTITY_NAME, "123Nico.KernTeX");
  const partial = identityFromEnv({ MSIX_IDENTITY_NAME: "123Nico.KernTeX", MSIX_PUBLISHER: " " });
  assert.equal(partial.storeReady, false);
  assert.equal(partial.PUBLISHER, "CN=KernTeX Development");
});

test("manifest template renders every placeholder and escapes XML", () => {
  const tpl = readFileSync(new URL("../src-tauri/msix/AppxManifest.xml", import.meta.url), "utf8");
  const xml = renderManifest(tpl, { IDENTITY_NAME: "A.B", PUBLISHER: 'CN=Me & "Co"', PUBLISHER_DISPLAY_NAME: "Me", VERSION: "0.1.0.0" });
  assert.ok(!/\{\{\w+\}\}/.test(xml));
  assert.ok(xml.includes('Publisher="CN=Me &amp; &quot;Co&quot;"'));
  assert.ok(xml.includes('Version="0.1.0.0"'));
  assert.throws(() => renderManifest("{{MISSING}}", {}));
});

test("architecture follows the Rust target", () => {
  assert.equal(msixArch("x86_64-pc-windows-msvc"), "x64");
  assert.equal(msixArch("aarch64-pc-windows-msvc"), "arm64");
  assert.equal(msixArch("", "x64"), "x64");
  assert.equal(msixArch("", "arm64"), "arm64");
  assert.throws(() => msixArch("aarch64-apple-darwin"));
  assert.equal(msixFileName("0.5.0.0", "arm64"), "KernTeX_0.5.0.0_arm64.msix");
});

test("the manifest gets the package architecture", () => {
  const tpl = readFileSync(new URL("../src-tauri/msix/AppxManifest.xml", import.meta.url), "utf8");
  const xml = renderManifest(tpl, { IDENTITY_NAME: "A.B", PUBLISHER: "CN=Me", PUBLISHER_DISPLAY_NAME: "Me", VERSION: "0.1.0.0" });
  assert.ok(withArchitecture(xml, "x64").includes('ProcessorArchitecture="x64"'));
  const arm = withArchitecture(xml, "arm64");
  assert.ok(arm.includes('ProcessorArchitecture="arm64"'));
  assert.ok(!arm.includes('ProcessorArchitecture="x64"'));
  assert.throws(() => withArchitecture("<Package/>", "x64"));
});

test("bundle name lists one package per architecture", () => {
  assert.equal(bundleFileName("0.5.0.0", ["KernTeX_0.5.0.0_arm64.msix", "KernTeX_0.5.0.0_x64.msix"]), "KernTeX_0.5.0.0_x64_arm64.msixbundle");
  assert.throws(() => bundleFileName("0.5.0.0", []));
  assert.throws(() => bundleFileName("0.5.0.0", ["KernTeX_0.5.0.0_x64.msix", "Other_x64.msix", "KernTeX_0.5.0.0_x64.msix"]));
  assert.throws(() => bundleFileName("0.5.0.0", ["KernTeX_0.5.0.0_x86.msix"]));
});
