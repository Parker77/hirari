(() => {
  // Hirari—ひらり Android mobile immersion script (tap-to-lookup across <ruby>/<rt> & inline tags).
  if (window.__hirariMobileInjected) return;
  Object.defineProperty(window, "__hirariMobileInjected", { value: true, enumerable: false });

  const JP_RE = /[\u3040-\u30FF\u4E00-\u9FFF]/;
  const SENTENCE_STOP = /[。！？\n\r]/;
  const HIT_PAD_PX = 14;
  const BLOCK_TAGS = new Set([
    "ADDRESS", "ARTICLE", "ASIDE", "BLOCKQUOTE", "DD", "DETAILS", "DIALOG", "DIV", "DL", "DT",
    "FIELDSET", "FIGCAPTION", "FIGURE", "FOOTER", "FORM", "H1", "H2", "H3", "H4", "H5", "H6",
    "HEADER", "HGROUP", "HR", "LI", "MAIN", "NAV", "OL", "P", "PRE", "SECTION", "TABLE", "TD",
    "TH", "TR", "UL", "BODY"
  ]);
  const SKIP_TAGS = new Set(["RT", "RP", "SCRIPT", "STYLE", "NOSCRIPT", "SVG", "TEXTAREA", "INPUT"]);

  let highlightLayer = null;
  let lastSegments = null;
  let lastSentenceStart = 0;
  let lastSentence = "";
  let currentTheme = "kinari";
  let highlightEnabled = true;

  function ensureLayer() {
    if (highlightLayer) return highlightLayer;
    const host = document.createElement("div");
    const shadow = host.attachShadow({ mode: "closed" });
    const style = document.createElement("style");
    style.textContent = `
      :host { all: initial; position: fixed; inset: 0; z-index: 2147483647; pointer-events: none; }
      .hl-layer { position: fixed; inset: 0; pointer-events: none; }
      .hl-rect { position: fixed; border-radius: 4px; pointer-events: none; }
    `;
    highlightLayer = document.createElement("div");
    highlightLayer.className = "hl-layer";
    shadow.appendChild(style);
    shadow.appendChild(highlightLayer);
    (document.body || document.documentElement).appendChild(host);
    return highlightLayer;
  }

  function clearHighlight() {
    if (highlightLayer) highlightLayer.textContent = "";
  }

  function mergeLineRects(rawRects) {
    const merged = [];
    for (const r of rawRects) {
      let cur = { left: r.left, top: r.top, right: r.right, bottom: r.bottom };
      let combined = true;
      while (combined) {
        combined = false;
        for (let i = 0; i < merged.length; i++) {
          const m = merged[i];
          const wA = cur.right - cur.left, hA = cur.bottom - cur.top;
          const wB = m.right - m.left, hB = m.bottom - m.top;
          const vOverlap = Math.min(cur.bottom, m.bottom) - Math.max(cur.top, m.top);
          const hOverlap = Math.min(cur.right, m.right) - Math.max(cur.left, m.left);
          const sameH = vOverlap > Math.min(hA, hB) * 0.45 && cur.left <= m.right + 6 && m.left <= cur.right + 6;
          const sameV = hOverlap > Math.min(wA, wB) * 0.45 && cur.top <= m.bottom + 6 && m.top <= cur.bottom + 6;
          if (sameH || sameV) {
            cur = {
              left: Math.min(cur.left, m.left),
              top: Math.min(cur.top, m.top),
              right: Math.max(cur.right, m.right),
              bottom: Math.max(cur.bottom, m.bottom),
            };
            merged.splice(i, 1);
            combined = true;
            break;
          }
        }
      }
      merged.push(cur);
    }
    return merged;
  }

  function isInsideSkippedTag(node, stopAt) {
    let cur = node.parentElement;
    while (cur && cur !== stopAt) {
      if (SKIP_TAGS.has(cur.tagName)) return true;
      cur = cur.parentElement;
    }
    return false;
  }

  function findEnclosingBlock(node) {
    let cur = node.parentElement;
    while (cur && cur !== document.body && cur !== document.documentElement) {
      if (BLOCK_TAGS.has(cur.tagName)) return cur;
      cur = cur.parentElement;
    }
    return document.body || document.documentElement;
  }

  function hitTestJapaneseChar(x, y) {
    let node = null, offset = 0;
    if (document.caretPositionFromPoint) {
      const pos = document.caretPositionFromPoint(x, y);
      if (pos && pos.offsetNode) { node = pos.offsetNode; offset = pos.offset; }
    } else if (document.caretRangeFromPoint) {
      const range = document.caretRangeFromPoint(x, y);
      if (range && range.startContainer) { node = range.startContainer; offset = range.startOffset; }
    }
    if (!node || node.nodeType !== Node.TEXT_NODE) return null;
    if (isInsideSkippedTag(node, document.body)) return null;
    const text = node.nodeValue || "";
    const candidates = [];
    if (offset >= 0 && offset < text.length) candidates.push(offset);
    if (offset - 1 >= 0 && offset - 1 < text.length) candidates.push(offset - 1);

    const range = document.createRange();
    for (const idx of candidates) {
      if (!JP_RE.test(text[idx])) continue;
      try { range.setStart(node, idx); range.setEnd(node, idx + 1); } catch { continue; }
      const rect = range.getBoundingClientRect();
      if (rect.width > 0 && rect.height > 0 &&
          x >= rect.left - HIT_PAD_PX && x <= rect.right + HIT_PAD_PX &&
          y >= rect.top - HIT_PAD_PX && y <= rect.bottom + HIT_PAD_PX) {
        return { node, offset: idx };
      }
    }
    return null;
  }

  function extractBlockSentence(hitNode, hitOffset) {
    const block = findEnclosingBlock(hitNode);
    const segments = [];
    let fullText = "";
    let globalOffset = -1;
    const walker = document.createTreeWalker(block, NodeFilter.SHOW_TEXT, {
      acceptNode(n) {
        if (!n.nodeValue || isInsideSkippedTag(n, block)) return NodeFilter.FILTER_REJECT;
        return NodeFilter.FILTER_ACCEPT;
      }
    });
    let cur;
    while ((cur = walker.nextNode())) {
      const val = cur.nodeValue;
      const start = fullText.length;
      if (cur === hitNode) globalOffset = start + hitOffset;
      fullText += val;
      segments.push({ node: cur, start, end: fullText.length });
      if (globalOffset >= 0 && fullText.length - globalOffset >= 240) break;
    }
    if (globalOffset < 0) return null;
    let start = globalOffset;
    while (start > 0 && globalOffset - start < 120 && !SENTENCE_STOP.test(fullText[start - 1])) start--;
    let end = globalOffset + 1;
    while (end < fullText.length && end - start < 240 && !SENTENCE_STOP.test(fullText[end])) end++;
    return {
      sentence: fullText.slice(start, end),
      charOffset: Array.from(fullText.slice(start, globalOffset)).length,
      sentenceStartInBlock: start,
      segments
    };
  }

  function cpToUtf16(str, cpIdx) {
    let cp = 0, i = 0;
    for (const ch of str) {
      if (cp === cpIdx) return i;
      i += ch.length;
      cp++;
    }
    return i;
  }

  // Expose minimal callback for Kotlin to draw merged highlight or clear it
  window.__hirariApplyHighlight = (startCp, endCp, theme, enabled) => {
    currentTheme = theme || "kinari";
    highlightEnabled = enabled !== false;
    clearHighlight();
    if (!highlightEnabled || !lastSegments || endCp <= startCp) return;
    const layer = ensureLayer();
    const bStart = lastSentenceStart + cpToUtf16(lastSentence, startCp);
    const bEnd = lastSentenceStart + cpToUtf16(lastSentence, endCp);
    const rawRects = [];
    const r = document.createRange();
    for (const seg of lastSegments) {
      if (seg.end <= bStart || seg.start >= bEnd) continue;
      const ls = Math.max(0, bStart - seg.start);
      const le = Math.min(seg.end - seg.start, bEnd - seg.start);
      if (le <= ls) continue;
      try {
        r.setStart(seg.node, ls); r.setEnd(seg.node, le);
        for (const rect of r.getClientRects()) {
          if (rect.width > 0 && rect.height > 0) rawRects.push(rect);
        }
      } catch {}
    }
    const fill = currentTheme === "yodoku" ? "rgba(245, 164, 130, 0.24)" : "rgba(139, 32, 19, 0.14)";
    const ring = currentTheme === "yodoku" ? "rgba(245, 164, 130, 0.48)" : "rgba(139, 32, 19, 0.30)";
    for (const rect of mergeLineRects(rawRects)) {
      const div = document.createElement("div");
      div.className = "hl-rect";
      div.style.left = Math.round(rect.left - 2) + "px";
      div.style.top = Math.round(rect.top - 1) + "px";
      div.style.width = Math.round((rect.right - rect.left) + 4) + "px";
      div.style.height = Math.round((rect.bottom - rect.top) + 2) + "px";
      div.style.background = fill;
      div.style.border = "1px solid " + ring;
      layer.appendChild(div);
    }
  };
  window.__hirariClearHighlight = clearHighlight;

  function triggerLookupAt(clientX, clientY) {
    const hit = hitTestJapaneseChar(clientX, clientY);
    if (!hit) { clearHighlight(); return false; }
    const ext = extractBlockSentence(hit.node, hit.offset);
    if (!ext) return false;
    lastSegments = ext.segments;
    lastSentenceStart = ext.sentenceStartInBlock;
    lastSentence = ext.sentence;
    if (window.HirariAndroid && typeof window.HirariAndroid.onTapLookup === "function") {
      window.HirariAndroid.onTapLookup(ext.sentence, ext.charOffset);
      return true;
    }
    return false;
  }

  document.addEventListener("click", (e) => {
    // Let normal links & buttons work untouched on tap!
    if (e.target && e.target.closest && e.target.closest("a[href], button, input, select, textarea")) {
      clearHighlight();
      return;
    }
    triggerLookupAt(e.clientX, e.clientY);
  }, { passive: true });

  // Also support long-press on Japanese text (even inside links!)
  document.addEventListener("contextmenu", (e) => {
    if (triggerLookupAt(e.clientX, e.clientY)) {
      e.preventDefault();
    }
  });

  document.addEventListener("scroll", clearHighlight, { passive: true, capture: true });
})();
