const invoke = window.__TAURI__.core.invoke;
const listen = window.__TAURI__.event.listen;

const DEFAULT_WORKER = "https://moonlight-universal-rendezvous.humming6ird-9.workers.dev";
const PUBLIC_PAGE = "https://hummingbird-9.github.io/Moonlight-Universal/";
const LOCAL_URL = "http://127.0.0.1:8080";
const SUNSHINE_DOWNLOADS = "https://app.lizardbyte.dev/";
const SUNSHINE_SETTINGS = "https://localhost:47990";
const SOURCE_PAGE = "https://github.com/hummingbird-9/Moonlight-Universal";
const UPSTREAM_PAGE = "https://github.com/MrCreativ3001/moonlight-web-stream";

const statusChip = document.querySelector("#status-chip");
const statusLabel = document.querySelector("#status-label");
const startButton = document.querySelector("#start-button");
const stopButton = document.querySelector("#stop-button");
const openMoonlightButton = document.querySelector("#open-moonlight");
const pairingButton = document.querySelector("#pairing-button");
const remoteUrlInput = document.querySelector("#remote-url");
const copyRemoteUrlButton = document.querySelector("#copy-remote-url");
const openRemoteLinkButton = document.querySelector("#open-remote-link");
const remoteLinkStatus = document.querySelector("#remote-link-status");
const displayOffButton = document.querySelector("#display-off-button");
const displayOnButton = document.querySelector("#display-on-button");
const workerInput = document.querySelector("#worker-url");
const commandInput = document.querySelector("#command-input");
const logOutput = document.querySelector("#home-log");
const pairingDialog = document.querySelector("#pairing-dialog");
const pairingPin = document.querySelector("#pairing-pin");
const pairingMessage = document.querySelector("#pairing-message");
const activityStatus = document.querySelector("#activity-status");
const localState = document.querySelector("#local-state");
const readyIndicator = document.querySelector("#ready-indicator");
const settingsDialog = document.querySelector("#settings-dialog");
const aboutDialog = document.querySelector("#about-dialog");
const settingsNotice = document.querySelector("#settings-notice");

let pairingCode = null;
let remoteUrl = null;
let latestLines = ["[Moonlight Universal] Ready. Start Services to begin."];
let lastStatusError = "";

function writeLogs() {
  logOutput.textContent = latestLines.join("\n");
  logOutput.scrollTop = logOutput.scrollHeight;
}

function appendLog(message) {
  const line = `[${new Date().toLocaleTimeString()}] ${String(message)}`;
  latestLines.push(line);
  if (latestLines.length > 400) latestLines = latestLines.slice(-400);

  const tunnelMatch = String(message).match(/Cloudflare Quick Tunnel URL:\s*(https:\/\/[a-z0-9-]+\.trycloudflare\.com(?:\/[^\s]*)?)/i);
  if (tunnelMatch) {
    try {
      const parsed = new URL(tunnelMatch[1]);
      if (parsed.protocol === "https:" && parsed.hostname.endsWith(".trycloudflare.com")) {
        remoteUrl = parsed.href;
        remoteUrlInput.value = remoteUrl;
        copyRemoteUrlButton.disabled = false;
        openRemoteLinkButton.disabled = false;
        remoteLinkStatus.textContent = "Remote link ready. It works while Moonlight Universal is running on this PC.";
      }
    } catch (_) {
      remoteLinkStatus.textContent = "The connector reported an invalid Cloudflare link. Check Activity.";
    }
  }

  if (/Automatic Cloudflare Quick Tunnel startup failed:/i.test(String(message))) {
    remoteLinkStatus.textContent = "Could not create the Cloudflare link. Check Activity and make sure cloudflared is installed.";
  }

  const pinMatch = String(message).match(/Moonlight Web PIN:\s*([A-Za-z0-9-]+)/i);
  if (pinMatch) {
    pairingCode = pinMatch[1];
    pairingPin.textContent = pairingCode;
    pairingMessage.textContent = "Enter this one-time PIN in Sunshine's web settings to pair this PC.";
    pairingButton.textContent = "Show Pairing Code";
  }
  writeLogs();
}

function renderStatus(running) {
  statusChip.classList.toggle("running", running);
  statusChip.classList.toggle("stopped", !running);
  statusLabel.textContent = running ? "Host running" : "Host stopped";
  readyIndicator.classList.toggle("running", running);
  readyIndicator.textContent = running ? "Ready" : "Not running";
  localState.textContent = running
    ? "Moonlight Web is running on this PC."
    : "Start the host services to make the local page available.";
  activityStatus.textContent = running ? "Sunshine and Moonlight Web are running." : "Services are stopped.";
  startButton.disabled = running;
  stopButton.disabled = !running;
  openMoonlightButton.disabled = !running;
  pairingButton.disabled = !running;
  displayOffButton.disabled = !running;
  displayOnButton.disabled = !running;
  if (!running) {
    remoteUrl = null;
    remoteUrlInput.value = "";
    copyRemoteUrlButton.disabled = true;
    openRemoteLinkButton.disabled = true;
    remoteLinkStatus.textContent = "Start Services to create a temporary Cloudflare link. cloudflared must be installed on this PC.";
  } else if (!remoteUrl) {
    remoteLinkStatus.textContent = "Host is running. Waiting for Cloudflare to create the temporary link…";
  }
}

async function refreshStatus() {
  try {
    const status = await invoke("host_status");
    lastStatusError = "";
    renderStatus(Boolean(status.running));
  } catch (error) {
    const message = String(error);
    if (message !== lastStatusError) {
      appendLog(`Could not read host status: ${message}`);
      lastStatusError = message;
    }
  }
}

async function openPage(url) {
  try {
    await invoke("open_url", { url });
  } catch (error) {
    appendLog(`Could not open page: ${error}`);
  }
}

async function openLocalInBrowser() {
  appendLog(`Opening ${LOCAL_URL} in the default browser.`);
  await openPage(LOCAL_URL);
}

async function openMoonlightApp() {
  openMoonlightButton.disabled = true;
  try {
    await invoke("open_moonlight_web");
    appendLog("Opened Moonlight Web in its own app window.");
  } catch (error) {
    appendLog(`Could not open Moonlight Web: ${error}`);
  } finally {
    await refreshStatus();
  }
}

async function copyRemoteUrl() {
  if (!remoteUrl) return;
  try {
    await navigator.clipboard.writeText(remoteUrl);
    appendLog("Copied the Cloudflare remote-device link.");
    remoteLinkStatus.textContent = "Cloudflare link copied.";
  } catch (error) {
    remoteUrlInput.focus();
    remoteUrlInput.select();
    appendLog(`Could not copy the Cloudflare link automatically: ${error}`);
    remoteLinkStatus.textContent = "Select the link above and copy it manually.";
  }
}

async function openRemoteLink() {
  if (!remoteUrl) {
    appendLog("The Cloudflare remote-device link is not ready yet.");
    return;
  }
  await openPage(remoteUrl);
}

async function copyLocalUrl() {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(LOCAL_URL);
    } else {
      const input = document.querySelector("#local-url");
      input.focus();
      input.select();
      const copied = document.execCommand("copy");
      input.setSelectionRange(0, 0);
      if (!copied) throw new Error("Clipboard access is unavailable. Select the address and copy it manually.");
    }
    appendLog("Copied the local Moonlight Web address.");
  } catch (error) {
    appendLog(`Could not copy the address: ${error}`);
  }
}

async function startHost() {
  const workerUrl = workerInput.value.trim();
  if (!workerUrl) {
    settingsDialog.showModal();
    settingsNotice.textContent = "Enter a Rendezvous service URL before starting.";
    workerInput.focus();
    return;
  }

  startButton.disabled = true;
  const previousText = startButton.textContent;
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
    startButton.textContent = previousText;
    await refreshStatus();
  }
}

async function stopHost() {
  stopButton.disabled = true;
  appendLog("Stopping Sunshine and Moonlight Web…");
  try {
    await invoke("stop_host");
    renderStatus(false);
    pairingCode = null;
    pairingPin.textContent = "Waiting for code…";
    pairingMessage.textContent = "The pairing code will appear here after Moonlight Web starts pairing with Sunshine.";
    appendLog("Services stopped.");
  } catch (error) {
    appendLog(`Could not stop services: ${error}`);
  } finally {
    await refreshStatus();
  }
}

async function turnDisplayOff() {
  displayOffButton.disabled = true;
  appendLog("Requesting display power-off. Host services will keep running…");
  try {
    const message = await invoke("turn_display_off");
    appendLog(message);
    appendLog("Use a physical keyboard or mouse connected to the host to wake the screen.");
  } catch (error) {
    appendLog(`Could not turn off the display: ${error}`);
  } finally {
    await refreshStatus();
  }
}

async function wakeDisplay() {
  displayOnButton.disabled = true;
  try {
    const message = await invoke("wake_display");
    appendLog(message);
  } catch (error) {
    appendLog(`Could not wake the display: ${error}`);
  } finally {
    await refreshStatus();
  }
}

function showPairingDialog() {
  if (pairingCode) {
    pairingPin.textContent = pairingCode;
    pairingMessage.textContent = "Enter this one-time PIN in Sunshine's web settings to pair this PC.";
  } else {
    pairingPin.textContent = "Waiting for code…";
    pairingMessage.textContent = "Moonlight Web has not reported a pairing PIN yet. Check Activity; the code appears there when pairing begins.";
  }
  pairingDialog.showModal();
}

async function runCommand() {
  const raw = commandInput.value.trim();
  if (!raw) return;
  const command = raw.toLowerCase();
  appendLog(`> ${raw}`);
  commandInput.value = "";

  switch (command) {
    case "help":
      appendLog("Commands: help, start, stop, status, open, app, connect, remote, copy, pair, display-off, display-on, clear.");
      break;
    case "start":
      await startHost();
      break;
    case "stop":
      await stopHost();
      break;
    case "status":
      await refreshStatus();
      break;
    case "open":
      await openLocalInBrowser();
      break;
    case "app":
      await openMoonlightApp();
      break;
    case "connect":
      await openPage(PUBLIC_PAGE);
      break;
    case "remote":
      await openRemoteLink();
      break;
    case "copy":
      await copyLocalUrl();
      break;
    case "pair":
      showPairingDialog();
      break;
    case "display-off":
      await turnDisplayOff();
      break;
    case "display-on":
      await wakeDisplay();
      break;
    case "clear":
      latestLines = ["[Moonlight Universal] Activity log cleared."];
      writeLogs();
      break;
    default:
      appendLog("Unknown app command. Type help to see the supported commands.");
  }
}

startButton.addEventListener("click", startHost);
stopButton.addEventListener("click", stopHost);
openMoonlightButton.addEventListener("click", openMoonlightApp);
document.querySelector("#open-local-url").addEventListener("click", openLocalInBrowser);
document.querySelector("#copy-local-url").addEventListener("click", copyLocalUrl);
copyRemoteUrlButton.addEventListener("click", copyRemoteUrl);
openRemoteLinkButton.addEventListener("click", openRemoteLink);
document.querySelector("#open-connect-page").addEventListener("click", () => openPage(PUBLIC_PAGE));
document.querySelector("#download-sunshine").addEventListener("click", () => openPage(SUNSHINE_DOWNLOADS));
document.querySelector("#sunshine-settings").addEventListener("click", () => openPage(SUNSHINE_SETTINGS));
displayOffButton.addEventListener("click", turnDisplayOff);
displayOnButton.addEventListener("click", wakeDisplay);
pairingButton.addEventListener("click", showPairingDialog);
document.querySelector("#run-command").addEventListener("click", runCommand);
commandInput.addEventListener("keydown", (event) => {
  if (event.key === "Enter") runCommand();
});
document.querySelector("#clear-log").addEventListener("click", () => {
  latestLines = ["[Moonlight Universal] Activity log cleared."];
  writeLogs();
});

document.querySelector("#settings-button").addEventListener("click", () => settingsDialog.showModal());
document.querySelector("#close-settings").addEventListener("click", () => settingsDialog.close());
document.querySelector("#about-button").addEventListener("click", () => aboutDialog.showModal());
document.querySelector("#close-about").addEventListener("click", () => aboutDialog.close());
document.querySelector("#close-pairing").addEventListener("click", () => pairingDialog.close());
document.querySelector("#close-pairing-done").addEventListener("click", () => pairingDialog.close());

for (const dialog of [settingsDialog, aboutDialog, pairingDialog]) {
  dialog.addEventListener("click", (event) => {
    if (event.target === dialog) dialog.close();
  });
}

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
document.querySelector("#open-connect-from-settings").addEventListener("click", () => openPage(PUBLIC_PAGE));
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
