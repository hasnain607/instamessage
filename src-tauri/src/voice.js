(() => {
  if (!/(^|\.)instagram\.com$/.test(location.hostname)) return;
  if (!globalThis.__imVoiceCore) return;

  const MAX_TEXT = 4000;
  const STYLE_ID = "im-voice-style";
  const pendingRequests = new Map();
  let progressListenerPromise = null;

  function invoke(cmd, args) {
    const tauri = globalThis.__TAURI__;
    if (!tauri || !tauri.core || typeof tauri.core.invoke !== "function") {
      throw new Error("Tauri bridge unavailable");
    }
    return tauri.core.invoke(cmd, args);
  }

  function ensureProgressListener() {
    if (progressListenerPromise) return progressListenerPromise;
    try {
      const tauri = globalThis.__TAURI__;
      if (!tauri || !tauri.event || typeof tauri.event.listen !== "function") {
        return Promise.resolve();
      }
      progressListenerPromise = tauri.event
        .listen("transcription-progress", (event) => {
          const payload = event && event.payload;
          if (!payload) return;
          const entry = pendingRequests.get(payload.request_id);
          if (!entry) return;
          if (payload.stage === "download") {
            entry.setStatus(
              payload.percent == null
                ? "Downloading model…"
                : "Downloading model… " + payload.percent + "%"
            );
          } else if (payload.stage === "load") {
            entry.setStatus("Loading model…");
          } else if (payload.stage === "transcribe") {
            entry.setStatus("Transcribing…");
          }
        })
        .catch(() => {
          progressListenerPromise = null;
        });
      return progressListenerPromise;
    } catch (_err) {
      return Promise.resolve();
    }
  }

  function newRequestId() {
    if (globalThis.crypto && typeof globalThis.crypto.randomUUID === "function") {
      return globalThis.crypto.randomUUID();
    }
    return String(Date.now()) + "-" + Math.random().toString(36).slice(2);
  }

  async function readAudioAsPcm(audio) {
    const src = audio.currentSrc || audio.src;
    if (!src) throw new Error("Audio source not found.");
    let buffer;
    try {
      const response = await fetch(src);
      if (!response.ok) throw new Error("HTTP " + response.status);
      buffer = await response.arrayBuffer();
    } catch (_err) {
      throw new Error("Could not read this voice note's audio.");
    }

    const AudioCtor = window.AudioContext || window.webkitAudioContext;
    const OfflineCtor = window.OfflineAudioContext || window.webkitOfflineAudioContext;
    if (!AudioCtor || !OfflineCtor) {
      throw new Error("Audio decoding is not available.");
    }

    const context = new AudioCtor();
    let decoded;
    try {
      decoded = await new Promise((resolve, reject) => {
        let settled = false;
        const ok = (value) => {
          if (settled) return;
          settled = true;
          resolve(value);
        };
        const fail = (err) => {
          if (settled) return;
          settled = true;
          reject(err || new Error("Audio decode failed"));
        };
        try {
          const maybe = context.decodeAudioData(buffer, ok, fail);
          if (maybe && typeof maybe.then === "function") maybe.then(ok, fail);
        } catch (err) {
          fail(err);
        }
      });
    } catch (_err) {
      throw new Error("Could not read this voice note's audio.");
    } finally {
      try {
        if (typeof context.close === "function") await context.close();
      } catch (_err) {
        // ignore close failures
      }
    }

    const channels = decoded.numberOfChannels;
    const length = decoded.length;
    if (!length || !channels) {
      throw new Error("Could not read this voice note's audio.");
    }
    const mono = new Float32Array(length);
    for (let c = 0; c < channels; c += 1) {
      const data = decoded.getChannelData(c);
      for (let i = 0; i < length; i += 1) mono[i] += data[i];
    }
    if (channels > 1) {
      for (let i = 0; i < length; i += 1) mono[i] /= channels;
    }

    const frameCount = Math.max(1, Math.ceil(decoded.duration * 16000));
    const offline = new OfflineCtor(1, frameCount, 16000);
    const monoBuffer = offline.createBuffer(1, length, decoded.sampleRate);
    if (typeof monoBuffer.copyToChannel === "function") {
      monoBuffer.copyToChannel(mono, 0);
    } else {
      monoBuffer.getChannelData(0).set(mono);
    }
    const source = offline.createBufferSource();
    source.buffer = monoBuffer;
    source.connect(offline.destination);
    source.start(0);
    const rendered = await offline.startRendering();
    return globalThis.__imVoiceCore.float32ToPcmBase64(rendered.getChannelData(0));
  }

  async function onTranscribe(audio, button, panel, statusEl, textEl) {
    if (textEl.dataset.done === "1") {
      panel.hidden = !panel.hidden;
      return;
    }

    const originalLabel = button.textContent;
    button.disabled = true;
    button.textContent = "…";
    panel.hidden = false;
    statusEl.hidden = false;
    statusEl.textContent = "Reading audio…";
    textEl.hidden = true;

    const requestId = newRequestId();
    pendingRequests.set(requestId, {
      setStatus(status) {
        statusEl.textContent = status;
      },
    });

    try {
      await ensureProgressListener();
      const pcmBase64 = await readAudioAsPcm(audio);
      statusEl.textContent = "Transcribing…";
      const result = await invoke("transcribe_audio", { requestId, pcmBase64 });
      const text = result && result.text ? String(result.text) : "";
      if (!text) throw new Error("No speech detected in this voice note.");
      textEl.textContent = text;
      if (result && result.lang) textEl.lang = String(result.lang);
      textEl.dataset.done = "1";
      textEl.hidden = false;
      statusEl.hidden = true;
    } catch (err) {
      statusEl.hidden = false;
      textEl.hidden = true;
      const message = err && err.message ? String(err.message) : String(err);
      statusEl.textContent = message || "Transcription failed.";
    } finally {
      pendingRequests.delete(requestId);
      if (button.isConnected) {
        button.disabled = false;
        button.textContent = originalLabel;
      }
    }
  }

  function scanVoiceNotes() {
    document.querySelectorAll("main audio").forEach((audio) => {
      if (audio.dataset.imAudio === "1") return;
      if (!(audio.currentSrc || audio.src)) return;
      const host =
        audio.closest('[role="row"], [role="listitem"]') || audio.parentElement;
      if (!host) return;
      audio.dataset.imAudio = "1";

      const tools = document.createElement("div");
      tools.className = "im-voice-tools";
      tools.dataset.imUi = "1";

      const button = document.createElement("button");
      button.type = "button";
      button.className = "im-transcribe-btn";
      button.textContent = "Transcribe";

      const panel = document.createElement("div");
      panel.className = "im-transcript-panel";
      panel.dataset.imUi = "1";
      panel.hidden = true;

      const statusEl = document.createElement("div");
      statusEl.className = "im-transcript-status";

      const textEl = document.createElement("div");
      textEl.className = "im-transcript-text";
      textEl.dir = "auto";
      textEl.hidden = true;

      panel.appendChild(statusEl);
      panel.appendChild(textEl);
      button.addEventListener("click", () => {
        onTranscribe(audio, button, panel, statusEl, textEl);
      });

      tools.appendChild(button);
      tools.appendChild(panel);
      host.appendChild(tools);
    });
  }

  function injectStyles() {
    if (document.getElementById(STYLE_ID)) return;
    const style = document.createElement("style");
    style.id = STYLE_ID;
    style.textContent = [
      ".im-voice-tools{display:block;margin-top:4px;font:12px system-ui,sans-serif;color:inherit}",
      ".im-voice-tools [hidden]{display:none!important}",
      ".im-transcribe-btn{font:inherit;color:inherit;background:transparent;border:1px solid rgba(128,128,128,.5);border-radius:999px;padding:2px 10px;cursor:pointer}",
      ".im-transcribe-btn:disabled{opacity:.6;cursor:default}",
      ".im-transcript-panel{margin-top:4px;padding:6px 8px;border-radius:8px;background:rgba(128,128,128,.12);max-width:100%;white-space:pre-wrap;word-break:break-word}",
      ".im-transcript-status{opacity:.75}",
      ".im-transcript-text{white-space:pre-wrap;word-break:break-word}",
    ].join("\n");
    (document.head || document.documentElement).appendChild(style);
  }

  function scan() {
    scanVoiceNotes();
  }

  let scanQueued = false;
  function queueScan() {
    if (scanQueued) return;
    scanQueued = true;
    requestAnimationFrame(() => {
      scanQueued = false;
      scan();
    });
  }

  function start() {
    injectStyles();
    try {
      ensureProgressListener();
    } catch (_err) {
      // progress events are optional
    }
    new MutationObserver(queueScan).observe(document.documentElement, {
      childList: true,
      subtree: true,
    });
    scan();
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", start);
  } else {
    start();
  }
})();
