(() => {
  // Hirari (ひらり) injected immersion overlay — closed Shadow DOM, strict hit-testing, zero globals.
  if (window.__hirariInjected) return;
  Object.defineProperty(window, "__hirariInjected", { value: true, enumerable: false });

  const JP_RE = /[\u3040-\u30FF\u4E00-\u9FFF]/;
  const SENTENCE_STOP = /[。！？\n\r]/;
  const HIT_PAD_PX = 3;

  let reqSeq = 1;
  let activeReqId = 0;
  let hoverTimer = null;
  let lastQueryKey = "";
  let pendingAnchorRect = null;
  let popupHost = null;
  let shadowRoot = null;
  let popupBox = null;

  function ensurePopup() {
    if (popupBox) return popupBox;
    popupHost = document.createElement("div");
    popupHost.setAttribute("data-hirari-host", "1");
    shadowRoot = popupHost.attachShadow({ mode: "closed" });

    const style = document.createElement("style");
    style.textContent = `
      :host { all: initial; position: fixed; z-index: 2147483647; pointer-events: none; }
      .box {
        position: fixed;
        max-width: 340px;
        background: #faf8f5;
        color: #1c1917;
        border: 1px solid #d6d3cd;
        border-radius: 8px;
        box-shadow: 0 8px 24px rgba(0,0,0,0.16);
        padding: 10px 12px;
        font-family: "BIZ UDPGothic", "Yu Gothic UI", "Segoe UI", sans-serif;
        font-size: 13px;
        line-height: 1.5;
        display: none;
        pointer-events: none;
      }
      .head { font-size: 18px; font-weight: 700; margin-bottom: 2px; }
      .reading { color: #1d4ed8; font-size: 12px; font-weight: 600; margin-bottom: 4px; }
      .alt { color: #57534e; font-size: 11px; margin-bottom: 6px; }
      .inflect { color: #7c3aed; font-size: 11px; margin-bottom: 4px; }
      .gloss { margin: 0; padding-left: 16px; font-size: 12px; }
      .hint { color: #78716c; font-size: 10px; margin-top: 6px; }
    `;
    popupBox = document.createElement("div");
    popupBox.className = "box";
    shadowRoot.appendChild(style);
    shadowRoot.appendChild(popupBox);
    (document.body || document.documentElement).appendChild(popupHost);
    return popupBox;
  }

  function hidePopup() {
    activeReqId = 0;
    lastQueryKey = "";
    pendingAnchorRect = null;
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

  /**
   * Returns `{ node, offset, rect }` ONLY if `(x, y)` is strictly inside a Japanese character's
   * actual rendered bounding box. Prevents caretRangeFromPoint snapping across whitespace!
   */
  function hitTestJapaneseChar(x, y) {
    let node = null;
    let offset = 0;

    if (document.caretPositionFromPoint) {
      const pos = document.caretPositionFromPoint(x, y);
      if (pos && pos.offsetNode) {
        node = pos.offsetNode;
        offset = pos.offset;
      }
    } else if (document.caretRangeFromPoint) {
      const range = document.caretRangeFromPoint(x, y);
      if (range && range.startContainer) {
        node = range.startContainer;
        offset = range.startOffset;
      }
    }

    if (!node || node.nodeType !== Node.TEXT_NODE) return null;
    const text = node.nodeValue || "";
    if (!text.length) return null;

    // caretPositionFromPoint returns the caret boundary: hovering the right half of char i
    // often yields offset = i + 1, so check both [offset, offset+1] and [offset-1, offset].
    const candidates = [];
    if (offset >= 0 && offset < text.length) candidates.push(offset);
    if (offset - 1 >= 0 && offset - 1 < text.length) candidates.push(offset - 1);

    const range = document.createRange();
    for (const idx of candidates) {
      if (!JP_RE.test(text[idx])) continue;
      try {
        range.setStart(node, idx);
        range.setEnd(node, idx + 1);
      } catch {
        continue;
      }
      const rect = range.getBoundingClientRect();
      if (pointInRect(x, y, rect)) {
        return { node, offset: idx, rect };
      }
    }

    return null;
  }

  function extractSentenceAndOffset(text, offset) {
    let start = offset;
    while (start > 0 && offset - start < 100 && !SENTENCE_STOP.test(text[start - 1])) {
      start--;
    }
    let end = offset + 1;
    while (end < text.length && end - start < 200 && !SENTENCE_STOP.test(text[end])) {
      end++;
    }
    const sentence = text.slice(start, end);
    const charOffset = Array.from(text.slice(start, offset)).length;
    return { sentence, charOffset };
  }

  function positionPopup(box, anchorRect) {
    // Measure rendered box off-screen before placing cleanly relative to the hovered character.
    box.style.visibility = "hidden";
    box.style.display = "block";
    const bw = box.offsetWidth || 300;
    const bh = box.offsetHeight || 120;

    let left = anchorRect.left;
    if (left + bw > window.innerWidth - 8) {
      left = window.innerWidth - bw - 8;
    }
    left = Math.max(8, left);

    let top = anchorRect.bottom + 8;
    if (top + bh > window.innerHeight - 8) {
      top = anchorRect.top - bh - 8;
    }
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
    if (!pinToPanel && key === lastQueryKey) {
      // Still hovering the exact same character — keep the anchored popup steady.
      return;
    }
    lastQueryKey = key;

    const reqId = reqSeq++;
    activeReqId = reqId;
    pendingAnchorRect = hit.rect;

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
    // Immediately dismiss popup if cursor moved off Japanese text into whitespace.
    const quickHit = hitTestJapaneseChar(e.clientX, e.clientY);
    if (!quickHit) {
      hidePopup();
      return;
    }
    const x = e.clientX;
    const y = e.clientY;
    hoverTimer = setTimeout(() => triggerLookup(x, y, false), 60);
  }, { passive: true });

  document.addEventListener("click", (e) => {
    if (hitTestJapaneseChar(e.clientX, e.clientY)) {
      triggerLookup(e.clientX, e.clientY, true);
    } else {
      hidePopup();
    }
  }, { passive: true });

  document.addEventListener("scroll", hidePopup, { passive: true, capture: true });
  document.addEventListener("mouseleave", hidePopup, { passive: true });
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") hidePopup();
  });

  window.chrome.webview.addEventListener("message", (ev) => {
    const msg = ev.data;
    if (!msg || msg.type !== "lookup_result") return;
    // Drop stale responses if the user already moved away or triggered a newer lookup.
    if (msg.reqId !== activeReqId || !pendingAnchorRect) return;

    const data = msg.data;
    if (!data) {
      hidePopup();
      return;
    }

    const box = ensurePopup();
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

    positionPopup(box, pendingAnchorRect);
  });
})();
