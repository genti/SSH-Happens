// The loading screen is plain markup in index.html, so it shows before any script runs.

/** Long enough to be seen as a screen rather than a flash. */
const MINIMUM_MS = 900;

/** Says what is being waited for. */
export function splashText(text: string) {
  const splash = document.getElementById("splash");
  if (!splash) return;
  let line = splash.querySelector("p");
  if (!line) splash.append((line = document.createElement("p")));
  line.textContent = text;
}

export function hideSplash() {
  const splash = document.getElementById("splash");
  if (!splash) return;
  setTimeout(
    () => {
      splash.classList.add("done");
      setTimeout(() => splash.remove(), 300);
    },
    Math.max(0, MINIMUM_MS - performance.now()),
  );
}
