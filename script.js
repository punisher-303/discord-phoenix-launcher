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
    const tag = data.tag_name || "v1.0.3";
    const assets = Array.isArray(data.assets) ? data.assets : [];

    const pill = document.getElementById("release-pill");
    if (pill) pill.textContent = `${tag} · Latest Release`;

    const summary = document.getElementById("release-summary");
    if (summary) {
      summary.textContent = `Latest release ${tag} fetched directly from GitHub Releases. Make sure Discord desktop is installed first.`;
    }

    const mapping = [
      { id: "dl-win", keys: ["windows-x64"] },
      { id: "dl-mac-arm", keys: ["macos-arm64"] },
      { id: "dl-mac-x64", keys: ["macos-x64"] },
      { id: "dl-linux", keys: ["linux-x64"] },
      { id: "dl-sums", keys: ["sha256sums"] },
    ];

    for (const item of mapping) {
      const asset = matchAsset(assets, item.keys);
      const el = document.getElementById(item.id);
      if (asset && el) {
        el.href = asset.browser_download_url;
        const fileEl = el.querySelector(".dl-file");
        if (fileEl) fileEl.textContent = asset.name;
      }
    }

    // Point primary hero button to Windows build on Windows OS
    const primary = document.getElementById("primary-download");
    const ua = navigator.userAgent.toLowerCase();
    if (primary) {
      let target = null;
      if (ua.includes("win")) target = matchAsset(assets, ["windows-x64"]);
      else if (ua.includes("mac")) target = matchAsset(assets, ["macos-arm64", "macos-x64"]);
      else if (ua.includes("linux")) target = matchAsset(assets, ["linux-x64"]);
      if (target) {
        primary.href = target.browser_download_url;
        primary.innerHTML = `<span class="play-tri">▶</span> DOWNLOAD ${tag}`;
      }
    }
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
