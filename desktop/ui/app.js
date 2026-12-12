const invoke = window.__TAURI__.core.invoke;
const listen = window.__TAURI__.event.listen;
const byId = (id) => document.getElementById(id);
let statusSnapshot = null;
let firstStatusCheck = true;

function logActivity(message) {
  const terminal = byId("activity-log");
  const time = new Date().toLocaleTimeString();
  terminal.textContent += `\n[${time}] ${message}`;
  terminal.scrollTop = terminal.scrollHeight;
}
function showError(message) {
  const text = String(message || "Something went wrong.");
  byId("error").textContent = text;
  byId("error").hidden = false;
  logActivity(`Problem: ${text}`);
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
  const previous = statusSnapshot;
  statusSnapshot = await invoke("get_status");

  if (statusSnapshot.paired && (!statusSnapshot.moonlightRunning || !statusSnapshot.sunshineRunning) && statusSnapshot.sunshineInstalled) {
    logActivity("Starting the services for your saved pairing…");
    await invoke("start_services");
    statusSnapshot = await invoke("get_status");
  }

  byId("status-pill").textContent = statusSnapshot.paired
    ? "Already paired"
    : (statusSnapshot.sunshineInstalled ? "Sunshine ready" : "Sunshine needed");

  byId("sunshine-status").textContent = statusSnapshot.sunshineConflict
    ? "A different Sunshine copy is already running. Close it first; this app only uses its own pinned copy."
    : (statusSnapshot.sunshineInstalled
      ? (statusSnapshot.sunshineRunning
        ? "Sunshine 2026.914.233613 is running from Moonlight Universal's private folder."
        : "Sunshine 2026.914.233613 is downloaded inside Moonlight Universal and ready to start.")
      : "The private Sunshine copy is not downloaded yet. Click Download Sunshine.");
  byId("sunshine-check").textContent = statusSnapshot.sunshineInstalled ? "✓" : "!";
  byId("sunshine-check").classList.toggle("done", statusSnapshot.sunshineInstalled);
  byId("install-button").hidden = statusSnapshot.sunshineInstalled;
  byId("sunshine-settings-button").disabled = !statusSnapshot.sunshineInstalled || statusSnapshot.sunshineConflict;
  byId("start-button").disabled = !statusSnapshot.sunshineInstalled || statusSnapshot.sunshineConflict;

  byId("web-status").textContent = statusSnapshot.moonlightRunning
    ? "Moonlight Web is running on this PC."
    : "The app will start Moonlight Web when you press Start.";
  byId("web-check").textContent = statusSnapshot.moonlightRunning ? "✓" : "○";
  byId("web-check").classList.toggle("done", statusSnapshot.moonlightRunning);

  byId("pair-status").textContent = statusSnapshot.paired
    ? "This PC is already paired. No new code is needed."
    : "The app will show a one-time code after the services start.";
  byId("pair-check").textContent = statusSnapshot.paired ? "✓" : "○";
  byId("pair-check").classList.toggle("done", statusSnapshot.paired);

  if (firstStatusCheck) {
    logActivity(statusSnapshot.sunshineInstalled
      ? "The pinned Sunshine copy is already stored inside Moonlight Universal."
      : "The pinned Sunshine copy is not downloaded. Click Download Sunshine to get it.");
    logActivity(statusSnapshot.paired
      ? "A saved pairing was found."
      : "Follow the setup steps above. You do not need to type commands in this log.");
    firstStatusCheck = false;
  } else if (previous && !previous.sunshineInstalled && statusSnapshot.sunshineInstalled) {
    logActivity("Sunshine installation is complete.");
  }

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
  byId("status-pill").textContent = "Moonlight Web open";
  byId("web-status").textContent = "Moonlight Web is open in another Moonlight Universal window.";
}

function setShareUrl(url) {
  byId("share-panel").hidden = false;
  byId("share-url").value = url;
  byId("share-status").textContent = "Your Cloudflare link is ready. It works from other devices and networks.";
  byId("copy-share-button").disabled = false;
  logActivity("Cloudflare link created. Copy it from the Share panel to send it to someone.");
}

async function startSharing(existingUrl = null) {
  byId("share-panel").hidden = false;
  if (existingUrl) {
    byId("share-url").value = existingUrl;
    byId("share-status").textContent = "Your temporary Cloudflare link is ready.";
    byId("copy-share-button").disabled = false;
  } else {
    byId("share-status").textContent = "Creating your temporary Cloudflare link…";
  }
  logActivity("Starting the Cloudflare share link…");
  await invoke("start_sharing");
}

async function copyShareUrl() {
  const url = byId("share-url").value;
  if (!url) return;
  try {
    await navigator.clipboard.writeText(url);
    byId("copy-share-button").textContent = "Copied!";
    logActivity("Share link copied to the clipboard.");
  } catch {
    byId("share-url").focus();
    byId("share-url").select();
    const copied = document.execCommand("copy");
    byId("copy-share-button").textContent = copied ? "Copied!" : "Select and copy";
    if (copied) logActivity("Share link copied to the clipboard.");
  }
}

byId("install-button").addEventListener("click", async () => {
  clearError();
  const button = byId("install-button");
  setBusy(button, true, "Downloading pinned Sunshine…");
  logActivity("Downloading the app-managed Sunshine version. This does not install or update a system package.");
  try {
    const result = await invoke("install_sunshine");
    logActivity(result || "The private Sunshine download is ready.");
    await refreshStatus();
  } catch (error) {
    showError(error);
  } finally {
    setBusy(button, false);
  }
});

byId("sunshine-settings-button").addEventListener("click", async () => {
  clearError();
  try {
    await invoke("open_sunshine_settings_page");
    statusSnapshot = await invoke("get_status");
    byId("sunshine-status").textContent = "Sunshine is installed and running.";
    setStep("sunshine-check", true, "✓");
    logActivity("Started Sunshine and opened its settings at https://localhost:47990.");
  } catch (error) {
    showError(error);
  }
});

byId("start-button").addEventListener("click", async () => {
  clearError();
  const button = byId("start-button");
  setBusy(button, true, "Starting both apps…");
  logActivity("Starting Sunshine and Moonlight Web on this PC.");
  try {
    await invoke("start_services");
    statusSnapshot = await invoke("get_status");
    setStep("sunshine-check", true, "✓");
    setStep("web-check", true, "✓");
    byId("sunshine-status").textContent = "Sunshine is running.";
    byId("web-status").textContent = "Moonlight Web is running locally.";
    logActivity("Sunshine is running.");
    logActivity("Moonlight Web server is running locally.");
    await showStream();
    logActivity("Moonlight Web opened in its own app window. Switch back here to finish pairing.");
    byId("start-panel").hidden = true;
    if (statusSnapshot.paired) {
      byId("success-panel").hidden = false;
      await startSharing(statusSnapshot.shareUrl);
    } else {
      byId("login-panel").hidden = false;
      byId("username").focus();
      logActivity("Enter your Moonlight Web account details in this setup window to continue.");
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
  if (!username || !password) {
    showError("Enter your Moonlight Web username and password to continue.");
    return;
  }
  const button = byId("pair-button");
  setBusy(button, true, "Getting your pairing code…");
  logActivity("Signing in to Moonlight Web and requesting a Sunshine pairing code.");
  try {
    await invoke("start_pairing", { username, password });
    byId("password").value = "";
    byId("login-panel").hidden = true;
    byId("pin-panel").hidden = false;
    byId("pair-status").textContent = "The code is shown below. Enter it on Sunshine's PIN page.";
    logActivity("Pairing has started. Keep this app open while you enter the code in Sunshine.");
  } catch (error) {
    showError(error);
  } finally {
    setBusy(button, false);
  }
});

byId("submit-sunshine-pin-button").addEventListener("click", async () => {
  clearError();
  const username = byId("sunshine-username").value.trim();
  const password = byId("sunshine-password").value;
  const pin = byId("pin-value").textContent.trim();
  if (!username || !password) {
    showError("Enter the username and password you created in Sunshine settings.");
    return;
  }
  if (!/^\\d{4}$/.test(pin)) {
    showError("The pairing code is not ready yet. Wait for the four digits to appear.");
    return;
  }
  const button = byId("submit-sunshine-pin-button");
  button.disabled = true;
  button.textContent = "Sending code to Sunshine…";
  byId("waiting-text").textContent = "Sending the code to Sunshine and waiting for confirmation…";
  logActivity("Sending the pairing code to Sunshine through its local API.");
  try {
    await invoke("submit_sunshine_pin", { username, password, pin });
    byId("sunshine-password").value = "";
    logActivity("The code was sent. Waiting for Sunshine and Moonlight Web to finish pairing.");
  } catch (error) {
    button.disabled = false;
    button.textContent = "Send code to Sunshine";
    showError(error);
  }
});

byId("open-web-button").addEventListener("click", () => {
  showStream().then(() => logActivity("Moonlight Web window focused.")).catch(showError);
});
byId("retry-share-button").addEventListener("click", () => startSharing().catch(showError));
byId("copy-share-button").addEventListener("click", copyShareUrl);

Promise.all([
  listen("pair-pin", (event) => {
    byId("pin-value").textContent = event.payload;
    byId("waiting-text").textContent = "Enter your Sunshine username and password, then click Send code to Sunshine.";
    byId("sunshine-username").focus();
    setStep("pair-check", false, "…");
    logActivity("Pairing code " + event.payload + " is ready. Enter your Sunshine login below and press Send code to Sunshine.");
  }),
  listen("pair-success", () => {
    byId("pin-panel").hidden = true;
    byId("success-panel").hidden = false;
    byId("pair-status").textContent = "Sunshine is paired. This should only be needed once.";
    setStep("pair-check", true, "✓");
    byId("status-pill").textContent = "Paired";
    logActivity("Sunshine confirmed the pairing. Your PC is now paired.");
    setTimeout(() => {
      showStream().catch(showError);
      startSharing().catch(showError);
    }, 900);
  }),
  listen("share-url", (event) => {
    setShareUrl(event.payload);
  }),
  listen("pair-error", (event) => {
    byId("waiting-text").textContent = "Pairing did not finish. Check your Sunshine login and try sending the code again.";
    logActivity("Pairing did not finish. Check the Sunshine account details and retry the in-app code submission.");
    showError(event.payload);
    byId("pin-panel").hidden = false;
    byId("submit-sunshine-pin-button").disabled = false;
    byId("submit-sunshine-pin-button").textContent = "Send code to Sunshine";
  })
]).then(() => refreshStatus()).catch(showError);
