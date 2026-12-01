(() => {
  if (window.__geminiDeskBridge) return;

  const SELECTORS = __SELECTORS_JSON__;

  function queryFirst(list, root = document) {
    if (!Array.isArray(list)) return null;
    for (const sel of list) {
      try {
        const el = root.querySelector(sel);
        if (el) return el;
      } catch (_) {}
    }
    return null;
  }

  function queryAll(list, root = document) {
    const out = [];
    if (!Array.isArray(list)) return out;
    for (const sel of list) {
      try {
        const found = root.querySelectorAll(sel);
        if (found.length > 0) {
          found.forEach((el) => out.push(el));
          break;
        }
      } catch (_) {}
    }
    return out;
  }

  function emit(eventType, payload) {
    try {
      const inv =
        window.__TAURI__?.core?.invoke ||
        window.__TAURI_INTERNALS__?.invoke;
      if (typeof inv === "function") {
        inv("bridge_emit", {
          eventType,
          payloadJson: JSON.stringify(payload ?? {}),
        }).catch(() => {});
      }
    } catch (_) {}
  }

  let lastResponseText = "";
  let wasStreaming = false;
  let idleCompleteTimer = null;
  let lastConversationsSig = "";
  let lastPermissionSig = "";
  let lastAttentionSig = "";
  let lastModelsSig = "";
  let knownModelItems = [];
  let autoSyncedModels = false;

  function cleanModelLabel(el) {
    if (!el) return "";
    const clone = el.cloneNode(true);
    clone.querySelectorAll("mat-icon, svg, [aria-hidden='true']").forEach((n) => n.remove());
    const lines = (clone.innerText || clone.textContent || "")
      .split("\n")
      .map((s) => s.trim())
      .filter(Boolean);
    if (lines.length === 0) return "";
    return (lines.find((l) => l.toLowerCase() !== "gemini") || lines[0]).slice(0, 64);
  }

  function collectModels(forceEmit) {
    const trigger = queryFirst(SELECTORS.modelSelectorTrigger);
    const active = cleanModelLabel(trigger);
    const menuEls = queryAll(SELECTORS.modelMenuItems);
    if (menuEls.length > 0) {
      const seen = new Set();
      const next = [];
      for (const el of menuEls) {
        const lbl = cleanModelLabel(el);
        if (!lbl || seen.has(lbl)) continue;
        seen.add(lbl);
        next.push(lbl);
      }
      if (next.length > 0) {
        knownModelItems = next;
      }
    }
    const items = knownModelItems.length > 0 ? knownModelItems : active ? [active] : [];
    const sig = `${active}::${items.join("|")}`;
    if (forceEmit || (sig !== "::" && sig !== lastModelsSig)) {
      lastModelsSig = sig;
      emit("models", { active, items });
    }
    return Boolean(trigger);
  }

  function scanDom() {
    const responses = queryAll(SELECTORS.modelResponse);
    const latest = responses.length > 0 ? responses[responses.length - 1] : null;
    const text = latest ? (latest.innerText || latest.textContent || "").trim() : "";
    const streaming = Boolean(queryFirst(SELECTORS.streamingIndicator));

    if (text && text !== lastResponseText) {
      lastResponseText = text;
      emit("turn_delta", { text, streaming });
      if (idleCompleteTimer) {
        clearTimeout(idleCompleteTimer);
        idleCompleteTimer = null;
      }
      if (!streaming && !wasStreaming) {
        const snapshot = lastResponseText;
        idleCompleteTimer = setTimeout(() => {
          idleCompleteTimer = null;
          if (!queryFirst(SELECTORS.streamingIndicator) && lastResponseText === snapshot) {
            emit("turn_complete", { text: lastResponseText });
          }
        }, 200);
      }
    }
    if (wasStreaming && !streaming) {
      if (idleCompleteTimer) {
        clearTimeout(idleCompleteTimer);
        idleCompleteTimer = null;
      }
      emit("turn_complete", { text: lastResponseText });
    }
    wasStreaming = streaming;

    const convEls = queryAll(SELECTORS.conversationItems);
    const convs = [];
    const seen = new Set();
    for (const el of convEls) {
      const href = el.getAttribute("href") || "";
      const title = (el.innerText || el.textContent || "").trim().slice(0, 80);
      if (!title) continue;
      const id = href.split("/app/")[1]?.split("?")[0] || href || title;
      if (seen.has(id)) continue;
      seen.add(id);
      convs.push({ id, title, url: href });
      if (convs.length >= 30) break;
    }
    const convSig = JSON.stringify(convs);
    if (convSig !== lastConversationsSig) {
      lastConversationsSig = convSig;
      emit("conversations", { items: convs });
    }

    const cards = queryAll(SELECTORS.permissionCard);
    for (const card of cards) {
      const buttons = Array.from(card.querySelectorAll("button"));
      const labels = buttons.map((b) => (b.innerText || b.textContent || "").trim());
      const hasAllow = labels.some((l) => /^allow(\s+once)?$/i.test(l) || /^always\s+allow$/i.test(l));
      const hasDeny = labels.some((l) => /^deny$/i.test(l) || /^decline$/i.test(l));
      if (hasAllow && hasDeny) {
        const summary = (card.innerText || card.textContent || "").trim().slice(0, 400);
        const sig = `${summary}::${labels.join("|")}`;
        if (sig !== lastPermissionSig) {
          lastPermissionSig = sig;
          emit("permission_prompt", {
            id: String(Date.now()),
            connector_name: summary.toLowerCase().includes("gemini_desk") || summary.toLowerCase().includes("gemini-desk")
              ? "gemini-desk"
              : "connector",
            summary,
            actions: labels.filter(Boolean),
          });
        }
        break;
      }
    }

    const latestTextLower = (latest?.innerText || latest?.textContent || "").toLowerCase();
    const rawBodyLower = (document.body?.innerText || "").slice(0, 2000).toLowerCase();
    const nonResponseLower = latestTextLower
      ? rawBodyLower.replace(latestTextLower.slice(0, 600), "")
      : rawBodyLower;

    let nextAttention = null;
    if (
      document.querySelector('iframe[src*="recaptcha"], .g-recaptcha') ||
      nonResponseLower.includes("verify you are human")
    ) {
      nextAttention = {
        reason: "captcha_challenge",
        detail: "CAPTCHA verification detected in Gemini Web.",
      };
    } else if (
      nonResponseLower.includes("too many requests") ||
      nonResponseLower.includes("you've reached your") ||
      nonResponseLower.includes("rate limit exceeded")
    ) {
      nextAttention = {
        reason: "rate_limited",
        detail: "Rate limit notice detected in Gemini Web.",
      };
    }

    const hasTrigger = collectModels(false);
    if (hasTrigger && !autoSyncedModels && knownModelItems.length === 0) {
      autoSyncedModels = true;
      setTimeout(() => {
        window.__geminiDeskBridge?.refreshModels();
      }, 900);
    }

    const attSig = nextAttention ? nextAttention.reason : "cleared";
    if (attSig !== lastAttentionSig) {
      lastAttentionSig = attSig;
      if (nextAttention) {
        emit("needs_attention", nextAttention);
      } else {
        emit("needs_attention", { reason: "cleared", detail: "" });
      }
    }
  }

  let timer = null;
  function scheduleScan() {
    if (timer) return;
    timer = setTimeout(() => {
      timer = null;
      scanDom();
    }, 150);
  }

  function startObserver() {
    if (!document.body) {
      window.addEventListener("DOMContentLoaded", startObserver, { once: true });
      return;
    }
    const observer = new MutationObserver(scheduleScan);
    observer.observe(document.body, {
      childList: true,
      subtree: true,
      characterData: true,
    });
    scanDom();
  }

  window.__geminiDeskBridge = {
    sendPrompt(text) {
      const input = queryFirst(SELECTORS.promptInput);
      if (!input) return false;
      input.focus();
      if (input.tagName === "TEXTAREA" || input.tagName === "INPUT") {
        input.value = text;
        input.dispatchEvent(new Event("input", { bubbles: true }));
      } else {
        input.textContent = text;
        input.dispatchEvent(new InputEvent("input", { bubbles: true, data: text }));
      }
      setTimeout(() => {
        const send = queryFirst(SELECTORS.sendButton);
        if (send && !send.disabled) send.click();
      }, 60);
      return true;
    },
    newChat() {
      lastResponseText = "";
      wasStreaming = false;
      lastPermissionSig = "";
      const btn = queryFirst(SELECTORS.newChatButton);
      if (btn) {
        btn.click();
        return true;
      }
      window.location.href = "https://gemini.google.com/app";
      return true;
    },
    selectConversation(idOrUrl) {
      lastResponseText = "";
      wasStreaming = false;
      lastPermissionSig = "";
      const items = queryAll(SELECTORS.conversationItems);
      for (const el of items) {
        const href = el.getAttribute("href") || "";
        if (href.includes(idOrUrl)) {
          el.click();
          return true;
        }
      }
      if (idOrUrl.startsWith("/")) {
        window.location.href = `https://gemini.google.com${idOrUrl}`;
      } else {
        window.location.href = `https://gemini.google.com/app/${idOrUrl}`;
      }
      return true;
    },
    refreshModels() {
      const trigger = queryFirst(SELECTORS.modelSelectorTrigger);
      if (!trigger) {
        collectModels(true);
        return false;
      }
      const existing = queryAll(SELECTORS.modelMenuItems);
      if (existing.length > 0) {
        collectModels(true);
        return true;
      }
      trigger.click();
      setTimeout(() => {
        collectModels(true);
        document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
        document.body?.click();
      }, 160);
      return true;
    },
    selectModel(modelName) {
      const trigger = queryFirst(SELECTORS.modelSelectorTrigger);
      if (!trigger) return false;
      trigger.click();
      setTimeout(() => {
        collectModels(false);
        const items = queryAll(SELECTORS.modelMenuItems);
        const target = items.find((el) =>
          cleanModelLabel(el).toLowerCase().includes(String(modelName).toLowerCase()),
        );
        if (target) {
          target.click();
          setTimeout(() => collectModels(true), 120);
        } else {
          document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
        }
      }, 150);
      return true;
    },
    clickPermissionAction(action) {
      const norm = String(action).toLowerCase();
      const cards = queryAll(SELECTORS.permissionCard);
      const scope = cards.length > 0 ? cards[0] : document;
      const buttons = Array.from(scope.querySelectorAll("button"));
      const match = buttons.find((b) => {
        const txt = (b.innerText || b.textContent || "").trim().toLowerCase();
        if (norm === "always_allow" || norm === "always allow") {
          return txt.includes("always allow");
        }
        if (norm === "allow") {
          return txt === "allow" || txt === "allow once";
        }
        if (norm === "deny") {
          return txt.includes("deny") || txt.includes("decline");
        }
        return txt.includes(norm);
      });
      if (match) {
        match.click();
        lastPermissionSig = "";
        return true;
      }
      return false;
    },
    stopGeneration() {
      const stop = queryFirst(SELECTORS.stopButton);
      if (stop) {
        stop.click();
        return true;
      }
      return false;
    },
  };

  startObserver();
})();
