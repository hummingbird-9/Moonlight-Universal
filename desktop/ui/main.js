const invoke = window.__TAURI__.core.invoke;
const listen = window.__TAURI__.event.listen;

const LOCAL_URL = "http://127.0.0.1:8080";
const SUNSHINE_SETTINGS = "https://localhost:47990";

const statusChip = document.querySelector("#status-chip");
const readyNote = document.querySelector("#ready-note");
const startButton = document.querySelector("#start-button");
const stopButton = document.querySelector("#stop-button");
const pairingButton = document.querySelector("#pairing-button");
const displayOffButton = document.querySelector("#display-off-button");
const displayOnButton = document.querySelector("#display-on-button");
const remotePanel = document.querySelector("#remote-links-panel");
const remoteUrlInput = document.querySelector("#remote-url");
const networkUrlInput = document.querySelector("#network-url");
const localLinkRow = document.querySelector("#local-link-row");
const remoteLinkStatus = document.querySelector("#remote-link-status");
const setupDialog = document.querySelector("#setup-dialog");
const setupForm = document.querySelector("#setup-form");
const setupUsername = document.querySelector("#setup-username");
const setupPassword = document.querySelector("#setup-password");
const setupConfirm = document.querySelector("#setup-confirm");
const setupNotice = document.querySelector("#setup-notice");
const setupSubmit = document.querySelector("#setup-submit");
const loginDialog = document.querySelector("#login-dialog");
const loginForm = document.querySelector("#login-form");
const loginUsername = document.querySelector("#login-username");
const loginPassword = document.querySelector("#login-password");
const loginNotice = document.querySelector("#login-notice");
const loginSubmit = document.querySelector("#login-submit");
const pairingDialog = document.querySelector("#pairing-dialog");
const pairingPin = document.querySelector("#pairing-pin");
const pairingMessage = document.querySelector("#pairing-message");
const commandInput = document.querySelector("#command-input");
const logOutput = document.querySelector("#home-log");

let savedUsername = null;
let pairingCode = null;
let latestLines = ["[Moonlight Universal] Ready. Start Services to begin."];
let lastStatusError = "";
let hostRunning = false;

function writeLogs() {
  logOutput.textContent = latestLines.join("\n");
  logOutput.scrollTop = logOutput.scrollHeight;
}
function appendLogLocal(message) {
  latestLines.push("[" + new Date().toLocaleTimeString() + "] " + message);
  if (latestLines.length > 400) latestLines = latestLines.slice(-400);
  writeLogs();
}
function appendLog(message) {
  const line = String(message);
  latestLines.push("[" + new Date().toLocaleTimeString() + "] " + line);
  if (latestLines.length > 400) latestLines = latestLines.slice(-400);

  const pinMatch = line.match(/Moonlight Web PIN:\s*([A-Za-z0-9-]+)/i);
  if (pinMatch) {
    pairingCode = pinMatch[1];
    pairingPin.textContent = pairingCode;
    pairingMessage.textContent = "Enter this one-time PIN in Sunshine's local web settings to pair this PC.";
    pairingButton.disabled = false;
  }

  if (/Sunshine pairing: already paired/i.test(line)) {
    statusChip.textContent = "Already paired";
    statusChip.classList.add("running");
    readyNote.textContent = "This PC is paired. Open Moonlight Web whenever you want to stream.";
  } else if (/Sunshine pairing: not paired yet/i.test(line)) {
    statusChip.textContent = "Not paired yet";
    statusChip.classList.remove("running");
    readyNote.textContent = "Sunshine is running. Finish the one-time pairing shown in Activity.";
  }
  writeLogs();
}

function renderStatus(running) {
  hostRunning = running;
  statusChip.classList.toggle("running", running);
  if (!running) {
    statusChip.classList.remove("running");
    statusChip.textContent = "Host stopped";
    readyNote.textContent = "Start the host services to make the local page available.";
  } else if (!statusChip.textContent.toLowerCase().includes("paired")) {
    statusChip.textContent = "Host running";
    readyNote.textContent = "Sunshine and Moonlight Web are running on this PC.";
  }

  startButton.disabled = running;
  stopButton.disabled = !running;
  pairingButton.disabled = !running && !pairingCode;
  displayOffButton.disabled = !running;
  displayOnButton.disabled = !running;

  if (!running) {
    remotePanel.hidden = true;
    remoteLinkStatus.textContent = "Start the host services before retrieving your remote link.";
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
      appendLog("Could not read host status: " + message);
      lastStatusError = message;
    }
  }
}
async function openUrl(url) {
  if (!url) return;
  try {
    await invoke("open_url", { url: url });
  } catch (error) {
    appendLog("Could not open link: " + error);
  }
}
async function copyText(value, label) {
  if (!value) return;
  try {
    await navigator.clipboard.writeText(value);
    appendLog("Copied " + label + ".");
  } catch (error) {
    appendLog("Could not copy " + label + " automatically: " + error);
  }
}

async function startHost(credentials) {
  appendLogLocal("Checking Moonlight Universal's private Sunshine download…");
  try {
    const sunshineMessage = await invoke("download_sunshine");
    appendLogLocal(String(sunshineMessage));
    const args = {
      workerUrl: await invoke("get_worker_url"),
      adminUsername: credentials ? credentials.username : null,
      adminPassword: credentials ? credentials.password : null
    };
    appendLogLocal("Starting Sunshine and Moonlight Web…");
    await invoke("start_host", args);
    appendLogLocal("Sunshine and Moonlight Web are ready.");
    await refreshStatus();
    return true;
  } catch (error) {
    appendLog("Could not start host services: " + error);
    await refreshStatus();
    return false;
  }
}
async function stopHost() {
  try {
    await invoke("stop_host");
    renderStatus(false);
    appendLogLocal("Sunshine and Moonlight Web stopped.");
  } catch (error) {
    appendLog("Could not stop host services: " + error);
  }
}
function showSetupDialog() {
  setupNotice.textContent = "";
  setupDialog.showModal();
  setupUsername.focus();
}
function showLoginDialog() {
  loginNotice.textContent = "";
  loginUsername.value = savedUsername || "";
  loginPassword.value = "";
  loginDialog.showModal();
  if (savedUsername) loginPassword.focus();
  else loginUsername.focus();
}
async function handleSetup(event) {
  event.preventDefault();
  const username = setupUsername.value.trim();
  const password = setupPassword.value;
  if (!username || !password) {
    setupNotice.textContent = "Enter a username and password.";
    return;
  }
  if (password !== setupConfirm.value) {
    setupNotice.textContent = "The passwords do not match.";
    setupConfirm.focus();
    return;
  }
  if (password.length < 8) {
    setupNotice.textContent = "Choose a password with at least 8 characters.";
    setupPassword.focus();
    return;
  }

  setupSubmit.disabled = true;
  setupSubmit.textContent = "Setting up…";
  setupNotice.textContent = "Downloading Sunshine privately through Moonlight Universal, then creating your account…";
  const ok = await startHost({ username: username, password: password });
  setupPassword.value = "";
  setupConfirm.value = "";
  if (ok) {
    savedUsername = username;
    setupDialog.close();
    appendLogLocal("Your Moonlight Web account is ready. Keep your username and password for link recovery.");
  } else {
    setupNotice.textContent = "Setup did not finish. Check Activity for the error, then try again.";
  }
  setupSubmit.disabled = false;
  setupSubmit.textContent = "Set up this PC";
}
async function findRemoteLinks(event) {
  event.preventDefault();
  const username = loginUsername.value.trim();
  const password = loginPassword.value;
  if (!username || !password) {
    loginNotice.textContent = "Enter your Moonlight Web username and password.";
    return;
  }

  loginSubmit.disabled = true;
  loginSubmit.textContent = "Checking…";
  loginNotice.textContent = "Checking your login and retrieving the host links…";
  try {
    const result = await invoke("find_remote_links", { username: username, password: password });
    const remote = result.cloudflareUrl;
    if (!remote) throw new Error("The host did not return a Cloudflare link. Make sure the host is running.");
    remoteUrlInput.value = remote;
    remotePanel.hidden = false;
    const network = result.localUrl || "";
    networkUrlInput.value = network;
    localLinkRow.hidden = !network;
    remoteLinkStatus.textContent = "Remote-device link found. It works while Moonlight Universal is running on this PC.";
    savedUsername = username;
    loginDialog.close();
    appendLogLocal("Found your Cloudflare remote-device link.");
  } catch (error) {
    loginNotice.textContent = String(error);
    appendLog("Could not find remote links: " + error);
  } finally {
    loginPassword.value = "";
    loginSubmit.disabled = false;
    loginSubmit.textContent = "Find links";
  }
}
function showPairingDialog() {
  pairingPin.textContent = pairingCode || "Waiting for code…";
  pairingMessage.textContent = pairingCode
    ? "Enter this one-time PIN in Sunshine's local web settings to pair this PC."
    : "A pairing PIN will appear after Moonlight Web starts pairing with Sunshine.";
  pairingDialog.showModal();
}
async function displayPower(action, button, label) {
  button.disabled = true;
  try {
    const message = await invoke(action);
    appendLog(String(message || label));
  } catch (error) {
    appendLog("Could not " + label.toLowerCase() + ": " + error);
  } finally {
    await refreshStatus();
  }
}
async function downloadSunshine() {
  const button = document.querySelector("#download-sunshine");
  const originalLabel = button.textContent;
  button.disabled = true;
  button.textContent = "Downloading…";
  appendLogLocal("Downloading Sunshine directly into Moonlight Universal…");
  try {
    const message = await invoke("download_sunshine");
    appendLogLocal(String(message));
  } catch (error) {
    appendLog("Could not download Sunshine: " + error);
  } finally {
    button.disabled = false;
    button.textContent = originalLabel;
  }
}

async function runCommand() {
  const raw = commandInput.value.trim();
  if (!raw) return;
  const command = raw.toLowerCase();
  commandInput.value = "";
  appendLogLocal("$ " + raw);
  switch (command) {
    case "help": appendLogLocal("Commands: help, start, stop, status, open, links, copy, pair, display-off, display-on, clear."); break;
    case "start": await startHost(null); break;
    case "stop": await stopHost(); break;
    case "status": await refreshStatus(); break;
    case "open": await openUrl(LOCAL_URL); break;
    case "links": showLoginDialog(); break;
    case "copy": await copyText(LOCAL_URL, "the local Moonlight Web address"); break;
    case "pair": showPairingDialog(); break;
    case "display-off": await displayPower("turn_display_off", displayOffButton, "Turn display off"); break;
    case "display-on": await displayPower("wake_display", displayOnButton, "Wake display"); break;
    case "clear": latestLines = ["[Moonlight Universal] Activity log cleared."]; writeLogs(); break;
    default: appendLogLocal("Unknown app command. Type help to see supported commands.");
  }
}

document.querySelector("#copy-local-url").addEventListener("click", () => copyText(LOCAL_URL, "the local Moonlight Web address"));
document.querySelector("#open-local-url").addEventListener("click", () => openUrl(LOCAL_URL));
document.querySelector("#create-remote-link").addEventListener("click", showLoginDialog);
document.querySelector("#copy-remote-url").addEventListener("click", () => copyText(remoteUrlInput.value, "the Cloudflare link"));
document.querySelector("#open-remote-url").addEventListener("click", () => openUrl(remoteUrlInput.value));
document.querySelector("#copy-network-url").addEventListener("click", () => copyText(networkUrlInput.value, "the network link"));
document.querySelector("#open-network-url").addEventListener("click", () => openUrl(networkUrlInput.value));
document.querySelector("#open-sunshine-settings").addEventListener("click", () => openUrl(SUNSHINE_SETTINGS));
document.querySelector("#download-sunshine").addEventListener("click", downloadSunshine);
document.querySelector("#clear-log").addEventListener("click", () => {
  latestLines = ["[Moonlight Universal] Activity log cleared."];
  writeLogs();
});
document.querySelector("#start-button").addEventListener("click", () => startHost(null));
document.querySelector("#stop-button").addEventListener("click", stopHost);
document.querySelector("#pairing-button").addEventListener("click", showPairingDialog);
document.querySelector("#display-off-button").addEventListener("click", () => displayPower("turn_display_off", displayOffButton, "Turn display off"));
document.querySelector("#display-on-button").addEventListener("click", () => displayPower("wake_display", displayOnButton, "Wake display"));
document.querySelector("#close-pairing").addEventListener("click", () => pairingDialog.close());
document.querySelector("#close-login").addEventListener("click", () => {
  loginPassword.value = "";
  loginDialog.close();
});
document.querySelector("#run-command").addEventListener("click", runCommand);
commandInput.addEventListener("keydown", event => { if (event.key === "Enter") runCommand(); });
setupForm.addEventListener("submit", handleSetup);
loginForm.addEventListener("submit", findRemoteLinks);

listen("host-log", event => appendLog(event.payload)).catch(error => appendLog(error));
invoke("start_local_input_monitor").then(message => appendLog(String(message))).catch(error => {
  appendLog("Local keyboard/mouse wake monitoring is unavailable: " + error);
});

async function initialize() {
  try {
    savedUsername = await invoke("get_saved_account");
    if (!savedUsername) {
      appendLogLocal("Choose a Moonlight Web username and password to set up this PC.");
      showSetupDialog();
      return;
    }
    appendLogLocal("Saved Moonlight Web account found for " + savedUsername + ".");
    await startHost(null);
  } catch (error) {
    appendLog("Could not initialize the host: " + error);
    showSetupDialog();
  }
}
writeLogs();
initialize();
window.setInterval(refreshStatus, 1500);