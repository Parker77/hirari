(() => {
  // Hirari (ひらり) injected immersion overlay — closed Shadow DOM, zero globals, least-privilege IPC.
  if (window.__hirariInjected) return;
  Object.defineProperty(window, "__hirariInjected", { value: true, enumerable: false });

  const JP_RE = /[\u3040-\u30FF\u4E00-\u9FFF]/;
  const SENTENCE_STOP = /[。！？\n\r]/;
  let reqSeq = 1;
  let hoverTimer = null;
  let lastMouse = { x: 0, y: 0 };
  let lastQueryKey = "";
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
    if (popupBox) popupBox.style.display = "none";
  }

  function getCaretAtPoint(x, y) {
    if (document.caretPositionFromPoint) {
      const pos = document.caretPositionFromPoint(x, y);
      if (pos && pos.offsetNode) return { node: pos.offsetNode, offset: pos.offset };
    }
    if (document.caretRangeFromPoint) {
      const range = document.caretRangeFromPoint(x, y);
      if (range && range.startContainer) return { node: range.startContainer, offset: range.startOffset };
    }
    return null;
  }

  function extractSentenceAndOffset(text, offset) {
    if (!text || offset >= text.length) return null;
    if (!JP_RE.test(text[offset])) return null;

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

  function triggerLookup(x, y, pinToPanel) {
    const caret = getCaretAtPoint(x, y);
    if (!caret || caret.node.nodeType !== Node.TEXT_NODE) {
      if (!pinToPanel) hidePopup();
      return;
    }
    const extracted = extractSentenceAndOffset(caret.node.nodeValue, caret.offset);
    if (!extracted) {
      if (!pinToPanel) hidePopup();
      return;
    }
    const key = extracted.sentence + "@" + extracted.charOffset + ":" + (pinToPanel ? "1" : "0");
    if (!pinToPanel && key === lastQueryKey) return;
    lastQueryKey = key;

    const reqId = reqSeq++;
    window.chrome.webview.postMessage({
      type: "lookup",
      reqId,
      sentence: extracted.sentence,
      charOffset: extracted.charOffset,
      pinToPanel
    });
  }

  document.addEventListener("mousemove", (e) => {
    lastMouse = { x: e.clientX, y: e.clientY };
    clearTimeout(hoverTimer);
    hoverTimer = setTimeout(() => triggerLookup(e.clientX, e.clientY, false), 80);
  }, { passive: true });

  document.addEventListener("click", (e) => {
    if (e.altKey || (popupBox && popupBox.style.display === "block")) {
      triggerLookup(e.clientX, e.clientY, true);
    }
  }, { passive: true });

  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") hidePopup();
  });

  window.chrome.webview.addEventListener("message", (ev) => {
    const msg = ev.data;
    if (!msg || msg.type !== "lookup_result") return;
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

    const left = Math.min(lastMouse.x + 14, window.innerWidth - 356);
    const top = Math.min(lastMouse.y + 18, window.innerHeight - 180);
    box.style.left = Math.max(8, left) + "px";
    box.style.top = Math.max(8, top) + "px";
    box.style.display = "block";
  });
})();
