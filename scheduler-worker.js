// Dedicated timer worker for Geno-1's lookahead audio scheduler.
// Running setInterval off the main thread avoids background-tab throttling.
let timer = null;

self.onmessage = (event) => {
  const data = event.data || {};
  if (data.cmd === "start") {
    if (timer !== null) clearInterval(timer);
    const intervalMs = Math.max(10, Number(data.intervalMs) || 25);
    timer = setInterval(() => self.postMessage("tick"), intervalMs);
  } else if (data.cmd === "stop") {
    if (timer !== null) {
      clearInterval(timer);
      timer = null;
    }
  }
};
