/** What to ask before closing panes by hand; `null` when none of them is logged in. */
export function closeQuestion(open: string[]): string | null {
  if (!open.length) return null;
  const names = open.map((name) => `“${name}”`).join(", ");
  const what = open.length === 1 ? names : `${open.length} sessions (${names})`;
  return `You are still logged in to ${what}. Closing logs you out.`;
}
