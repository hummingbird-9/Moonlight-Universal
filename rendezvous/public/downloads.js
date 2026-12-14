(() => {
  "use strict";

  const REPO = "hummingbird-9/Moonlight-Universal";
  const note = document.getElementById("downloads-note");
  const list = document.getElementById("downloads-list");

  const groups = [
    {
      title: "Windows",
      subtitle: "64-bit",
      items: [
        { label: "Windows installer (.exe)", name: "Moonlight-Universal-Windows-x86_64.exe" },
        { label: "Windows MSI package", name: "Moonlight-Universal-Windows-x86_64.msi" }
      ]
    },
    {
      title: "macOS",
      subtitle: "Apple Silicon",
      items: [
        { label: "macOS installer (.dmg)", name: "Moonlight-Universal-macOS-Apple-Silicon.dmg" }
      ]
    },
    {
      title: "macOS",
      subtitle: "Intel",
      items: [
        { label: "macOS installer (.dmg)", name: "Moonlight-Universal-macOS-Intel.dmg" }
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

  function renderDownloads(assets, release) {
    const assetMap = new Map((assets || []).map(asset => [asset.name, asset]));
    list.replaceChildren();

    for (const group of groups) {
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
          const link = document.createElement("a");
          link.className = "button primary download-button";
          link.href = asset.browser_download_url;
          link.textContent = "Download";
          link.setAttribute("download", "");
          link.setAttribute("aria-label", `Download ${item.name}`);
          row.appendChild(link);
        } else {
          const unavailable = document.createElement("span");
          unavailable.className = "download-unavailable";
          unavailable.textContent = "Not published yet";
          row.appendChild(unavailable);
        }

        card.appendChild(row);
      }

      list.appendChild(card);
    }

    const date = release && release.published_at
      ? new Date(release.published_at).toLocaleDateString()
      : "";
    note.textContent = date
      ? `Installers from the build published ${date}.`
      : "Choose a download for your operating system.";
  }

  async function loadDownloads() {
    const urls = [
      `https://api.github.com/repos/${REPO}/releases/tags/nightly`,
      `https://api.github.com/repos/${REPO}/releases/latest`
    ];

    try {
      for (const url of urls) {
        const response = await fetch(url, {
          headers: { "Accept": "application/vnd.github+json" },
          cache: "no-store"
        });
        if (response.ok) {
          const release = await response.json();
          renderDownloads(release.assets, release);
          return;
        }
        if (response.status !== 404) {
          throw new Error(`GitHub returned HTTP ${response.status}.`);
        }
      }

      note.textContent = "The desktop installers are not published yet. They will appear here when the platform builds finish successfully.";
      list.replaceChildren();
    } catch (_) {
      note.textContent = "The download list could not be loaded right now. Please refresh this page and try again.";
      list.replaceChildren();
    }
  }

  loadDownloads();
})();
