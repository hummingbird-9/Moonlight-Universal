const invoke = window.__TAURI__.core.invoke;
const listen = window.__TAURI__.event.listen;

const DEFAULT_WORKER = "https://moonlight-universal-rendezvous.humming6ird-9.workers.dev";
const PUBLIC_PAGE = "https://hummingbird-9.github.io/Moonlight-Universal/";
const SUNSHINE_DOWNLOADS = "https://app.lizardbyte.dev/";
const SUNSHINE_SETTINGS = "https://localhost:47990";
const SOURCE_PAGE = "https://github.com/hummingbird-9/Moonlight-Universal";
const UPSTREAM_PAGE = "https://github.com/MrCreativ3001/moonlight-web-stream";

const statusChip = document.querySelector("#status-chip");
const statusLabel = document.querySelector("#status-label");
const startButton = document.querySelector("#start-button");
const stopButton = document.querySelector("#stop-button");
const displayOffButton = document.querySelector("#display-off-button");
const displayOnButton = document.querySelector("#display-on-button");
const openMoonlightButton = document.querySelector("#open-moonlight");
const pairingButton = document.querySelector("#pairing-button");
const workerInput = document.querySelector("#worker-url");
const logElements = [document.querySelector("#home-log"), document.querySelector("#full-log")];
const pairingDialog = document.querySelector("#pairing-dialog");
const pairingPin = document.querySelector("#pairing-pin");
const pairingMessage = document.querySelector("#pairing-message");
const activityStatus = document.querySelector("#activity-status");
const activityDot = document.querySelector("#activity-dot");
const settingsNotice = document.querySelector("#settings-notice");

let currentView = "home";
let pairingCode = null;
let latestLines = ["[Moonlight Universal] Ready. Follow the setup steps above. You do not need to type commands here."];

function writeLogs() {
  const value = latestLines.join("\n");
  for (const element of logElements) {
    if (element) {
      element.textContent = value;
      element.scrollTop = element.scrollHeight;
    }
  }
}

function appendLog(message) {
  const line = `[${new Date().toLocaleTimeString()}] ${String(message)}`;
  latestLines.push(line);
  if (latestLines.length > 400) latestLines = latestLines.slice(-400);

  const pinMatch = String(message).match(/Moonlight Web PIN:\s*([A-Za-z0-9-]+)/i);
  if (pinMatch) {
    pairingCode = pinMatch[1];
    pairingPin.textContent = pairingCode;
    pairingMessage.textContent = "Enter this one-time PIN in Sunshine's web settings to pair this PC.";
    pairingButton.textContent = "Show Pairing Code";
    document.querySelector("#step-three-number").classList.add("done");
    document.querySelector("#pairing-description").textContent = "A one-time pairing code is ready.";
  }
  writeLogs();
}

function renderStatus(running) {
  statusChip.classList.toggle("running", running);
  statusChip.classList.toggle("stopped", !running);
  statusLabel.textContent = running ? "Sunshine ready" : "Host stopped";
  activityStatus.textContent = running ? "Sunshine and Moonlight Web are running on this PC." : "Services are stopped.";
  activityDot.style.background = running ? "#18a66a" : "#9aa4b5";
  activityDot.classList.toggle("running", running);
  startButton.disabled = running;
  stopButton.disabled = !running;
  openMoonlightButton.disabled = !running;
  pairingButton.disabled = !running;
  displayOffButton.disabled = !running;
  displayOnButton.disabled = !running;
  document.querySelector("#services-description").textContent = running
    ? "Sunshine and Moonlight Web are running."
    : "Launch both services to continue.";
  document.querySelector("#step-two-number").classList.toggle("done", running);
  document.querySelector("#step-two-number").classList.toggle("current", !running);
  document.querySelector("#step-one-number").classList.toggle("done", running);
}

async function refreshStatus() {
  try {
    const status = await invoke("host_status");
    renderStatus(Boolean(status.running));
  } catch (error) {
    appendLog(`Could not read host status: ${error}`);
  }
}

async function openPage(url) {
  try {
    await invoke("open_url", { url });
  } catch (error) {
    appendLog(`Could not open page: ${error}`);
  }
}

function showView(view) {
  currentView = view;
  for (const button of document.querySelectorAll(".nav-item")) {
    button.classList.toggle("active", button.dataset.view === view);
  }
  for (const panel of document.querySelectorAll(".page-view")) {
    panel.hidden = panel.id !== `${view}-view`;
  }
}

for (const button of document.querySelectorAll(".nav-item")) {
  button.addEventListener("click", () => showView(button.dataset.view));
}

document.querySelector("#download-sunshine").addEventListener("click", async () => {
  appendLog("Opening the Sunshine project page.");
  await openPage(SUNSHINE_DOWNLOADS);
});

document.querySelector("#sunshine-settings").addEventListener("click", async () => {
  appendLog("Opening Sunshine settings.");
  await openPage(SUNSHINE_SETTINGS);
});

startButton.addEventListener("click", async () => {
  const workerUrl = workerInput.value.trim();
  if (!workerUrl) {
    showView("settings");
    settingsNotice.textContent = "Enter a Rendezvous service URL before starting.";
    workerInput.focus();
    return;
  }

  startButton.disabled = true;
  startButton.textContent = "Starting…";
  appendLog("Starting Sunshine and Moonlight Web…");
  try {
    await invoke("start_host", { workerUrl });
    renderStatus(true);
    appendLog("The host services have started.");
  } catch (error) {
    appendLog(`Could not start host services: ${error}`);
    await refreshStatus();
  } finally {
    startButton.textContent = "Start Services";
  }
});

displayOffButton.addEventListener("click", async () => {
  displayOffButton.disabled = true;
  appendLog("Requesting display power-off. The host services will keep running…");
  try {
    const message = await invoke("turn_display_off");
    appendLog(message);
    appendLog("Use a physical keyboard or mouse connected to the host to wake the display. Moonlight Web does not receive a wake command from this button.");
  } catch (error) {
    appendLog(`Could not turn off the display: ${error}`);
  } finally {
    await refreshStatus();
  }
});

displayOnButton.addEventListener("click", async () => {
  displayOnButton.disabled = true;
  try {
    const message = await invoke("wake_display");
    appendLog(message);
  } catch (error) {
    appendLog(`Could not wake the display: ${error}`);
  } finally {
    await refreshStatus();
  }
});

stopButton.addEventListener("click", async () => {
  stopButton.disabled = true;
  appendLog("Stopping Sunshine and Moonlight Web…");
  try {
    await invoke("stop_host");
    renderStatus(false);
    pairingCode = null;
    pairingPin.textContent = "Waiting for code…";
    document.querySelector("#step-three-number").classList.remove("done");
    document.querySelector("#pairing-description").textContent = "Generate a pairing code after the services start.";
    appendLog("Services stopped.");
  } catch (error) {
    appendLog(`Could not stop services: ${error}`);
    await refreshStatus();
  }
});

openMoonlightButton.addEventListener("click", async () => {
  openMoonlightButton.disabled = true;
  try {
    await invoke("open_moonlight_web");
    appendLog("Opened Moonlight Web in its own app window.");
  } catch (error) {
    appendLog(`Could not open Moonlight Web: ${error}`);
  } finally {
    await refreshStatus();
  }
});

pairingButton.addEventListener("click", () => {
  if (pairingCode) {
    pairingPin.textContent = pairingCode;
    pairingMessage.textContent = "Enter this one-time PIN in Sunshine's web settings to pair this PC.";
  } else {
    pairingPin.textContent = "Waiting for code…";
    pairingMessage.textContent = "Moonlight Web has not reported a pairing PIN yet. Check Activity; the code appears there when pairing begins.";
  }
  pairingDialog.showModal();
});

document.querySelector("#close-pairing").addEventListener("click", () => pairingDialog.close());
document.querySelector("#close-pairing-done").addEventListener("click", () => pairingDialog.close());
pairingDialog.addEventListener("click", (event) => {
  if (event.target === pairingDialog) pairingDialog.close();
});

document.querySelector("#open-connect-page").addEventListener("click", () => openPage(PUBLIC_PAGE));
document.querySelector("#open-connect-from-settings").addEventListener("click", () => openPage(PUBLIC_PAGE));
document.querySelector("#recover-links").addEventListener("click", () => openPage(PUBLIC_PAGE));

document.querySelector("#save-worker").addEventListener("click", async () => {
  const workerUrl = workerInput.value.trim();
  settingsNotice.textContent = "";
  try {
    await invoke("save_worker_url", { workerUrl });
    settingsNotice.textContent = "Settings saved.";
    appendLog("Rendezvous service URL saved.");
  } catch (error) {
    settingsNotice.textContent = String(error);
    appendLog(`Could not save settings: ${error}`);
  }
});

document.querySelector("#clear-log").addEventListener("click", () => {
  latestLines = ["[Moonlight Universal] Activity log cleared."];
  writeLogs();
});

document.querySelector("#sunshine-project").addEventListener("click", (event) => {
  event.preventDefault();
  openPage(SUNSHINE_DOWNLOADS);
});
document.querySelector("#source-link").addEventListener("click", (event) => {
  event.preventDefault();
  openPage(SOURCE_PAGE);
});
document.querySelector("#upstream-link").addEventListener("click", (event) => {
  event.preventDefault();
  openPage(UPSTREAM_PAGE);
});

listen("host-log", (event) => appendLog(event.payload)).catch((error) => appendLog(error));

invoke("start_local_input_monitor").then((message) => {
  appendLog(message);
}).catch((error) => {
  appendLog(`Local keyboard/mouse wake monitoring is unavailable: ${error}`);
});

invoke("get_worker_url").then((url) => {
  workerInput.value = url || DEFAULT_WORKER;
}).catch(() => {
  workerInput.value = DEFAULT_WORKER;
});

writeLogs();
refreshStatus();
window.setInterval(refreshStatus, 1500);
