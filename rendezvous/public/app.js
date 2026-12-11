(() => {
  "use strict";

  const STORAGE_KEY = "moonlight-universal.pending-connection.v1";
  const form = document.getElementById("join-form");
  const codeInput = document.getElementById("code");
  const nameInput = document.getElementById("display-name");
  const joinButton = document.getElementById("join-button");
  const requestPanel = document.getElementById("request-panel");
  const statusDot = document.getElementById("status-dot");
  const statusTitle = document.getElementById("status-title");
  const statusMessage = document.getElementById("status-message");
  const requestExpiry = document.getElementById("request-expiry");
  const cancelButton = document.getElementById("cancel-button");
  const notice = document.getElementById("notice");

  let activeRequest = null;
  let pollTimer = null;
  let pollInProgress = false;

  function setNotice(message, isError) {
    notice.textContent = message || "";
    notice.classList.toggle("error", Boolean(isError));
  }

  function setStatus(kind, title, message) {
    statusDot.className = "status-dot " + kind;
    statusTitle.textContent = title;
    statusMessage.textContent = message;
  }

  function setBusy(busy) {
    joinButton.disabled = busy;
    joinButton.textContent = busy ? "Sending request…" : "Request connection";
  }

  async function api(path, options) {
    const response = await fetch(path, {
      cache: "no-store",
      ...options,
      headers: {
        "Content-Type": "application/json",
        ...(options && options.headers ? options.headers : {})
      }
    });
    let data = {};
    try {
      data = await response.json();
    } catch (_) {
      data = {};
    }
    if (!response.ok) {
      throw new Error(data.error || ("Request failed (" + response.status + ")."));
    }
    return data;
  }

  function saveRequest(request) {
    activeRequest = request;
    sessionStorage.setItem(STORAGE_KEY, JSON.stringify(request));
  }

  function clearRequest() {
    activeRequest = null;
    sessionStorage.removeItem(STORAGE_KEY);
    if (pollTimer !== null) {
      clearTimeout(pollTimer);
      pollTimer = null;
    }
    requestPanel.hidden = true;
    form.hidden = false;
    setBusy(false);
  }

  function showRequest() {
    form.hidden = true;
    requestPanel.hidden = false;
    cancelButton.hidden = false;
  }

  function formatTime(timestamp) {
    return new Date(timestamp).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  }

  async function pollStatus() {
    if (!activeRequest || pollInProgress) return;
    pollInProgress = true;
    try {
      const request = activeRequest;
      const result = await api(
        "/v1/hosts/" + encodeURIComponent(request.hostId) +
          "/connections/" + encodeURIComponent(request.requestId),
        { method: "GET", headers: { Authorization: "Bearer " + request.browserToken } }
      );

      if (!activeRequest || activeRequest.requestId !== request.requestId) return;

      if (result.status === "pending") {
        setStatus("pending", "Waiting for approval", "The host owner needs to approve this request on their PC.");
        requestExpiry.textContent = "This request expires at " + formatTime(result.expiresAt) + ".";
        pollTimer = setTimeout(pollStatus, 2000);
      } else if (result.status === "approved") {
        setStatus("approved", "The host approved your request", "Approval confirmed. Opening the secure Moonlight Web session…");
        requestExpiry.textContent = "Your approved session expires at " + formatTime(result.expiresAt) + ".";
        cancelButton.hidden = true;
        sessionStorage.removeItem(STORAGE_KEY);
        activeRequest = null;
        const sessionUrl =
          "/session/" + encodeURIComponent(request.hostId) +
          "/" + encodeURIComponent(request.requestId) + "/proxy/";
        window.setTimeout(() => window.location.assign(sessionUrl), 350);
      } else if (result.status === "denied") {
        setStatus("denied", "The host declined the request", "No connection was opened. You can ask the owner for a new code.");
        requestExpiry.textContent = "";
        cancelButton.hidden = true;
        sessionStorage.removeItem(STORAGE_KEY);
        activeRequest = null;
      } else {
        setStatus("expired", "This request is no longer active", "The request expired or was cancelled. Ask the host for a new code.");
        requestExpiry.textContent = "";
        cancelButton.hidden = true;
        sessionStorage.removeItem(STORAGE_KEY);
        activeRequest = null;
      }
    } catch (error) {
      setStatus("pending", "Connection check failed", error.message || "Could not reach the rendezvous service. Retrying…");
      pollTimer = setTimeout(pollStatus, 4000);
    } finally {
      pollInProgress = false;
    }
  }

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (activeRequest) return;

    const code = codeInput.value.toUpperCase().replace(/[\s-]/g, "");
    if (!/^[A-HJ-NP-Z2-9]{10}$/.test(code)) {
      setNotice("Enter the 10-character code shown by the host.", true);
      codeInput.focus();
      return;
    }

    setNotice("");
    setBusy(true);
    try {
      const result = await api("/v1/connections", {
        method: "POST",
        body: JSON.stringify({
          code,
          displayName: nameInput.value.trim()
        })
      });

      const request = {
        hostId: result.hostId,
        requestId: result.requestId,
        browserToken: result.browserToken
      };
      saveRequest(request);
      setStatus("pending", "Waiting for approval", "Your request was sent. The host owner must approve it on their PC.");
      requestExpiry.textContent = "This request expires at " + formatTime(result.expiresAt) + ".";
      showRequest();
      pollTimer = setTimeout(pollStatus, 1000);
    } catch (error) {
      setNotice(error.message || "Could not send the connection request.", true);
    } finally {
      setBusy(false);
    }
  });

  cancelButton.addEventListener("click", async () => {
    const request = activeRequest;
    if (!request) {
      clearRequest();
      return;
    }

    cancelButton.disabled = true;
    try {
      await api(
        "/v1/hosts/" + encodeURIComponent(request.hostId) +
          "/connections/" + encodeURIComponent(request.requestId) + "/cancel",
        {
          method: "POST",
          headers: { Authorization: "Bearer " + request.browserToken },
          body: "{}"
        }
      );
    } catch (_) {
      // The request may already have expired or been decided. Clear the local pending view either way.
    } finally {
      cancelButton.disabled = false;
      clearRequest();
      setNotice("Connection request cancelled.");
    }
  });

  try {
    const saved = JSON.parse(sessionStorage.getItem(STORAGE_KEY) || "null");
    if (saved && saved.hostId && saved.requestId && saved.browserToken) {
      saveRequest(saved);
      setStatus("pending", "Restoring your request", "Checking whether the host has approved it…");
      showRequest();
      pollTimer = setTimeout(pollStatus, 0);
    }
  } catch (_) {
    sessionStorage.removeItem(STORAGE_KEY);
  }

  codeInput.addEventListener("input", () => {
    const cursor = codeInput.selectionStart;
    codeInput.value = codeInput.value.toUpperCase().replace(/[^A-HJ-NP-Z2-9\s-]/g, "").slice(0, 12);
    if (cursor !== null) codeInput.setSelectionRange(cursor, cursor);
  });
})();
