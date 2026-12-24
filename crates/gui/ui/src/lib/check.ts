import type { Checked, PortCheck } from "./api";

/** Ready-made lists for the usual questions. */
export const portGroups = [
  { name: "SSH", ports: "22" },
  { name: "Web", ports: "80, 443" },
  { name: "RDP", ports: "3389" },
  { name: "Database", ports: "1433, 1521, 3306, 5432, 27017" },
  { name: "Active Directory", ports: "53, 88, 135, 389, 445, 636" },
];

export function verdict(row: PortCheck): string {
  if (row.state === "open") return "open";
  if (row.state === "closed") return "closed or unreachable";
  if (row.state === "silent") return "no answer (filtered?)";
  return row.message;
}

/** Text to paste in a ticket. */
export function report(title: string, result: Checked): string {
  const lines = result.ping
    ? [`ping: ${result.ping.ok ? "replies" : "no reply"}`, result.ping.output]
    : result.ports.map((row) => `${row.port}: ${verdict(row)} (${row.millis} ms)`);
  return [title, ...lines].join("\n");
}
