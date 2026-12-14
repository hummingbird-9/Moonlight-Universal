(() => {
  "use strict";

  const REPO = "hummingbird-9/Moonlight-Universal";
  const note = document.getElementById("downloads-note");
  const list = document.getElementById("downloads-list");
  if (!note || !list) return;

  const groups = [
    {
      title: "Windows",
      subtitle: "64-bit",
      items: [
        { label: "Windows installer (.exe)", name: "Moonlight-Universal-Windows-x86_64.exe" },
        { label: "Windows MSI package (.msi)", name: "Moonlight-Universal-Windows-x86_64.msi" }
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
        { label: "RPM package (.rpm)", name: "Moonlight-Universal-Linux-x86_64.rpm" }
      ]
    },
    {
      title: "Linux",
      subtitle: "ARM64",
      items: [
        { label: "AppImage", name: "Moonlight-Universal-Linux-ARM64.AppImage" },
        { label: "Debian / Ubuntu (.deb)", name: "Moonlight-Universal-Linux-ARM64.deb" },
        { label: "RPM package (.rpm)", name: "Moonlight-Universal-Linux-ARM64.rpm" }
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
          unavailable.textContent = "Build pending";
          row.appendChild(unavailable);
        }

        card.appendChild(row);
      }

      list.appendChild(card);
    }

    if (release && release.published_at) {
      const date = new Date(release.published_at).toLocaleDateString();
      note.textContent = `Select your platform and package. Latest installers published ${date}.`;
    } else {
      note.textContent = "Choose your operating system and package. Download links appear as each installer is published.";
    }
  }

  async function loadDownloads() {
    const urls = [
      `https://api.github.com/repos/${REPO}/releases/tags/nightly`,
      `https://api.github.com/repos/${REPO}/releases/latest`
    ];

    for (const url of urls) {
      try {
        const response = await fetch(url, {
          headers: { "Accept": "application/vnd.github+json" },
          cache: "no-store"
        });
        if (response.ok) {
          const release = await response.json();
          renderDownloads(release.assets, release);
          return;
        }
        if (response.status !== 404) break;
      } catch (_) {
        break;
      }
    }

    // Keep the OS and package choices visible even while CI is still producing installers.
    renderDownloads([], null);
  }

  renderDownloads([], null);
  loadDownloads();
})();
