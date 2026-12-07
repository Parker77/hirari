(() => {
  // Hirari (ひらり) injected immersion overlay — closed Shadow DOM, WCAG AAA,
  // cross-node sentence extraction (handles <ruby>/<rt> & inline tags like NHK Easy News),
  // and zero-DOM-mutation multi-node highlight.
  if (window.__hirariInjected) return;
  Object.defineProperty(window, "__hirariInjected", { value: true, enumerable: false });

  const JP_RE = /[\u3040-\u30FF\u4E00-\u9FFF]/;
  const SENTENCE_STOP = /[。！？\n\r]/;
  const HIT_PAD_PX = 3;
  const BLOCK_TAGS = new Set([
    "ADDRESS", "ARTICLE", "ASIDE", "BLOCKQUOTE", "DD", "DETAILS", "DIALOG", "DIV", "DL", "DT",
    "FIELDSET", "FIGCAPTION", "FIGURE", "FOOTER", "FORM", "H1", "H2", "H3", "H4", "H5", "H6",
    "HEADER", "HGROUP", "HR", "LI", "MAIN", "NAV", "OL", "P", "PRE", "SECTION", "TABLE", "TD",
    "TH", "TR", "UL", "BODY"
  ]);
  const SKIP_TAGS = new Set(["RT", "RP", "SCRIPT", "STYLE", "NOSCRIPT", "SVG", "TEXTAREA", "INPUT"]);

  let reqSeq = 1;
  let activeReqId = 0;
  let hoverTimer = null;
  let lastQueryKey = "";
  let pendingHit = null; // { sentence, sentenceStartInBlock, segments, rect }
  let popupHost = null;
  let shadowRoot = null;
  let popupBox = null;
  let highlightLayer = null;
  let currentTheme = "kinari";
  let hoverHighlightEnabled = true;

  function ensureOverlay() {
    if (popupBox) return popupBox;
    popupHost = document.createElement("div");
    popupHost.setAttribute("data-hirari-host", "1");
    shadowRoot = popupHost.attachShadow({ mode: "closed" });

    const style = document.createElement("style");
    style.textContent = `
      :host { all: initial; position: fixed; inset: 0; z-index: 2147483647; pointer-events: none; }
      .hl-layer { position: fixed; inset: 0; pointer-events: none; }
      .hl-rect {
        position: fixed;
        border-radius: 4px;
        pointer-events: none;
        transition: opacity 0.12s ease;
      }
      .box {
        position: fixed;
        max-width: 340px;
        border-radius: 4px;
        padding: 10px 12px;
        font-family: "BIZ UDPGothic", "Yu Gothic UI", "Segoe UI", sans-serif;
        font-size: 13px;
        line-height: 1.55;
        display: none;
        pointer-events: none;
      }
      .box[data-theme="kinari"] {
        background: #FBF9F4;
        color: #1A1714;
        border: 1px solid rgba(26, 23, 20, 0.34);
        box-shadow: 0 10px 28px rgba(26, 23, 20, 0.16);
      }
      .box[data-theme="kinari"] .reading { color: #8B2013; }
      .box[data-theme="kinari"] .alt, .box[data-theme="kinari"] .hint { color: #453F38; }
      .box[data-theme="yodoku"] {
        background: #22262E;
        color: #EFECE6;
        border: 1px solid rgba(239, 236, 230, 0.34);
        box-shadow: 0 12px 32px rgba(0, 0, 0, 0.55);
      }
      .box[data-theme="yodoku"] .reading { color: #F5A482; }
      .box[data-theme="yodoku"] .alt, .box[data-theme="yodoku"] .hint { color: #B8B2A6; }
      .head { font-family: "BIZ UDPMincho", "Yu Mincho", serif; font-size: 19px; font-weight: 700; margin-bottom: 2px; }
      .reading { font-size: 12.5px; font-weight: 600; margin-bottom: 4px; }
      .alt { font-size: 11.5px; margin-bottom: 5px; }
      .inflect { font-size: 11.5px; font-weight: 600; margin-bottom: 4px; }
      .gloss { margin: 0; padding-left: 16px; font-size: 12.5px; }
      .hint { font-size: 10.5px; margin-top: 6px; }
      @media (prefers-reduced-motion: reduce) { .hl-rect { transition: none !important; } }
    `;
    highlightLayer = document.createElement("div");
    highlightLayer.className = "hl-layer";
    popupBox = document.createElement("div");
    popupBox.className = "box";
    popupBox.setAttribute("data-theme", currentTheme);
    shadowRoot.appendChild(style);
    shadowRoot.appendChild(highlightLayer);
    shadowRoot.appendChild(popupBox);
    (document.body || document.documentElement).appendChild(popupHost);
    return popupBox;
  }

  function clearHighlight() {
    if (highlightLayer) highlightLayer.textContent = "";
  }

  /**
   * Merges adjacent DOMRects that lie on the same visual line (horizontal or vertical-rl)
   * so `<ruby>盗<rt>ぬす</rt></ruby>まれた` renders as ONE seamless highlight instead of two overlapping boxes.
   */
  function mergeLineRects(rawRects) {
    const merged = [];
    for (const r of rawRects) {
      let cur = { left: r.left, top: r.top, right: r.right, bottom: r.bottom };
      let combined = true;
      while (combined) {
        combined = false;
        for (let i = 0; i < merged.length; i++) {
          const m = merged[i];
          const wA = cur.right - cur.left;
          const hA = cur.bottom - cur.top;
          const wB = m.right - m.left;
          const hB = m.bottom - m.top;

          const vOverlap = Math.min(cur.bottom, m.bottom) - Math.max(cur.top, m.top);
          const hOverlap = Math.min(cur.right, m.right) - Math.max(cur.left, m.left);
          const sameHorizontalLine =
            vOverlap > Math.min(hA, hB) * 0.45 &&
            cur.left <= m.right + 6 &&
            m.left <= cur.right + 6;
          const sameVerticalCol =
            hOverlap > Math.min(wA, wB) * 0.45 &&
            cur.top <= m.bottom + 6 &&
            m.top <= cur.bottom + 6;

          if (sameHorizontalLine || sameVerticalCol) {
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

  /**
   * Highlights a UTF-16 range [blockStart, blockEnd) across one or more DOM Text nodes,
   * merging adjacent same-line/column rects into a single seamless rounded highlight.
   */
  function drawHighlightAcrossSegments(segments, blockStart, blockEnd) {
    clearHighlight();
    if (!hoverHighlightEnabled || !highlightLayer || !segments || blockEnd <= blockStart) return;

    const rawRects = [];
    const r = document.createRange();
    for (const seg of segments) {
      if (seg.end <= blockStart || seg.start >= blockEnd) continue;
      const localStart = Math.max(0, blockStart - seg.start);
      const localEnd = Math.min(seg.end - seg.start, blockEnd - seg.start);
      if (localEnd <= localStart) continue;
      try {
        r.setStart(seg.node, localStart);
        r.setEnd(seg.node, localEnd);
        for (const rect of r.getClientRects()) {
          if (rect.width > 0 && rect.height > 0) rawRects.push(rect);
        }
      } catch {}
    }

    const fill = currentTheme === "yodoku" ? "rgba(245, 164, 130, 0.22)" : "rgba(139, 32, 19, 0.13)";
    const ring = currentTheme === "yodoku" ? "rgba(245, 164, 130, 0.45)" : "rgba(139, 32, 19, 0.28)";
    for (const rect of mergeLineRects(rawRects)) {
      const div = document.createElement("div");
      div.className = "hl-rect";
      div.style.left = Math.round(rect.left - 2) + "px";
      div.style.top = Math.round(rect.top - 1) + "px";
      div.style.width = Math.round((rect.right - rect.left) + 4) + "px";
      div.style.height = Math.round((rect.bottom - rect.top) + 2) + "px";
      div.style.background = fill;
      div.style.border = "1px solid " + ring;
      highlightLayer.appendChild(div);
    }
  }

  function hidePopup() {
    activeReqId = 0;
    lastQueryKey = "";
    pendingHit = null;
    clearHighlight();
    if (popupBox) popupBox.style.display = "none";
  }

  function pointInRect(x, y, rect) {
    if (!rect || rect.width <= 0 || rect.height <= 0) return false;
    return (
      x >= rect.left - HIT_PAD_PX &&
      x <= rect.right + HIT_PAD_PX &&
      y >= rect.top - HIT_PAD_PX &&
      y <= rect.bottom + HIT_PAD_PX
    );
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
    let node = null;
    let offset = 0;
    if (document.caretPositionFromPoint) {
      const pos = document.caretPositionFromPoint(x, y);
      if (pos && pos.offsetNode) { node = pos.offsetNode; offset = pos.offset; }
    } else if (document.caretRangeFromPoint) {
      const range = document.caretRangeFromPoint(x, y);
      if (range && range.startContainer) { node = range.startContainer; offset = range.startOffset; }
    }
    if (!node || node.nodeType !== Node.TEXT_NODE) return null;
    // Never trigger lookups directly on <rt>/<rp> furigana annotations
    if (isInsideSkippedTag(node, document.body)) return null;

    const text = node.nodeValue || "";
    if (!text.length) return null;

    const candidates = [];
    if (offset >= 0 && offset < text.length) candidates.push(offset);
    if (offset - 1 >= 0 && offset - 1 < text.length) candidates.push(offset - 1);

    const range = document.createRange();
    for (const idx of candidates) {
      if (!JP_RE.test(text[idx])) continue;
      try {
        range.setStart(node, idx);
        range.setEnd(node, idx + 1);
      } catch { continue; }
      const rect = range.getBoundingClientRect();
      if (pointInRect(x, y, rect)) {
        return { node, offset: idx, rect };
      }
    }
    return null;
  }

  /**
   * Walks the enclosing block element, concatenating visible non-<rt>/<rp> text nodes
   * so `<ruby>盗<rt>ぬす</rt></ruby>まれた` is seen as `...盗まれた...`.
   * Bounded to stop ~240 chars after hitNode so huge single-container novels stay O(1).
   */
  function extractBlockSentence(hitNode, hitOffset) {
    const block = findEnclosingBlock(hitNode);
    const segments = [];
    let fullText = "";
    let globalOffset = -1;

    const walker = document.createTreeWalker(block, NodeFilter.SHOW_TEXT, {
      acceptNode(n) {
        if (!n.nodeValue) return NodeFilter.FILTER_REJECT;
        if (isInsideSkippedTag(n, block)) return NodeFilter.FILTER_REJECT;
        return NodeFilter.FILTER_ACCEPT;
      }
    });

    let cur;
    while ((cur = walker.nextNode())) {
      const val = cur.nodeValue;
      const start = fullText.length;
      if (cur === hitNode) {
        globalOffset = start + hitOffset;
      }
      fullText += val;
      segments.push({ node: cur, start, end: fullText.length });
      if (globalOffset >= 0 && fullText.length - globalOffset >= 240) {
        break;
      }
    }

    if (globalOffset < 0) {
      const val = hitNode.nodeValue || "";
      fullText = val;
      globalOffset = hitOffset;
      segments.length = 0;
      segments.push({ node: hitNode, start: 0, end: val.length });
    }

    let start = globalOffset;
    while (start > 0 && globalOffset - start < 120 && !SENTENCE_STOP.test(fullText[start - 1])) {
      start--;
    }
    let end = globalOffset + 1;
    while (end < fullText.length && end - start < 240 && !SENTENCE_STOP.test(fullText[end])) {
      end++;
    }

    const sentence = fullText.slice(start, end);
    const charOffset = Array.from(fullText.slice(start, globalOffset)).length;
    return { sentence, charOffset, sentenceStartInBlock: start, segments };
  }

  function codePointIndexToUtf16(str, cpIdx) {
    let cp = 0;
    let i = 0;
    for (const ch of str) {
      if (cp === cpIdx) return i;
      i += ch.length;
      cp++;
    }
    return i;
  }

  function positionPopup(box, anchorRect) {
    box.style.visibility = "hidden";
    box.style.display = "block";
    const bw = box.offsetWidth || 300;
    const bh = box.offsetHeight || 120;

    let left = anchorRect.left;
    if (left + bw > window.innerWidth - 8) left = window.innerWidth - bw - 8;
    left = Math.max(8, left);

    let top = anchorRect.bottom + 8;
    if (top + bh > window.innerHeight - 8) top = anchorRect.top - bh - 8;
    top = Math.max(8, top);

    box.style.left = Math.round(left) + "px";
    box.style.top = Math.round(top) + "px";
    box.style.visibility = "visible";
  }

  function triggerLookup(x, y, pinToPanel) {
    const hit = hitTestJapaneseChar(x, y);
    if (!hit) {
      if (!pinToPanel) hidePopup();
      return;
    }
    const extracted = extractBlockSentence(hit.node, hit.offset);
    const key = extracted.sentence + "@" + extracted.charOffset;
    if (!pinToPanel && key === lastQueryKey) return;
    lastQueryKey = key;

    const reqId = reqSeq++;
    activeReqId = reqId;
    pendingHit = {
      sentence: extracted.sentence,
      sentenceStartInBlock: extracted.sentenceStartInBlock,
      segments: extracted.segments,
      rect: hit.rect
    };

    window.chrome.webview.postMessage({
      type: "lookup",
      reqId,
      sentence: extracted.sentence,
      charOffset: extracted.charOffset,
      pinToPanel
    });
  }

  document.addEventListener("mousemove", (e) => {
    clearTimeout(hoverTimer);
    if (!hitTestJapaneseChar(e.clientX, e.clientY)) {
      hidePopup();
      return;
    }
    const x = e.clientX;
    const y = e.clientY;
    hoverTimer = setTimeout(() => triggerLookup(x, y, false), 55);
  }, { passive: true });

  document.addEventListener("click", (e) => {
    if (e.button === 0 && hitTestJapaneseChar(e.clientX, e.clientY)) {
      triggerLookup(e.clientX, e.clientY, true);
    } else {
      hidePopup();
    }
  }, { passive: true });

  // Middle-click link -> open in background tab cleanly
  document.addEventListener("auxclick", (e) => {
    if (e.button !== 1) return;
    const a = e.target && e.target.closest ? e.target.closest("a[href]") : null;
    if (a && (a.href.startsWith("http://") || a.href.startsWith("https://"))) {
      e.preventDefault();
      window.chrome.webview.postMessage({ type: "open_link_bg", url: a.href });
    }
  });

  document.addEventListener("scroll", hidePopup, { passive: true, capture: true });
  document.addEventListener("mouseleave", hidePopup, { passive: true });
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") hidePopup();
  });

  window.chrome.webview.addEventListener("message", (ev) => {
    const msg = ev.data;
    if (!msg) return;
    if (msg.type === "hirari_prefs") {
      currentTheme = msg.theme || "kinari";
      hoverHighlightEnabled = msg.hoverHighlight !== false;
      if (popupBox) popupBox.setAttribute("data-theme", currentTheme);
      if (document.documentElement.hasAttribute("data-theme")) {
        document.documentElement.setAttribute("data-theme", currentTheme);
      }
      if (!hoverHighlightEnabled) clearHighlight();
      return;
    }
    if (msg.type !== "lookup_result") return;
    if (msg.reqId !== activeReqId || !pendingHit) return;

    const data = msg.data;
    if (!data) { hidePopup(); return; }

    const box = ensureOverlay();
    box.setAttribute("data-theme", currentTheme);
    box.textContent = "";

    const head = document.createElement("div");
    head.className = "head";
    head.textContent = data.matched_surface;
    box.appendChild(head);

    const reading = document.createElement("div");
    reading.className = "reading";
    reading.textContent = data.in_context_reading;
    box.appendChild(reading);

    if (data.inflection_chain && data.inflection_chain.length) {
      const inf = document.createElement("div");
      inf.className = "inflect";
      inf.textContent = data.inflection_chain.join(" → ");
      box.appendChild(inf);
    }

    if (data.alternative_readings && data.alternative_readings.length) {
      const alt = document.createElement("div");
      alt.className = "alt";
      alt.textContent = "他: " + data.alternative_readings.slice(0, 4).join("・");
      box.appendChild(alt);
    }

    if (data.entries && data.entries.length) {
      const ol = document.createElement("ol");
      ol.className = "gloss";
      for (const g of (data.entries[0].glosses || []).slice(0, 3)) {
        const li = document.createElement("li");
        li.textContent = g;
        ol.appendChild(li);
      }
      box.appendChild(ol);
    }

    const hint = document.createElement("div");
    hint.className = "hint";
    hint.textContent = "クリックで辞書パネルに固定 (例文・漢字・J-J)";
    box.appendChild(hint);

    // Draw gentle rounded highlight across all DOM text nodes belonging to the matched word!
    const u16Start = pendingHit.sentenceStartInBlock + codePointIndexToUtf16(pendingHit.sentence, data.match_char_start || 0);
    const u16End = pendingHit.sentenceStartInBlock + codePointIndexToUtf16(pendingHit.sentence, data.match_char_end || 0);
    drawHighlightAcrossSegments(pendingHit.segments, u16Start, u16End);

    positionPopup(box, pendingHit.rect);
  });
})();
