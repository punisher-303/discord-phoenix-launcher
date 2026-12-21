const REPO = "punisher-303/discord-phoenix-launcher";
const RELEASE_API = `https://api.github.com/repos/${REPO}/releases/latest`;

// Interactive launcher preview
const cardLegacy = document.getElementById("card-legacy");
const cardPhoenix = document.getElementById("card-phoenix");
const statusText = document.getElementById("mock-status");
const eqStatus = document.getElementById("mock-eq-status");
const logList = document.getElementById("mock-log");
const logCount = document.getElementById("log-count");
const launchBtn = document.getElementById("mock-launch");
const repatchBtn = document.getElementById("mock-repatch");

let mode = "phoenix";
let entryCount = 4;

function appendLog(text) {
  if (!logList || !logCount) return;
  entryCount += 1;
  const row = document.createElement("div");
  row.className = "log-row";

  const time = document.createElement("time");
  time.textContent = new Date().toTimeString().slice(0, 8);

  const bar = document.createElement("span");
  bar.className = "bar";

  const msg = document.createElement("span");
  msg.textContent = text;

  row.append(time, bar, msg);
  logList.appendChild(row);
  logList.scrollTop = logList.scrollHeight;
  logCount.textContent = `${entryCount} ENTRIES`;
}

function switchMode(next) {
  mode = next;
  cardLegacy?.classList.toggle("active", next === "legacy");
  cardPhoenix?.classList.toggle("active", next === "phoenix");

  if (next === "phoenix") {
    if (statusText) statusText.textContent = "Phoenix ready";
    if (eqStatus) eqStatus.textContent = "Installed · start Phoenix to load";
    appendLog("Launcher set to Phoenix");
  } else {
    if (statusText) statusText.textContent = "Legacy active";
    if (eqStatus) eqStatus.textContent = "Ready · standard Equicord for Legacy";
    appendLog("Launcher set to Legacy");
  }
}

cardLegacy?.addEventListener("click", () => switchMode("legacy"));
cardPhoenix?.addEventListener("click", () => switchMode("phoenix"));

launchBtn?.addEventListener("click", () => {
  const name = mode === "phoenix" ? "Phoenix" : "Legacy";
  if (statusText) statusText.textContent = `${name} running`;
  appendLog(`${name} launched`);
  appendLog(`${name} started`);
});

repatchBtn?.addEventListener("click", () => {
  const target = mode === "phoenix" ? "Equicord-2" : "Equicord";
  if (eqStatus) eqStatus.textContent = `${target} patched · restart client to load`;
  appendLog(`${target} patched successfully`);
});

// Download dropdown
const dropdown = document.getElementById("download-dropdown");
const dropdownBtn = document.getElementById("primary-download-btn");
const dropdownLabel = document.getElementById("primary-download-label");
const dropdownVer = document.getElementById("dd-version");

function toggleDropdown(open) {
  if (!dropdown || !dropdownBtn) return;
  dropdown.classList.toggle("open", open);
  dropdownBtn.setAttribute("aria-expanded", String(open));
}

dropdownBtn?.addEventListener("click", (e) => {
  e.stopPropagation();
  toggleDropdown(!dropdown.classList.contains("open"));
});

document.addEventListener("click", (e) => {
  if (dropdown && !dropdown.contains(e.target)) {
    toggleDropdown(false);
  }
});

document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") toggleDropdown(false);
});

// Latest GitHub release links
async function loadLatestRelease() {
  try {
    const res = await fetch(RELEASE_API, {
      headers: { Accept: "application/vnd.github+json" },
    });
    if (!res.ok) return;

    const release = await res.json();
    const tag = release.tag_name || "v1.0.3";
    const assets = Array.isArray(release.assets) ? release.assets : [];

    const pill = document.getElementById("release-pill");
    const summary = document.getElementById("release-summary");
    if (pill) pill.textContent = `${tag} · Latest Release`;
    if (dropdownLabel) dropdownLabel.textContent = `DOWNLOAD ${tag}`;
    if (dropdownVer) dropdownVer.textContent = tag;
    if (summary) {
      summary.textContent = `Latest release ${tag} from GitHub Releases. Make sure Discord desktop is installed first.`;
    }

    const targets = [
      { ids: ["dl-win", "dd-win"], match: "windows-x64" },
      { ids: ["dl-mac-arm", "dd-mac-arm"], match: "macos-arm64" },
      { ids: ["dl-mac-x64", "dd-mac-x64"], match: "macos-x64" },
      { ids: ["dl-linux", "dd-linux"], match: "linux-x64" },
      { ids: ["dl-sums"], match: "sha256sums" },
    ];

    for (const target of targets) {
      const asset = assets.find((a) => a.name.toLowerCase().includes(target.match));
      if (!asset) continue;

      for (const id of target.ids) {
        const el = document.getElementById(id);
        if (!el) continue;
        el.href = asset.browser_download_url;
        const fileEl = el.querySelector(".dl-file, .dd-file");
        if (fileEl) fileEl.textContent = asset.name;
      }
    }
  } catch {
    // Fallback links in index.html still point to /releases/latest
  }
}

loadLatestRelease();

// Live GitHub stars and forks count
async function loadRepoStats() {
  try {
    const res = await fetch(`https://api.github.com/repos/${REPO}`, {
      headers: { Accept: "application/vnd.github+json" },
    });
    if (!res.ok) return;

    const repo = await res.json();
    const stars = document.getElementById("gh-stars");
    const forks = document.getElementById("gh-forks");
    if (stars && typeof repo.stargazers_count === "number") {
      stars.textContent = repo.stargazers_count.toLocaleString();
    }
    if (forks && typeof repo.forks_count === "number") {
      forks.textContent = repo.forks_count.toLocaleString();
    }
  } catch {
    // Keep placeholder dashes if the API is unreachable
  }
}

loadRepoStats();

// Live GitHub contributors
const ROLE_MAP = {
  "punisher-303": { display: "GHOST", role: "Developer" },
};

async function loadContributors() {
  const grid = document.getElementById("contrib-grid");
  if (!grid) return;

  try {
    const res = await fetch(`https://api.github.com/repos/${REPO}/contributors?per_page=12`, {
      headers: { Accept: "application/vnd.github+json" },
    });
    if (!res.ok) return;

    const users = await res.json();
    if (!Array.isArray(users) || users.length === 0) return;

    grid.textContent = "";
    for (const user of users) {
      if (!user || !user.login) continue;
      const login = user.login;
      const meta = ROLE_MAP[login.toLowerCase()] || { display: login, role: "Contributor" };

      const card = document.createElement("a");
      card.className = "contrib-card";
      card.href = user.html_url || `https://github.com/${login}`;
      card.target = "_blank";
      card.rel = "noopener";

      const img = document.createElement("img");
      img.className = "contrib-avatar";
      img.src = user.avatar_url || `https://github.com/${login}.png?size=120`;
      img.alt = `${meta.display} avatar`;
      img.loading = "lazy";

      const info = document.createElement("div");
      info.className = "contrib-info";

      const name = document.createElement("div");
      name.className = "contrib-name";
      name.textContent = meta.display;

      if (meta.display.toLowerCase() !== login.toLowerCase()) {
        const handle = document.createElement("span");
        handle.className = "dim";
        handle.textContent = `@${login}`;
        name.appendChild(handle);
      }

      const role = document.createElement("div");
      role.className = "contrib-role";
      role.textContent = meta.role;

      info.append(name, role);
      card.append(img, info);
      grid.appendChild(card);
    }
  } catch {
    // Keep default GHOST card if the API is unreachable
  }
}

loadContributors();

// Trailing cursor glow (desktop pointers only)
const glow = document.getElementById("cursor-glow");
if (glow && window.matchMedia("(pointer: fine)").matches) {
  let tx = window.innerWidth / 2;
  let ty = window.innerHeight / 2;
  let cx = tx;
  let cy = ty;
  let rafId = 0;

  function step() {
    cx += (tx - cx) * 0.12;
    cy += (ty - cy) * 0.12;
    glow.style.transform = `translate3d(${cx - 280}px, ${cy - 280}px, 0)`;

    if (Math.abs(tx - cx) > 0.5 || Math.abs(ty - cy) > 0.5) {
      rafId = requestAnimationFrame(step);
    } else {
      rafId = 0;
    }
  }

  window.addEventListener(
    "mousemove",
    (e) => {
      tx = e.clientX;
      ty = e.clientY;
      glow.classList.add("visible");
      if (!rafId) rafId = requestAnimationFrame(step);
    },
    { passive: true }
  );

  document.addEventListener("mouseleave", () => {
    glow.classList.remove("visible");
  });
}
