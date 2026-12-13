const invoke = window.__TAURI__.core.invoke;
const listen = window.__TAURI__.event.listen;
const DEFAULT_WORKER = "https://moonlight-universal-rendezvous.humming6ird-9.workers.dev";
const PUBLIC_PAGE = "https://hummingbird-9.github.io/Moonlight-Universal/";
const LOCAL_PAGE = "http://127.0.0.1:8080";

const startButton = document.querySelector("#start-button");
const stopButton = document.querySelector("#stop-button");
const statusChip = document.querySelector("#status-chip");
const statusLabel = document.querySelector("#status-label");
const workerInput = document.querySelector("#worker-url");
const logOutput = document.querySelector("#log");
const aboutDialog = document.querySelector("#about-dialog");

function appendLog(message) {
  const time = new Date().toLocaleTimeString();
  const line = `[${time}] ${String(message)}`;
  const existing = logOutput.textContent.trim();
  logOutput.textContent = existing ? `${existing}\n${line}` : line;
  const lines = logOutput.textContent.split("\n");
  if (lines.length > 250) logOutput.textContent = lines.slice(-250).join("\n");
  logOutput.scrollTop = logOutput.scrollHeight;
}

function renderStatus(running) {
  statusChip.classList.toggle("running", running);
  statusChip.classList.toggle("stopped", !running);
  statusLabel.textContent = running ? "Host running" : "Host stopped";
  startButton.disabled = running;
  stopButton.disabled = !running;
}

async function refreshStatus() {
  try {
    const status = await invoke("host_status");
    renderStatus(status.running);
  } catch (error) {
    appendLog(`Could not read host status: ${error}`);
  }
}

startButton.addEventListener("click", async () => {
  const workerUrl = workerInput.value.trim();
  if (!workerUrl) {
    appendLog("Enter the Rendezvous service URL first.");
    workerInput.focus();
    return;
  }
  startButton.disabled = true;
  startButton.textContent = "Starting…";
  appendLog("Starting Sunshine, Moonlight Web, and the host connection…");
  try {
    await invoke("start_host", { workerUrl });
    renderStatus(true);
  } catch (error) {
    appendLog(`Could not start host: ${error}`);
    await refreshStatus();
  } finally {
    startButton.textContent = "Start Host";
  }
});

stopButton.addEventListener("click", async () => {
  stopButton.disabled = true;
  appendLog("Stopping host services…");
  try {
    await invoke("stop_host");
    renderStatus(false);
    appendLog("Host stopped.");
  } catch (error) {
    appendLog(`Could not stop host: ${error}`);
    await refreshStatus();
  }
});

document.querySelectorAll("[data-open]").forEach((button) => {
  button.addEventListener("click", async () => {
    const url = button.dataset.open === "local" ? LOCAL_PAGE : PUBLIC_PAGE;
    try {
      await invoke("open_url", { url });
    } catch (error) {
      appendLog(`Could not open page: ${error}`);
    }
  });
});

document.querySelector("#about-button").addEventListener("click", () => aboutDialog.showModal());
document.querySelector("#close-about").addEventListener("click", () => aboutDialog.close());
aboutDialog.addEventListener("click", (event) => {
  if (event.target === aboutDialog) aboutDialog.close();
});

document.querySelector("#clear-log").addEventListener("click", () => {
  logOutput.textContent = "Activity log cleared.";
});

listen("host-log", (event) => appendLog(event.payload)).catch((error) => appendLog(error));
invoke("get_worker_url").then((url) => {
  workerInput.value = url || DEFAULT_WORKER;
}).catch(() => {
  workerInput.value = DEFAULT_WORKER;
});
refreshStatus();
window.setInterval(refreshStatus, 1500);
