const invoke = window.__TAURI__.core.invoke;
const listen = window.__TAURI__.event.listen;
const byId = (id) => document.getElementById(id);
let statusSnapshot = null;

function showError(message) {
  byId("error").textContent = String(message || "Something went wrong.");
  byId("error").hidden = false;
}
function clearError() {
  byId("error").hidden = true;
  byId("error").textContent = "";
}
function setStep(id, done, text) {
  byId(id).textContent = text;
  byId(id).classList.toggle("done", Boolean(done));
}
function setBusy(button, busy, label) {
  button.disabled = busy;
  if (busy) {
    button.dataset.label = button.textContent;
    button.textContent = label || "Working…";
  } else if (button.dataset.label) {
    button.textContent = button.dataset.label;
    delete button.dataset.label;
  }
}
async function refreshStatus() {
  statusSnapshot = await invoke("get_status");
  if (statusSnapshot.paired && (!statusSnapshot.moonlightRunning || !statusSnapshot.sunshineRunning) && statusSnapshot.sunshineInstalled) {
    await invoke("start_services");
    statusSnapshot = await invoke("get_status");
  }
  byId("status-pill").textContent = statusSnapshot.moonlightRunning ? "Local server ready" : "Setup needed";
  byId("sunshine-status").textContent = statusSnapshot.sunshineInstalled
    ? (statusSnapshot.sunshineRunning ? "Installed and running." : "Installed and ready to start.")
    : "Sunshine is required to stream from this PC.";
  byId("sunshine-check").textContent = statusSnapshot.sunshineInstalled ? "✓" : "!";
  byId("sunshine-check").classList.toggle("done", statusSnapshot.sunshineInstalled);
  byId("install-button").hidden = statusSnapshot.sunshineInstalled;
  byId("web-status").textContent = statusSnapshot.moonlightRunning
    ? "Moonlight Web is already running locally."
    : "The streaming server will be started inside this app.";
  byId("web-check").textContent = statusSnapshot.moonlightRunning ? "✓" : "○";
  byId("web-check").classList.toggle("done", statusSnapshot.moonlightRunning);
  byId("pair-status").textContent = statusSnapshot.paired
    ? "This PC is already paired. No new PIN is needed."
    : "Pairing is a one-time setup step.";
  byId("pair-check").textContent = statusSnapshot.paired ? "✓" : "○";
  byId("pair-check").classList.toggle("done", statusSnapshot.paired);
  byId("start-button").disabled = !statusSnapshot.sunshineInstalled;
  byId("start-button").textContent = statusSnapshot.paired
    ? "Open Moonlight Web"
    : (statusSnapshot.moonlightRunning ? "Continue setup" : "Start setup");
  if (statusSnapshot.paired) {
    byId("start-panel").hidden = true;
    byId("login-panel").hidden = true;
    byId("pin-panel").hidden = true;
    byId("success-panel").hidden = false;
    if (statusSnapshot.moonlightRunning) {
      showStream().catch(showError);
      startSharing(statusSnapshot.shareUrl).catch(showError);
    }
  }
}

async function showStream() {
  await invoke("open_moonlight_window");
  byId("status-pill").textContent = "Moonlight Web opened";
  byId("web-status").textContent = "Moonlight Web is open in its own app window.";
}

function setShareUrl(url) {
  byId("share-panel").hidden = false;
  byId("share-url").value = url;
  byId("share-status").textContent = "Your temporary link is ready.";
  byId("copy-share-button").disabled = false;
}

async function startSharing(existingUrl = null) {
  byId("share-panel").hidden = false;
  if (existingUrl) {
    setShareUrl(existingUrl);
  } else {
    byId("share-status").textContent = "Creating your free Cloudflare link…";
  }
  await invoke("start_sharing");
}

async function copyShareUrl() {
  const url = byId("share-url").value;
  if (!url) return;
  try {
    await navigator.clipboard.writeText(url);
    byId("copy-share-button").textContent = "Copied!";
  } catch {
    byId("share-url").focus();
    byId("share-url").select();
    const copied = document.execCommand("copy");
    byId("copy-share-button").textContent = copied ? "Copied!" : "Select and copy";
  }
}

byId("install-button").addEventListener("click", async () => {
  clearError();
  const button = byId("install-button");
  setBusy(button, true, "Installing…");
  try {
    await invoke("install_sunshine");
    await refreshStatus();
  } catch (error) {
    showError(error);
  } finally {
    setBusy(button, false);
  }
});

byId("start-button").addEventListener("click", async () => {
  clearError();
  const button = byId("start-button");
  setBusy(button, true, "Starting…");
  try {
    await invoke("start_services");
    statusSnapshot = await invoke("get_status");
    setStep("sunshine-check", true, "✓");
    setStep("web-check", true, "✓");
    byId("sunshine-status").textContent = "Sunshine is running.";
    byId("web-status").textContent = "Moonlight Web is running locally.";
    byId("start-panel").hidden = true;
    if (statusSnapshot.paired) {
      await showStream();
    } else {
      byId("login-panel").hidden = false;
    }
  } catch (error) {
    showError(error);
  } finally {
    setBusy(button, false);
  }
});

byId("pair-button").addEventListener("click", async () => {
  clearError();
  const username = byId("username").value.trim();
  const password = byId("password").value;
  const button = byId("pair-button");
  setBusy(button, true, "Starting pairing…");
  try {
    await invoke("start_pairing", { username, password });
    byId("password").value = "";
    byId("login-panel").hidden = true;
    byId("pin-panel").hidden = false;
    byId("pair-status").textContent = "Waiting for Sunshine to accept the PIN.";
  } catch (error) {
    showError(error);
  } finally {
    setBusy(button, false);
  }
});

byId("open-pin-button").addEventListener("click", async () => {
  try {
    await invoke("open_sunshine_pin_page");
  } catch (error) {
    showError(error);
  }
});

byId("open-web-button").addEventListener("click", () => showStream().catch(showError));
byId("retry-share-button").addEventListener("click", () => startSharing().catch(showError));
byId("copy-share-button").addEventListener("click", copyShareUrl);

Promise.all([
  listen("pair-pin", (event) => {
    byId("pin-value").textContent = event.payload;
    byId("waiting-text").textContent = "PIN ready. Enter it in Sunshine's PIN page.";
    setStep("pair-check", false, "…");
  }),
  listen("pair-success", () => {
    byId("pin-panel").hidden = true;
    byId("success-panel").hidden = false;
    byId("pair-status").textContent = "Sunshine is paired. This should only be needed once.";
    setStep("pair-check", true, "✓");
    byId("status-pill").textContent = "Paired";
    setTimeout(() => {
      showStream().catch(showError);
      startSharing().catch(showError);
    }, 1200);
  }),
  listen("share-url", (event) => {
    setShareUrl(event.payload);
  }),
  listen("pair-error", (event) => {
    byId("waiting-text").textContent = "Pairing failed. Check the PIN page and retry.";
    showError(event.payload);
    byId("pin-panel").hidden = true;
    byId("login-panel").hidden = false;
    byId("pair-button").disabled = false;
  })
]).then(() => refreshStatus()).catch(showError);
