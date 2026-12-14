(() => {
  "use strict";

  const loginForm = document.getElementById("login-form");
  const usernameInput = document.getElementById("username");
  const passwordInput = document.getElementById("password");
  const loginButton = document.getElementById("login-button");
  const notice = document.getElementById("notice");
  const startPanel = document.getElementById("start-panel");
  const startButton = document.getElementById("start-button");
  const linksPanel = document.getElementById("links-panel");
  const cloudflareLink = document.getElementById("cloudflare-link");
  const localLink = document.getElementById("local-link");
  const localUnavailable = document.getElementById("local-unavailable");
  const downloadsNote = document.getElementById("downloads-note");
  const downloadsList = document.getElementById("downloads-list");
  const API_BASE = "https://moonlight-universal-rendezvous.humming6ird-9.workers.dev";
  const REPO = "hummingbird-9/Moonlight-Universal";
  const ACTIONS_URL = `https://github.com/${REPO}/actions/workflows/desktop-packages.yml`;
  const RELEASES_URL = `https://github.com/${REPO}/releases`;

  let credentials = null;
  let links = null;

  const downloadGroups = [
    {
      title: "Windows",
      subtitle: "64-bit PCs",
      items: [
        { label: "Installer (.exe)", name: "Moonlight-Universal-Windows-x86_64.exe" },
        { label: "MSI package", name: "Moonlight-Universal-Windows-x86_64.msi" }
      ]
    },
    {
      title: "macOS",
      subtitle: "Apple Silicon",
      items: [
        { label: "Disk image (.dmg)", name: "Moonlight-Universal-macOS-Apple-Silicon.dmg" }
      ]
    },
    {
      title: "macOS",
      subtitle: "Intel",
      items: [
        { label: "Disk image (.dmg)", name: "Moonlight-Universal-macOS-Intel.dmg" }
      ]
    },
    {
      title: "Linux",
      subtitle: "x86-64",
      items: [
        { label: "AppImage", name: "Moonlight-Universal-Linux-x86_64.AppImage" },
        { label: "Debian / Ubuntu (.deb)", name: "Moonlight-Universal-Linux-x86_64.deb" },
        { label: "RPM", name: "Moonlight-Universal-Linux-x86_64.rpm" }
      ]
    },
    {
      title: "Linux",
      subtitle: "ARM64",
      items: [
        { label: "AppImage", name: "Moonlight-Universal-Linux-ARM64.AppImage" },
        { label: "Debian / Ubuntu (.deb)", name: "Moonlight-Universal-Linux-ARM64.deb" },
        { label: "RPM", name: "Moonlight-Universal-Linux-ARM64.rpm" }
      ]
    }
  ];

  function setNotice(message, isError) {
    notice.textContent = message || "";
    notice.classList.toggle("error", Boolean(isError));
  }

  function setLink(element, value) {
    element.href = value;
    element.textContent = value;
  }

  async function post(path) {
    const response = await fetch(`${API_BASE}${path}`, {
      method: "POST",
      cache: "no-store",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(credentials)
    });

    let data = {};
    try {
      data = await response.json();
    } catch (_) {}

    if (!response.ok) {
      throw new Error(data.error || "The request could not be completed.");
    }
    return data;
  }

  function showLinks(data) {
    links = {
      cloudflare: data.cloudflareUrl || null,
      local: data.localUrl || null
    };

    if (links.cloudflare) {
      setLink(cloudflareLink, links.cloudflare);
      cloudflareLink.parentElement.hidden = false;
    } else {
      cloudflareLink.parentElement.hidden = true;
    }

    if (links.local) {
      setLink(localLink, links.local);
      localLink.parentElement.hidden = false;
      localUnavailable.hidden = true;
    } else {
      localLink.parentElement.hidden = true;
      localUnavailable.hidden = false;
    }

    startPanel.hidden = true;
    linksPanel.hidden = false;
    loginForm.hidden = true;
    setNotice("", false);
  }

  async function signIn(event) {
    event.preventDefault();
    if (loginButton.disabled) return;

    credentials = {
      username: usernameInput.value.trim(),
      password: passwordInput.value
    };
    loginButton.disabled = true;
    loginButton.textContent = "Signing in…";
    startPanel.hidden = true;
    linksPanel.hidden = true;
    setNotice("Checking your Moonlight Web login…", false);

    try {
      const result = await post("/v1/host/login");
      passwordInput.value = "";
      if (result.streaming && result.cloudflareUrl) {
        credentials = null;
        showLinks(result);
      } else {
        loginForm.hidden = true;
        startPanel.hidden = false;
        links = { cloudflare: null, local: result.localUrl || null };
        cloudflareLink.parentElement.hidden = true;
        if (result.localUrl) {
          setLink(localLink, result.localUrl);
          localLink.parentElement.hidden = false;
          localUnavailable.hidden = true;
        } else {
          localLink.parentElement.hidden = true;
          localUnavailable.hidden = false;
        }
        linksPanel.hidden = false;
        setNotice("Your login worked. The stream link is not running yet.", false);
      }
    } catch (error) {
      credentials = null;
      passwordInput.value = "";
      setNotice(error.message || "Sign-in failed. Try again.", true);
    } finally {
      loginButton.disabled = false;
      loginButton.textContent = "Sign in";
    }
  }

  async function startStream() {
    if (!credentials || startButton.disabled) return;

    startButton.disabled = true;
    startButton.textContent = "Starting…";
    setNotice("Starting the stream link on the host PC…", false);

    try {
      const result = await post("/v1/host/start");
      credentials = null;
      showLinks(result);
    } catch (error) {
      setNotice(error.message || "The stream could not be started.", true);
    } finally {
      startButton.disabled = false;
      startButton.textContent = "Start stream";
    }
  }

  function renderDownloads(assets, release) {
    const assetMap = new Map((assets || []).map(asset => [asset.name, asset]));
    downloadsList.replaceChildren();

    for (const group of downloadGroups) {
      const card = document.createElement("section");
      card.className = "download-group";

      const heading = document.createElement("h3");
      heading.textContent = group.title;
      card.appendChild(heading);

      const subtitle = document.createElement("p");
      subtitle.className = "download-subtitle";
      subtitle.textContent = group.subtitle;
      card.appendChild(subtitle);

      for (const item of group.items) {
        const row = document.createElement("div");
        row.className = "download-row";

        const label = document.createElement("span");
        label.className = "download-label";
        label.textContent = item.label;
        row.appendChild(label);

        const asset = assetMap.get(item.name);
        if (asset && asset.browser_download_url) {
          const action = document.createElement("a");
          action.className = "download-action";
          action.href = asset.browser_download_url;
          action.textContent = "Download";
          action.setAttribute("download", "");
          action.setAttribute("aria-label", `Download ${item.name}`);
          row.appendChild(action);
        } else {
          const unavailable = document.createElement("span");
          unavailable.className = "download-unavailable";
          unavailable.textContent = "Not published";
          row.appendChild(unavailable);
        }

        card.appendChild(row);
      }
      downloadsList.appendChild(card);
    }

    if (release && release.published_at) {
      const date = new Date(release.published_at);
      downloadsNote.textContent = `Latest build published ${date.toLocaleDateString()}.`;
    } else {
      downloadsNote.textContent = "Latest desktop installers.";
    }
  }

  async function fetchRelease() {
    const urls = [
      `https://api.github.com/repos/${REPO}/releases/tags/nightly`,
      `https://api.github.com/repos/${REPO}/releases/latest`
    ];

    for (const url of urls) {
      const response = await fetch(url, {
        headers: { "Accept": "application/vnd.github+json" },
        cache: "no-store"
      });
      if (response.ok) return await response.json();
      if (response.status !== 404) {
        throw new Error(`GitHub returned HTTP ${response.status}.`);
      }
    }
    return null;
  }

  async function loadDownloads() {
    try {
      const release = await fetchRelease();
      if (!release || !Array.isArray(release.assets) || release.assets.length === 0) {
        downloadsNote.textContent = "Desktop installers will appear here after the platform builds finish successfully.";
        const statusLink = document.createElement("a");
        statusLink.href = ACTIONS_URL;
        statusLink.target = "_blank";
        statusLink.rel = "noopener noreferrer";
        statusLink.textContent = "Check build status";
        downloadsNote.append(" ", statusLink);
        return;
      }

      renderDownloads(release.assets, release);
    } catch (error) {
      downloadsNote.textContent = "Could not load the download list. ";
      const releaseLink = document.createElement("a");
      releaseLink.href = RELEASES_URL;
      releaseLink.target = "_blank";
      releaseLink.rel = "noopener noreferrer";
      releaseLink.textContent = "Open downloads on GitHub";
      downloadsNote.appendChild(releaseLink);
    }
  }

  loginForm.addEventListener("submit", signIn);
  startButton.addEventListener("click", startStream);

  document.querySelectorAll("[data-copy]").forEach((button) => {
    button.addEventListener("click", async () => {
      const value = links && links[button.dataset.copy];
      if (!value) return;
      try {
        await navigator.clipboard.writeText(value);
        button.textContent = "Copied";
      } catch (_) {
        button.textContent = "Copy unavailable";
      }
      window.setTimeout(() => {
        button.textContent = "Copy";
      }, 1500);
    });
  });

  loadDownloads();
})();
