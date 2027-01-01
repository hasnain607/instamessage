(() => {
  if (globalThis.__imUnreadCore) return;

  function shouldScanPath(pathname) {
    return (
      typeof pathname === "string" && /^\/direct\/(inbox|t\/)/.test(pathname)
    );
  }

  function elementText(el) {
    return el && typeof el.textContent === "string"
      ? el.textContent.trim()
      : "";
  }

  function rowHasUnreadMarker(row) {
    if (!row || typeof row.querySelectorAll !== "function") return false;
    const nodes = row.querySelectorAll("div, span");
    if (!nodes) return false;
    for (const el of nodes) {
      if (!el) continue;
      const children = el.children;
      const hasElementChildren =
        children && typeof children.length === "number" && children.length > 0;
      if (!hasElementChildren && elementText(el) === "Unread") return true;
    }
    return false;
  }

  function countUnreadRows(rows) {
    let count = 0;
    if (!rows) return 0;
    for (const row of rows) {
      if (!row || typeof row.querySelector !== "function") continue;
      if (!row.querySelector("img")) continue;
      if (rowHasUnreadMarker(row)) count += 1;
    }
    return count;
  }

  globalThis.__imUnreadCore = {
    shouldScanPath,
    rowHasUnreadMarker,
    countUnreadRows,
  };
})();
