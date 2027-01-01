(() => {
  if (!/(^|\.)instagram\.com$/.test(location.hostname)) return;
  const core = globalThis.__imUnreadCore;
  if (!core) return;

  let lastCount = -1;
  let queued = false;

  function invoke(cmd, args) {
    const tauri = globalThis.__TAURI__;
    if (!tauri || !tauri.core || typeof tauri.core.invoke !== "function") {
      throw new Error("Tauri bridge unavailable");
    }
    return tauri.core.invoke(cmd, args);
  }

  function computeCount() {
    if (!core.shouldScanPath(location.pathname)) return null;
    const rows = document.querySelectorAll('main div[role="button"]');
    return core.countUnreadRows(rows);
  }

  function report() {
    const count = computeCount();
    if (count === null || count === lastCount) return;
    lastCount = count;
    Promise.resolve()
      .then(() => invoke("set_unread_count", { count }))
      .catch(() => {
        if (lastCount === count) lastCount = -1;
      });
  }

  function queueReport() {
    if (queued) return;
    queued = true;
    requestAnimationFrame(() => {
      queued = false;
      report();
    });
  }

  function start() {
    new MutationObserver(queueReport).observe(document.documentElement, {
      childList: true,
      subtree: true,
      characterData: true,
    });
    queueReport();
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", start);
  } else {
    start();
  }
})();
