(() => {
  if (globalThis.__imVoiceCore) return;

  const URDU_RE = /[\u0600-\u06FF\u0750-\u077F\u08A0-\u08FF\uFB50-\uFDFF\uFE70-\uFEFF]/;
  const HINDI_RE = /[\u0900-\u097F]/;

  function detectLanguage(text) {
    const value = String(text || "");
    if (URDU_RE.test(value)) return "ur";
    if (HINDI_RE.test(value)) return "hi";
    return "en";
  }

  function float32ToPcmBase64(samples) {
    const length = samples.length;
    const bytes = new Uint8Array(length * 2);
    const view = new DataView(bytes.buffer);
    for (let i = 0; i < length; i += 1) {
      let sample = Number(samples[i]);
      if (!Number.isFinite(sample)) sample = 0;
      sample = Math.max(-1, Math.min(1, sample));
      const value = Math.round(sample < 0 ? sample * 32768 : sample * 32767);
      view.setInt16(i * 2, value, true);
    }
    const parts = [];
    const chunk = 0x8000;
    for (let offset = 0; offset < bytes.length; offset += chunk) {
      const end = Math.min(offset + chunk, bytes.length);
      let part = "";
      for (let i = offset; i < end; i += 1) part += String.fromCharCode(bytes[i]);
      parts.push(part);
    }
    return btoa(parts.join(""));
  }

  globalThis.__imVoiceCore = { detectLanguage, float32ToPcmBase64 };
})();
