// Android: picking files on the device, sharing and saving exports, the
// system bar colours. Native parts live in MainActivity.kt (KernTeXAndroid).

interface AndroidBridge {
  share(path: string, mime: string, title: string): boolean;
  saveAs(path: string, mime: string, name: string): boolean;
  setTheme(theme: string): void;
  takeIncoming(): string;
  systemDark(): boolean;
}

function bridge(): AndroidBridge | null {
  return (window as unknown as { KernTeXAndroid?: AndroidBridge }).KernTeXAndroid ?? null;
}

/** Opens the system file picker; resolves with the chosen files (empty when cancelled). */
export function pickDeviceFiles(opts: { accept?: string; multiple?: boolean } = {}): Promise<File[]> {
  return new Promise((resolve) => {
    const input = document.createElement("input");
    input.type = "file";
    if (opts.accept) input.accept = opts.accept;
    input.multiple = !!opts.multiple;
    input.style.display = "none";
    let done = false;
    const finish = (files: File[]) => {
      if (done) return;
      done = true;
      input.remove();
      resolve(files);
    };
    input.addEventListener("change", () => finish(Array.from(input.files ?? [])));
    input.addEventListener("cancel", () => finish([]));
    document.body.appendChild(input);
    input.click();
  });
}

/** The file's content, base64-encoded. */
export function fileBase64(f: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const r = new FileReader();
    r.onload = () => resolve(String(r.result).replace(/^data:[^,]*,/, ""));
    r.onerror = () => reject({ source: "fileSystem", title: `Couldn't read “${f.name}”`, detail: String(r.error), hint: "Try picking the file again." });
    r.readAsDataURL(f);
  });
}

const MIME: Record<string, string> = { pdf: "application/pdf", zip: "application/zip" };

export function mimeOf(path: string): string {
  return MIME[path.split(".").pop()?.toLowerCase() ?? ""] ?? "application/octet-stream";
}

/** Opens Android's share sheet for an exported file. */
export function shareFile(path: string, title: string): boolean {
  return bridge()?.share(path, mimeOf(path), title) ?? false;
}

/** Lets the user pick where to save an exported file. Resolves when done: true = saved. */
export function saveFileAs(path: string): Promise<{ ok: boolean; error: string }> {
  const b = bridge();
  if (!b) return Promise.resolve({ ok: false, error: "Saving needs the Android app." });
  return new Promise((resolve) => {
    (window as unknown as { __kerntexSaved?: (ok: boolean, error: string) => void }).__kerntexSaved = (ok, error) => resolve({ ok, error });
    if (!b.saveAs(path, mimeOf(path), path.split("/").pop() ?? "export")) resolve({ ok: false, error: "The file couldn't be handed to Android." });
  });
}

export function setSystemBarTheme(theme: "light" | "dark" | "system") {
  bridge()?.setTheme(theme);
}

export const hasBridge = () => bridge() !== null;

/** A ZIP another app handed to KernTeX ("Open with" / "Share"), once. */
export function takeIncoming(): string | null {
  return bridge()?.takeIncoming() || null;
}

/** Calls `cb` now and whenever another app hands over a ZIP. */
export function onIncoming(cb: (path: string) => void) {
  const check = () => {
    const p = takeIncoming();
    if (p) cb(p);
  };
  (window as unknown as { __kerntexIncoming?: () => void }).__kerntexIncoming = check;
  check();
}

/** Follows Android's dark mode: calls `cb` now and on every switch. */
export function onSystemDark(cb: (dark: boolean) => void) {
  const b = bridge();
  if (!b) return;
  (window as unknown as { __kerntexSystemDark?: (dark: boolean) => void }).__kerntexSystemDark = cb;
  cb(b.systemDark());
}
