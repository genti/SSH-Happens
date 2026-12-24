/** Seconds before each try, about five minutes in all. */
const waits = [2, 3, 5, 10, 15, 30, 60, 60, 60, 60];

/** `null` once it is time to stop trying. */
export const waitBefore = (tries: number): number | null => waits[tries] ?? null;

export const worthRetrying = (kind: string) => kind === "network";
