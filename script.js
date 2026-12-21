// Interactive launcher preview
const cardLegacy = document.getElementById("card-legacy");
const cardPhoenix = document.getElementById("card-phoenix");
const mockStatus = document.getElementById("mock-status");
const mockEqStatus = document.getElementById("mock-eq-status");
const mockLog = document.getElementById("mock-log");
const logCount = document.getElementById("log-count");
const mockLaunch = document.getElementById("mock-launch");
const mockRepatch = document.getElementById("mock-repatch");

let selectedMode = "phoenix";
let entries = 4;

function nowTime() {
  const d = new Date();
  return d.toTimeString().slice(0, 8);
}

function addLog(message) {
  entries += 1;
  const row = document.createElement("div");
  row.className = "log-row";
  row.innerHTML = `<time>${nowTime()}</time><span class="bar"></span><span>${message}</span>`;
  mockLog.appendChild(row);
  mockLog.scrollTop = mockLog.scrollHeight;
  logCount.textContent = `${entries} ENTRIES`;
}

function setMode(mode) {
  selectedMode = mode;
  cardLegacy.classList.toggle("active", mode === "legacy");
  cardPhoenix.classList.toggle("active", mode === "phoenix");
  if (mode === "phoenix") {
    mockStatus.textContent = "Phoenix ready";
    mockEqStatus.textContent = "Installed · start Phoenix to load";
    addLog("Launcher set to Phoenix");
  } else {
    mockStatus.textContent = "Legacy active";
    mockEqStatus.textContent = "Ready · standard Equicord for Legacy";
    addLog("Launcher set to Legacy");
  }
}

cardLegacy?.addEventListener("click", () => setMode("legacy"));
cardPhoenix?.addEventListener("click", () => setMode("phoenix"));

mockLaunch?.addEventListener("click", () => {
  const label = selectedMode === "phoenix" ? "Phoenix" : "Legacy";
  mockStatus.textContent = `${label} running`;
  addLog(`${label} launched`);
  addLog(`${label} started`);
});

mockRepatch?.addEventListener("click", () => {
  const target = selectedMode === "phoenix" ? "Equicord-2" : "Equicord";
  mockEqStatus.textContent = `${target} patched · restart client to load`;
  addLog(`${target} patched successfully`);
});

// Live GitHub Releases API wiring
const REPO = "punisher-303/discord-phoenix-launcher";
const API_URL = `https://api.github.com/repos/${REPO}/releases/latest`;
const FALLBACK_URL = `https://github.com/${REPO}/releases/latest`;

const PLATFORM_META = {
  "windows-x64": {
    label: "Windows",
    icon: `<svg viewBox="0 0 24 24" width="15" height="15" fill="currentColor"><path d="M3 5.5 10.6 4.4v7.1H3V5.5zm8.6-1.3L21 2.8v8.7h-9.4V4.2zM3 12.5h7.6v7.1L3 18.5v-6zm8.6 0H21v8.7l-9.4-1.4v-7.3z"/></svg>`,
  },
  "macos-arm64": {
    label: "macOS ARM64",
    icon: `<svg viewBox="0 0 24 24" width="15" height="15" fill="currentColor"><path d="M16.4 12.8c0-2.1 1.7-3.1 1.8-3.2-1-1.4-2.5-1.6-3-1.6-1.3-.1-2.5.8-3.1.8-.6 0-1.6-.7-2.7-.7-1.4 0-2.6.8-3.3 2-1.4 2.5-.4 6.1 1 8.1.7 1 1.5 2.1 2.5 2.1 1 0 1.4-.6 2.6-.6 1.2 0 1.5.6 2.6.6 1.1 0 1.8-1 2.4-2 .8-1.1 1.1-2.2 1.1-2.3 0 0-1.9-.8-1.9-3.2zM14.3 6.5c.6-.7 1-1.7.9-2.7-.9 0-1.9.6-2.5 1.3-.5.6-1 1.6-.9 2.6 1 .1 1.9-.5 2.5-1.2z"/></svg>`,
  },
  "macos-x64": {
    label: "macOS Intel",
    icon: `<svg viewBox="0 0 24 24" width="15" height="15" fill="currentColor"><path d="M16.4 12.8c0-2.1 1.7-3.1 1.8-3.2-1-1.4-2.5-1.6-3-1.6-1.3-.1-2.5.8-3.1.8-.6 0-1.6-.7-2.7-.7-1.4 0-2.6.8-3.3 2-1.4 2.5-.4 6.1 1 8.1.7 1 1.5 2.1 2.5 2.1 1 0 1.4-.6 2.6-.6 1.2 0 1.5.6 2.6.6 1.1 0 1.8-1 2.4-2 .8-1.1 1.1-2.2 1.1-2.3 0 0-1.9-.8-1.9-3.2zM14.3 6.5c.6-.7 1-1.7.9-2.7-.9 0-1.9.6-2.5 1.3-.5.6-1 1.6-.9 2.6 1 .1 1.9-.5 2.5-1.2z"/></svg>`,
  },
  "linux-x64": {
    label: "Linux",
    icon: `<svg viewBox="0 0 24 24" width="15" height="15" fill="currentColor"><path d="M12 2c-2.2 0-3.5 1.7-3.5 4.2 0 1.2-.2 2.2-.8 3.2-.8 1.3-1.7 2.8-1.7 4.7 0 2.3 1 4 2.2 5-.4.3-.8.6-.8 1.1 0 .6.6 1 1.4 1h6.4c.8 0 1.4-.4 1.4-1 0-.5-.4-.8-.8-1.1 1.2-1 2.2-2.7 2.2-5 0-1.9-.9-3.4-1.7-4.7-.6-1-.8-2-.8-3.2C15.5 3.7 14.2 2 12 2zm-1.4 5a.8.8 0 1 1 0 1.6.8.8 0 0 1 0-1.6zm2.8 0a.8.8 0 1 1 0 1.6.8.8 0 0 1 0-1.6zM12 9.4c.9 0 1.6.4 1.6.9 0 .4-.7.9-1.6.9s-1.6-.5-1.6-.9c0-.5.7-.9 1.6-.9zm0 3c1.8 0 3.2 1.8 3.2 4s-1.4 3.4-3.2 3.4-3.2-1.2-3.2-3.4 1.4-4 3.2-4z"/></svg>`,
  },
};

const platformSelect = document.getElementById("platform-select");
const selectedPlatformIcon = document.getElementById("selected-platform-icon");
const osButtons = document.querySelectorAll(".os-btn");
const primaryDownload = document.getElementById("primary-download");

let latestTag = "v1.0.3";
const assetUrls = {};

function applyPlatform(platformKey) {
  const meta = PLATFORM_META[platformKey] || PLATFORM_META["windows-x64"];
  if (platformSelect) platformSelect.value = platformKey;
  if (selectedPlatformIcon) selectedPlatformIcon.innerHTML = meta.icon;

  osButtons.forEach((btn) => {
    const key = btn.dataset.platform;
    const isMatch = key === platformKey || (key === "macos-arm64" && platformKey === "macos-x64");
    btn.classList.toggle("active", isMatch);
  });

  if (primaryDownload) {
    primaryDownload.href = assetUrls[platformKey] || FALLBACK_URL;
    primaryDownload.innerHTML = `<span class="play-tri">▶</span> DOWNLOAD ${latestTag} · ${meta.label}`;
  }
}

platformSelect?.addEventListener("change", (e) => applyPlatform(e.target.value));
osButtons.forEach((btn) => {
  btn.addEventListener("click", () => applyPlatform(btn.dataset.platform));
});

// Detect visitor OS as default selection
const ua = navigator.userAgent.toLowerCase();
let defaultPlatform = "windows-x64";
if (ua.includes("mac")) defaultPlatform = "macos-arm64";
else if (ua.includes("linux")) defaultPlatform = "linux-x64";
applyPlatform(defaultPlatform);

function matchAsset(assets, patterns) {
  return assets.find((a) => {
    const name = a.name.toLowerCase();
    return patterns.some((p) => name.includes(p));
  });
}

async function hydrateReleases() {
  try {
    const res = await fetch(API_URL, { headers: { Accept: "application/vnd.github+json" } });
    if (!res.ok) return;
    const data = await res.json();
    latestTag = data.tag_name || latestTag;
    const assets = Array.isArray(data.assets) ? data.assets : [];

    const pill = document.getElementById("release-pill");
    if (pill) pill.textContent = `${latestTag} · Latest Release`;

    const summary = document.getElementById("release-summary");
    if (summary) {
      summary.textContent = `Latest release ${latestTag} fetched directly from GitHub Releases. Make sure Discord desktop is installed first.`;
    }

    const mapping = [
      { id: "dl-win", key: "windows-x64", keys: ["windows-x64"] },
      { id: "dl-mac-arm", key: "macos-arm64", keys: ["macos-arm64"] },
      { id: "dl-mac-x64", key: "macos-x64", keys: ["macos-x64"] },
      { id: "dl-linux", key: "linux-x64", keys: ["linux-x64"] },
      { id: "dl-sums", key: null, keys: ["sha256sums"] },
    ];

    for (const item of mapping) {
      const asset = matchAsset(assets, item.keys);
      const el = document.getElementById(item.id);
      if (asset) {
        if (item.key) assetUrls[item.key] = asset.browser_download_url;
        if (el) {
          el.href = asset.browser_download_url;
          const fileEl = el.querySelector(".dl-file");
          if (fileEl) fileEl.textContent = asset.name;
        }
      }
    }

    applyPlatform(platformSelect ? platformSelect.value : defaultPlatform);
  } catch {
    // Graceful fallback to /releases/latest already set in HTML
  }
}

hydrateReleases();

// Magnetic blurred color light following mouse movement
const cursorGlow = document.getElementById("cursor-glow");
if (cursorGlow && window.matchMedia("(pointer: fine)").matches) {
  let targetX = window.innerWidth / 2;
  let targetY = window.innerHeight / 2;
  let currentX = targetX;
  let currentY = targetY;
  let animating = false;

  function renderGlow() {
    const dx = targetX - currentX;
    const dy = targetY - currentY;
    currentX += dx * 0.11;
    currentY += dy * 0.11;
    cursorGlow.style.transform = `translate3d(${currentX - 260}px, ${currentY - 260}px, 0)`;

    if (Math.abs(dx) > 0.4 || Math.abs(dy) > 0.4) {
      requestAnimationFrame(renderGlow);
    } else {
      animating = false;
    }
  }

  window.addEventListener("mousemove", (e) => {
    targetX = e.clientX;
    targetY = e.clientY;
    cursorGlow.classList.add("visible");
    if (!animating) {
      animating = true;
      requestAnimationFrame(renderGlow);
    }
  });

  document.addEventListener("mouseleave", () => {
    cursorGlow.classList.remove("visible");
  });
}
