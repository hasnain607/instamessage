(() => {
  if (!/(^|\.)instagram\.com$/.test(location.hostname)) return;
  if (!globalThis.__imVoiceCore) return;

  const MAX_TEXT = 4000;
  const STYLE_ID = "im-voice-style";
  const SVG_NS = "http://www.w3.org/2000/svg";
  const pendingRequests = new Map();
  let progressListenerPromise = null;
  let active = null;
  let speakSeq = 0;

  const WAVEFORM_SELECTOR = 'svg[aria-label="Waveform for audio message"]';
  const VOICE_PLAY_SELECTOR =
    'div[role="button"][aria-label="Play"], div[role="button"][aria-label="Pause"]';
  const voiceUrls = new WeakMap();
  let pendingVoiceHost = null;
  let activeCapture = null;

  function isPlayButton(target) {
    if (!target || target.nodeType !== 1) return null;
    const button = target.closest(VOICE_PLAY_SELECTOR);
    if (!button || !button.closest("main")) return null;
    return button;
  }

  function findVoiceHostForPlay(playButton) {
    let row = playButton.parentElement;
    while (
      row &&
      row !== document.body &&
      row !== document.documentElement &&
      !row.querySelector(WAVEFORM_SELECTOR)
    ) {
      row = row.parentElement;
    }
    if (!row || row === document.body || row === document.documentElement) return null;
    return row.parentElement || row;
  }

  function findVoiceHostForWaveform(waveform) {
    let row = waveform.parentElement;
    while (
      row &&
      row !== document.body &&
      row !== document.documentElement &&
      !row.querySelector(VOICE_PLAY_SELECTOR)
    ) {
      row = row.parentElement;
    }
    if (!row || row === document.body || row === document.documentElement) return null;
    return row.parentElement || row;
  }

  function onDocumentClickCapture(event) {
    const playButton = isPlayButton(event.target);
    if (!playButton) return;
    const host = findVoiceHostForPlay(playButton);
    if (host) pendingVoiceHost = { host, at: Date.now() };
  }

  function installMediaHook() {
    const proto = window.HTMLMediaElement && window.HTMLMediaElement.prototype;
    if (!proto || typeof proto.play !== "function" || proto.play.__imVoiceHooked) return;
    const originalPlay = proto.play;
    function hookedPlay() {
      let src = "";
      try {
        src = this.currentSrc || this.src || "";
      } catch (_err) {
        src = "";
      }
      try {
        if (src && /^https?:\/\//i.test(src)) {
          if (activeCapture && !activeCapture.settled) {
            const capture = activeCapture;
            pendingVoiceHost = null;
            capture.complete(src);
            const element = this;
            const wasMuted = element.muted;
            element.muted = true;
            const result = originalPlay.apply(this, arguments);
            setTimeout(() => {
              try {
                element.pause();
              } catch (_err) {
                // ignore pause failures
              }
              try {
                element.muted = wasMuted;
              } catch (_err) {
                // ignore mute restore failures
              }
            }, 80);
            return result;
          }
          if (pendingVoiceHost && Date.now() - pendingVoiceHost.at < 1500) {
            voiceUrls.set(pendingVoiceHost.host, src);
            pendingVoiceHost = null;
          }
        }
      } catch (_err) {
        // ignore capture failures and let playback continue normally
      }
      return originalPlay.apply(this, arguments);
    }
    hookedPlay.__imVoiceHooked = true;
    try {
      proto.play = hookedPlay;
    } catch (_err) {
      // ignore hook failures
    }
  }

  function captureVoiceUrl(host) {
    const cached = voiceUrls.get(host);
    if (cached) return Promise.resolve(cached);
    return new Promise((resolve, reject) => {
      const playButton = host.querySelector(
        'div[role="button"][aria-label="Play"]'
      );
      if (!playButton) {
        reject(new Error("Could not read this voice note's audio."));
        return;
      }
      const timer = setTimeout(() => {
        if (activeCapture === capture) activeCapture = null;
        if (!capture.settled) {
          capture.settled = true;
          reject(new Error("Could not read this voice note's audio."));
        }
      }, 2500);
      const capture = {
        host,
        settled: false,
        complete(url) {
          if (capture.settled) return;
          capture.settled = true;
          clearTimeout(timer);
          if (activeCapture === capture) activeCapture = null;
          voiceUrls.set(host, url);
          resolve(url);
        },
      };
      activeCapture = capture;
      pendingVoiceHost = { host, at: Date.now() };
      try {
        playButton.click();
      } catch (_err) {
        clearTimeout(timer);
        if (activeCapture === capture) activeCapture = null;
        capture.settled = true;
        reject(new Error("Could not read this voice note's audio."));
      }
    });
  }

  installMediaHook();
  document.addEventListener("click", onDocumentClickCapture, true);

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

  async function readAudioAsPcm(audioOrUrl) {
    const src =
      typeof audioOrUrl === "string"
        ? audioOrUrl
        : audioOrUrl && (audioOrUrl.currentSrc || audioOrUrl.src);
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

  async function onTranscribe(getAudioUrl, button, panel, statusEl, textEl) {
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
      const audioUrl = await getAudioUrl();
      const pcmBase64 = await readAudioAsPcm(audioUrl);
      statusEl.textContent = "Transcribing…";
      const result = await invoke("transcribe_audio", { requestId, pcmBase64 });
      const text = result && result.text ? String(result.text) : "";
      if (!text) throw new Error("No speech detected in this voice note.");
      textEl.textContent = text;
      if (result && result.lang) textEl.lang = String(result.lang);
      textEl.dataset.done = "1";
      textEl.hidden = false;
      statusEl.hidden = true;
      if (!panel.querySelector(".im-speak-btn")) {
        panel.appendChild(
          makeSpeakButton(() => textEl.textContent || "", "im-speak-btn")
        );
      }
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

  function hasVoiceTools(host) {
    return Array.from(host.children).some(
      (child) =>
        child.nodeType === 1 &&
        child.classList &&
        child.classList.contains("im-voice-tools")
    );
  }

  function addVoiceTools(host, getAudioUrl) {
    if (!host || hasVoiceTools(host)) return;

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
      onTranscribe(getAudioUrl, button, panel, statusEl, textEl);
    });

    tools.appendChild(button);
    tools.appendChild(panel);
    host.appendChild(tools);
  }

  function scanVoiceNotes() {
    document.querySelectorAll("main audio").forEach((audio) => {
      if (audio.dataset.imAudio === "1") return;
      if (!(audio.currentSrc || audio.src)) return;
      const host =
        audio.closest('[role="row"], [role="listitem"]') || audio.parentElement;
      if (!host) return;
      audio.dataset.imAudio = "1";
      addVoiceTools(host, () => audio.currentSrc || audio.src);
    });

    document.querySelectorAll("main " + WAVEFORM_SELECTOR).forEach((waveform) => {
      if (waveform.closest("[data-im-ui]")) return;
      const host = findVoiceHostForWaveform(waveform);
      if (!host) return;
      addVoiceTools(host, () => captureVoiceUrl(host));
    });
  }

  function waitForVoices(synth, timeoutMs = 700) {
    return new Promise((resolve) => {
      let done = false;
      const finish = (voices) => {
        if (done) return;
        done = true;
        try {
          synth.removeEventListener("voiceschanged", onChanged);
        } catch (_err) {
          // ignore listener cleanup failures
        }
        resolve(voices || []);
      };
      const onChanged = () => {
        let voices = [];
        try {
          voices = synth.getVoices() || [];
        } catch (_err) {
          voices = [];
        }
        finish(voices);
      };
      let voices = [];
      try {
        voices = synth.getVoices() || [];
      } catch (_err) {
        voices = [];
      }
      if (voices.length > 0) {
        finish(voices);
        return;
      }
      try {
        synth.addEventListener("voiceschanged", onChanged, { once: true });
      } catch (_err) {
        // ignore listener failures
      }
      setTimeout(() => {
        let latest = [];
        try {
          latest = synth.getVoices() || [];
        } catch (_err) {
          latest = [];
        }
        finish(latest);
      }, timeoutMs);
    });
  }

  function clearSpeakingButton(button) {
    if (!button) return;
    button.classList.remove("im-speaking");
    button.setAttribute("aria-pressed", "false");
  }

  function stopActive() {
    speakSeq += 1;
    if (!active) return;
    const current = active;
    active = null;
    if (current.mode === "web") {
      try {
        if (window.speechSynthesis) window.speechSynthesis.cancel();
      } catch (_err) {
        // ignore cancel failures
      }
    } else if (current.mode === "native") {
      try {
        const pending = invoke("tts_stop");
        if (pending && typeof pending.catch === "function") {
          pending.catch(() => {});
        }
      } catch (_err) {
        // ignore stop failures
      }
    }
    clearSpeakingButton(current.button);
  }

  async function speakText(rawText, button) {
    const text = String(rawText || "").trim();
    if (!text) return;
    if (active && active.button === button) {
      stopActive();
      return;
    }
    stopActive();

    const token = ++speakSeq;
    const state = { button, mode: "web", token };
    active = state;
    button.title = "Read aloud";
    button.setAttribute("aria-label", "Read aloud");
    button.classList.add("im-speaking");
    button.setAttribute("aria-pressed", "true");

    const synth = window.speechSynthesis;
    const Utterance = window.SpeechSynthesisUtterance;
    if (synth && typeof Utterance === "function") {
      try {
        const voices = await waitForVoices(synth);
        if (token !== speakSeq || active !== state) return;
        if (voices && voices.length > 0) {
          const lang = globalThis.__imVoiceCore.detectLanguage(text);
          const langTag = lang === "ur" ? "ur-PK" : lang === "hi" ? "hi-IN" : "en-US";
          const matches = voices.filter((voice) =>
            String(voice.lang || "")
              .toLowerCase()
              .replace("_", "-")
              .startsWith(lang)
          );
          const voice =
            matches.find((candidate) => candidate.default) ||
            matches.find((candidate) => candidate.localService) ||
            matches[0] ||
            null;

          const utterance = new Utterance(text);
          utterance.lang = langTag;
          if (voice) utterance.voice = voice;
          const finish = () => {
            if (token === speakSeq) stopActive();
          };
          utterance.onend = finish;
          utterance.onerror = finish;
          try {
            synth.cancel();
          } catch (_err) {
            // ignore cancel failures
          }
          synth.speak(utterance);
          return;
        }
      } catch (_err) {
        if (token !== speakSeq || active !== state) return;
      }
    }

    if (token !== speakSeq || active !== state) return;
    state.mode = "native";
    try {
      await invoke("tts_speak", { text });
      if (token === speakSeq) stopActive();
    } catch (err) {
      if (token === speakSeq) stopActive();
      const message = err && err.message ? String(err.message) : String(err);
      button.title = "Read aloud failed: " + message;
      button.setAttribute("aria-label", button.title);
    }
  }

  function createSpeakerIcon() {
    const svg = document.createElementNS(SVG_NS, "svg");
    svg.setAttribute("viewBox", "0 0 24 24");
    svg.setAttribute("aria-hidden", "true");
    svg.setAttribute("focusable", "false");
    const path = document.createElementNS(SVG_NS, "path");
    path.setAttribute("fill", "currentColor");
    path.setAttribute(
      "d",
      "M3 9v6h4l5 5V4L7 9H3zm13.5 3c0-1.77-1.02-3.29-2.5-4.03v8.05c1.48-.73 2.5-2.25 2.5-4.02zM14 3.23v2.06c2.89.86 5 3.54 5 6.71s-2.11 5.85-5 6.71v2.06c4.01-.91 7-4.49 7-8.77s-2.99-7.86-7-8.77z"
    );
    svg.appendChild(path);
    return svg;
  }

  function makeSpeakButton(getText, extraClass) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "im-tts-btn" + (extraClass ? " " + extraClass : "");
    button.dataset.imUi = "1";
    button.setAttribute("aria-label", "Read aloud");
    button.setAttribute("title", "Read aloud");
    button.setAttribute("aria-pressed", "false");
    button.appendChild(createSpeakerIcon());
    button.addEventListener("click", (event) => {
      event.preventDefault();
      event.stopPropagation();
      speakText(getText(), button);
    });
    return button;
  }

  function scanMessages() {
    document.querySelectorAll("main div[dir='auto']").forEach((el) => {
      if (el.dataset.imTts === "1") return;
      if (el.closest("[data-im-ui]")) return;
      if (el.closest("button, a, form, input, textarea")) return;
      if (el.querySelector("div[dir='auto']")) return;
      const text = (el.innerText || el.textContent || "").trim();
      if (!text || text.length > MAX_TEXT) return;
      if (/^\d{1,2}:\d{2}(\s?[AP]M)?$/i.test(text)) return;
      el.dataset.imTts = "1";
      el.classList.add("im-tts-host");
      const button = makeSpeakButton(() =>
        (el.innerText || el.textContent || "").trim()
      );
      el.appendChild(button);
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
      ".im-tts-host{position:relative}",
      ".im-tts-btn{position:absolute;right:4px;inset-inline-end:4px;top:4px;width:22px;height:22px;border:0;border-radius:50%;background:rgba(0,0,0,.45);color:#fff;opacity:0;cursor:pointer;z-index:2;padding:3px}",
      ".im-tts-host:hover .im-tts-btn,.im-tts-btn:focus-visible{opacity:1}",
      ".im-tts-btn svg{width:100%;height:100%;display:block}",
      ".im-tts-btn.im-speaking{opacity:1;background:#2563eb}",
      ".im-speak-btn{position:static;inset-inline-end:auto;width:22px;height:22px;margin-left:6px;padding:3px;opacity:1;background:rgba(128,128,128,.25);color:inherit;vertical-align:middle}",
      ".im-speak-btn.im-speaking{background:#2563eb;color:#fff}",
    ].join("\n");
    (document.head || document.documentElement).appendChild(style);
  }

  function scan() {
    scanVoiceNotes();
    scanMessages();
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
