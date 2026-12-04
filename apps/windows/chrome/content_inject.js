(() => {
  // Hirari (ひらり) injected immersion overlay — closed Shadow DOM, WCAG AAA, zero-DOM-mutation highlight.
  if (window.__hirariInjected) return;
  Object.defineProperty(window, "__hirariInjected", { value: true, enumerable: false });

  const JP_RE = /[\u3040-\u30FF\u4E00-\u9FFF]/;
  const SENTENCE_STOP = /[。！？\n\r]/;
  const HIT_PAD_PX = 3;

  let reqSeq = 1;
  let activeReqId = 0;
  let hoverTimer = null;
  let lastQueryKey = "";
  let pendingHit = null; // { node, sentenceStart, rect }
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

  function drawHighlight(node, utf16Start, utf16End) {
    clearHighlight();
    if (!hoverHighlightEnabled || !highlightLayer || !node) return;
    const text = node.nodeValue || "";
    const s = Math.max(0, Math.min(utf16Start, text.length));
    const e = Math.max(s, Math.min(utf16End, text.length));
    if (e <= s) return;
    try {
      const r = document.createRange();
      r.setStart(node, s);
      r.setEnd(node, e);
      const rects = r.getClientRects();
      const fill = currentTheme === "yodoku" ? "rgba(245, 164, 130, 0.22)" : "rgba(139, 32, 19, 0.13)";
      const ring = currentTheme === "yodoku" ? "rgba(245, 164, 130, 0.45)" : "rgba(139, 32, 19, 0.28)";
      for (const rect of rects) {
        if (rect.width <= 0 || rect.height <= 0) continue;
        const div = document.createElement("div");
        div.className = "hl-rect";
        div.style.left = Math.round(rect.left - 2) + "px";
        div.style.top = Math.round(rect.top - 1) + "px";
        div.style.width = Math.round(rect.width + 4) + "px";
        div.style.height = Math.round(rect.height + 2) + "px";
        div.style.background = fill;
        div.style.border = "1px solid " + ring;
        highlightLayer.appendChild(div);
      }
    } catch {}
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

  function extractSentenceAndOffset(text, offset) {
    let start = offset;
    while (start > 0 && offset - start < 100 && !SENTENCE_STOP.test(text[start - 1])) start--;
    let end = offset + 1;
    while (end < text.length && end - start < 200 && !SENTENCE_STOP.test(text[end])) end++;
    const sentence = text.slice(start, end);
    const charOffset = Array.from(text.slice(start, offset)).length;
    return { sentence, charOffset, sentenceStart: start };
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
    const extracted = extractSentenceAndOffset(hit.node.nodeValue, hit.offset);
    const key = extracted.sentence + "@" + extracted.charOffset;
    if (!pinToPanel && key === lastQueryKey) return;
    lastQueryKey = key;

    const reqId = reqSeq++;
    activeReqId = reqId;
    pendingHit = { node: hit.node, sentence: extracted.sentence, sentenceStart: extracted.sentenceStart, rect: hit.rect };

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

    // Draw gentle rounded highlight around the exact matched word (zero DOM mutation!)
    const u16Start = pendingHit.sentenceStart + codePointIndexToUtf16(pendingHit.sentence, data.match_char_start || 0);
    const u16End = pendingHit.sentenceStart + codePointIndexToUtf16(pendingHit.sentence, data.match_char_end || 0);
    drawHighlight(pendingHit.node, u16Start, u16End);

    positionPopup(box, pendingHit.rect);
  });
})();
