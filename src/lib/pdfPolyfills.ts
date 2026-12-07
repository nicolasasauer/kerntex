// What pdf.js's legacy build expects but doesn't bring itself (it polyfills
// the rest with core-js). Old Android WebViews lack both: Chrome added
// Promise.withResolvers in 119 and ArrayBuffer.transferToFixedLength in 114.
// Loaded before the legacy build in the page and in its worker.

if (typeof (Promise as { withResolvers?: unknown }).withResolvers !== "function") {
  Object.defineProperty(Promise, "withResolvers", {
    configurable: true,
    writable: true,
    value: function withResolvers<T>() {
      let resolve!: (value: T | PromiseLike<T>) => void;
      let reject!: (reason?: unknown) => void;
      const promise = new Promise<T>((res, rej) => {
        resolve = res;
        reject = rej;
      });
      return { promise, resolve, reject };
    },
  });
}

type Transferable = ArrayBuffer & { transferToFixedLength?: (length?: number) => ArrayBuffer };
const proto = ArrayBuffer.prototype as Transferable;
if (typeof proto.transferToFixedLength !== "function") {
  Object.defineProperty(proto, "transferToFixedLength", {
    configurable: true,
    writable: true,
    // A copy instead of a move: the same result for pdf.js, which drops the old buffer.
    value: function transferToFixedLength(this: ArrayBuffer, length = this.byteLength) {
      const copy = new Uint8Array(length);
      copy.set(new Uint8Array(this, 0, Math.min(length, this.byteLength)));
      return copy.buffer;
    },
  });
}

export {};
