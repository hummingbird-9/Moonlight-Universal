(() => {
  "use strict";

  const loginForm = document.getElementById("login-form");
  const usernameInput = document.getElementById("username");
  const passwordInput = document.getElementById("password");
  const loginButton = document.getElementById("login-button");
  const notice = document.getElementById("notice");
  const linksPanel = document.getElementById("links-panel");
  const cloudflareLink = document.getElementById("cloudflare-link");
  const localLink = document.getElementById("local-link");
  const localUnavailable = document.getElementById("local-unavailable");
  const API_BASE = "https://moonlight-universal-rendezvous.humming6ird-9.workers.dev";

  // Credentials stay in memory only until the start request has completed.
  let credentials = null;
  let links = null;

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
      cloudflareLink.closest(".link-item").hidden = false;
    } else {
      cloudflareLink.closest(".link-item").hidden = true;
    }

    if (links.local) {
      setLink(localLink, links.local);
      localLink.closest(".link-item").hidden = false;
      localUnavailable.hidden = true;
    } else {
      localLink.closest(".link-item").hidden = true;
      localUnavailable.hidden = false;
    }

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
    loginButton.textContent = "Connecting…";
    linksPanel.hidden = true;
    setNotice("Checking your login and generating your remote link…", false);

    try {
      const result = await post("/v1/host/start");
      if (!result.cloudflareUrl) {
        throw new Error("The host did not return a Cloudflare link. Make sure Moonlight Web App is running on the host PC.");
      }
      credentials = null;
      passwordInput.value = "";
      showLinks(result);
    } catch (error) {
      credentials = null;
      passwordInput.value = "";
      setNotice(error.message || "Connection failed. Try again.", true);
    } finally {
      loginButton.disabled = false;
      loginButton.textContent = "Connect";
    }
  }

  loginForm.addEventListener("submit", signIn);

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
})();
