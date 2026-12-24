// The line at the top of the home page, a different one every little while.

export const mottos = [
  "Where are we making trouble today?",
  "Which server wakes up nervous today?",
  "It's probably DNS. Where shall we check?",
  "Read the command twice, then pick a host.",
  "What could possibly go wrong?",
  "Friday deploy? Bold choice.",
  "Nobody touched anything. Let's see where.",
  "There's no place like 127.0.0.1.",
  "Have you tried turning it off and on again?",
  "Another day, another rm you should not run.",
];

/** A random one among those that are not `current`. */
export function nextMotto(current: number, random: () => number = Math.random): number {
  const step = 1 + Math.floor(random() * (mottos.length - 1));
  return (current + step) % mottos.length;
}
