const { invoke } = window.__TAURI__.core;

const button = document.getElementById("start_stop_button");
const cpsInput = document.getElementById("cps_input");
let running = false;

//cps cap: field snaps back to 35 when you leave it with a higher value
cpsInput.addEventListener("change", () => {
  const v = Number(cpsInput.value);
  if (Number.isFinite(v) && v > 35) cpsInput.value = 35;
});

//start/stop button
button.addEventListener("click", async () => {
  running = !running;
  button.textContent = running ? "Stop" : "Start";
  if (running) {
    //read the fields
    const cps = Math.min(Number(cpsInput.value) || 3, 35);
    //delay: empty = 1000, 0 = instant, garbage = 1000, never negative
    const delayRaw = document.getElementById("delay_input").value.trim();
    let delay = delayRaw === "" ? 1000 : Number(delayRaw);
    if (!Number.isFinite(delay)) delay = 1000;
    delay = Math.max(0, Math.floor(delay));
    const hotkey = document.getElementById("hotkey_input").value.trim();
    //send to rust (rust calls it delay_ms)
    await invoke("start", { cps, delayMs: delay, hotkey });
  } else {
    await invoke("stop");
  }
});

//press-to-record hotkey: click the field, press keys, they get recorded as a
//"+"-joined combo. first keystroke after focus starts fresh; each further key
//appends; duplicates ignored. escape/backspace/delete clears.
const hotkeyInput = document.getElementById("hotkey_input");
//browser key names -> the names rust's parse_key understands
const KEY_ALIASES = {
  control: "ctrl",
  arrowup: "up",
  arrowdown: "down",
  arrowleft: "left",
  arrowright: "right",
  " ": "space",
};

let comboParts = [];
let freshRecording = true;

function refreshCombo() {
  hotkeyInput.value = comboParts.join("+");
}

//refocus = next keystroke starts a new recording
hotkeyInput.addEventListener("focus", () => {
  freshRecording = true;
});

hotkeyInput.addEventListener("keydown", (e) => {
  e.preventDefault();
  //escape/backspace/delete = clear the whole combo
  if (e.key === "Escape" || e.key === "Backspace" || e.key === "Delete") {
    comboParts = [];
    refreshCombo();
    return;
  }
  if (freshRecording) {
    comboParts = [];
    freshRecording = false;
  }
  //add modifiers already held at keydown
  if (e.shiftKey && !comboParts.includes("shift")) comboParts.push("shift");
  if (e.ctrlKey && !comboParts.includes("ctrl")) comboParts.push("ctrl");
  if (e.altKey && !comboParts.includes("alt")) comboParts.push("alt");
  if (e.metaKey && !comboParts.includes("meta")) comboParts.push("meta");
  //add the key itself, normalized, deduped
  let k = e.key.toLowerCase();
  if (KEY_ALIASES[k]) k = KEY_ALIASES[k];
  if (!comboParts.includes(k)) comboParts.push(k);
  refreshCombo();
});