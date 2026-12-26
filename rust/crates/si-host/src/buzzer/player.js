"use strict";

const button = document.getElementById("buzzer");
const player = document.getElementById("player");
const status = document.getElementById("status");
let token = "";
let epoch = "";
let submittedEpoch = "";
let polling = true;
let inFlight = false;
let armed = false;
const fragment = location.hash.slice(1);
try {
  if (/^[0-9a-f]{64}$/.test(fragment)) {
    token = fragment;
    sessionStorage.setItem("si-buzzer-capability", token);
    history.replaceState(null, "", "/");
  } else {
    token = sessionStorage.getItem("si-buzzer-capability") || "";
  }
} catch (_) {
  // A browser with session storage disabled can still use the invite for this page.
}

function setStatus(text) {
  status.textContent = text;
}

function updateButton() {
  button.disabled = !armed || !epoch || submittedEpoch === epoch || inFlight;
}

function request(path, options = {}) {
  const controller = new AbortController();
  const timeout = setTimeout(() => controller.abort(), 2000);
  return fetch(path, {
    ...options,
    headers: { Authorization: "Bearer " + token, ...(options.headers || {}) },
    cache: "no-store",
    credentials: "omit",
    signal: controller.signal,
  }).then(async response => ({ status: response.status, text: await response.text() }))
    .finally(() => clearTimeout(timeout));
}

async function poll() {
  if (!polling) return;
  try {
    const response = await request("/state");
    if (response.status === 401) {
      armed = false;
      polling = false;
      player.textContent = "Not registered";
      setStatus("Ask the host for a new player link.");
      return;
    }
    if (response.status !== 200) throw new Error("state unavailable");
    const [nextEpoch, phase, winningSlot, winningName, name, slot] = response.text.split("\n");
    if (!/^\d+$/.test(nextEpoch) || !["won", "armed", "closed"].includes(phase)) {
      throw new Error("invalid state");
    }
    epoch = nextEpoch; // Keep u64 epochs as strings, not JavaScript numbers.
    player.textContent = name;
    armed = phase === "armed";
    if (phase === "won") {
      setStatus(winningSlot === slot ? "You're first! Wait for the host." : winningName + " buzzed first.");
    } else if (armed) {
      setStatus(submittedEpoch === epoch ? "Button sent. Waiting for the host…" : "Go! Press the button.");
    } else {
      setStatus("Waiting for the host to open the button.");
    }
  } catch (_) {
    armed = false;
    setStatus("Connection lost. Reconnecting…");
  } finally {
    updateButton();
    if (polling) setTimeout(poll, 350);
  }
}

button.addEventListener("click", async () => {
  if (!armed || !epoch || submittedEpoch === epoch || inFlight) return;
  const sentEpoch = epoch;
  submittedEpoch = sentEpoch;
  inFlight = true;
  updateButton();
  setStatus("Sending…");
  try {
    const response = await request("/press", {
      method: "POST",
      headers: { "X-Buzzer-Epoch": sentEpoch },
    });
    if (epoch === sentEpoch) {
      if (response.text === "accepted") setStatus("You're first! Wait for the host.");
      else if (response.status === 409) setStatus("Button closed. Waiting for the host.");
      else if (response.status === 401) setStatus("Ask the host for a new player link.");
      else throw new Error("press unavailable");
    }
  } catch (_) {
    // The host may have received this press; never silently resend it.
    if (epoch === sentEpoch) {
      setStatus("Delivery uncertain. Reconnecting…");
      // A manual retry in the same epoch is safe: the server rejects duplicates.
      submittedEpoch = "";
      armed = false;
    }
  } finally {
    inFlight = false;
    updateButton();
  }
});

if (/^[0-9a-f]{64}$/.test(token)) poll();
else {
  player.textContent = "Not registered";
  setStatus("Open the personal link from the host on this device.");
}
