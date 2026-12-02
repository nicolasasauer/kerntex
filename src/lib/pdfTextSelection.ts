// Mouse selection over pdf.js text layers, after pdf.js's own viewer (TextLayerBuilder).
//
// Text spans sit loose on the page, so a drag that leaves them (a margin, the gap
// between lines) would otherwise select nothing or jump to the end of the page.
// Each layer has an `.endOfContent` div: while a drag is on, it covers the layer and
// is moved in the DOM right next to the selection's moving end, so the browser
// extends the selection in reading order up to the pointer.

function endOf(layer: Element): HTMLElement | null {
  return layer.querySelector<HTMLElement>(".endOfContent");
}

function reset(layer: HTMLElement) {
  const end = endOf(layer);
  if (end) {
    end.style.width = "";
    end.style.height = "";
    layer.append(end);
  }
  layer.classList.remove("selecting");
}

/** Installs the selection handling for every `.textLayer` under `root`; returns the cleanup. */
export function trackTextSelection(root: HTMLElement): () => void {
  let pointerDown = false;
  let prevRange: Range | null = null;
  const layers = () => root.querySelectorAll<HTMLElement>(".textLayer");
  const resetAll = () => {
    layers().forEach(reset);
    prevRange = null;
  };

  const onDown = () => {
    pointerDown = true;
  };
  const onMouseDown = (e: MouseEvent) => {
    (e.target as Element).closest?.(".textLayer")?.classList.add("selecting");
  };
  const onUp = () => {
    pointerDown = false;
    resetAll();
  };
  const onKeyUp = () => {
    if (!pointerDown) resetAll();
  };

  const onSelectionChange = () => {
    const sel = document.getSelection();
    if (!sel || sel.rangeCount === 0) return resetAll();
    const range = sel.getRangeAt(0);
    // Selections in the editor and elsewhere: nothing to do unless a PDF selection just ended.
    if (!root.contains(range.commonAncestorContainer) && !root.querySelector(".textLayer.selecting")) return;
    for (const layer of layers()) {
      if (range.intersectsNode(layer)) layer.classList.add("selecting");
      else reset(layer);
    }
    // Which end is moving: the start when the end stayed put since the last change.
    const modifyStart =
      !!prevRange &&
      (range.compareBoundaryPoints(Range.END_TO_END, prevRange) === 0 ||
        range.compareBoundaryPoints(Range.START_TO_END, prevRange) === 0);
    let anchor: Node | null = modifyStart ? range.startContainer : range.endContainer;
    if (anchor?.nodeType === Node.TEXT_NODE) anchor = anchor.parentNode;
    if (!modifyStart && range.endOffset === 0 && anchor) {
      // The end sits before the first character of a node: step back to the last node with content.
      do {
        while (anchor && !anchor.previousSibling) anchor = anchor.parentNode;
        anchor = anchor?.previousSibling ?? null;
      } while (anchor && !anchor.childNodes.length);
    }
    const parent = anchor?.parentElement;
    const layer = parent?.closest<HTMLElement>(".textLayer");
    const end = layer && endOf(layer);
    if (anchor && parent && layer && end) {
      end.style.width = layer.style.width;
      end.style.height = layer.style.height;
      parent.insertBefore(end, modifyStart ? anchor : anchor.nextSibling);
    }
    prevRange = range.cloneRange();
  };

  document.addEventListener("pointerdown", onDown);
  root.addEventListener("mousedown", onMouseDown);
  document.addEventListener("pointerup", onUp);
  document.addEventListener("keyup", onKeyUp);
  document.addEventListener("selectionchange", onSelectionChange);
  window.addEventListener("blur", onUp);
  return () => {
    document.removeEventListener("pointerdown", onDown);
    root.removeEventListener("mousedown", onMouseDown);
    document.removeEventListener("pointerup", onUp);
    document.removeEventListener("keyup", onKeyUp);
    document.removeEventListener("selectionchange", onSelectionChange);
    window.removeEventListener("blur", onUp);
  };
}
