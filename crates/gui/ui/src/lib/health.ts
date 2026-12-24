// What the script of `sshh_protocols::health` answered. It comes from a server: only the
// expected forms are taken.

export interface Health {
  os?: string;
  /** Seconds. */
  uptime?: number;
  load?: number;
  cpus?: number;
  /** Percent in use. */
  memory?: number;
  disk?: number;
  updates?: number;
  reboot: boolean;
}

export type Warning = "load" | "memory" | "disk" | "reboot";

const number = (text: string | undefined) => (/^\d+(\.\d+)?$/.test(text ?? "") ? Number(text) : undefined);

function percent(text: string | undefined, used: (total: number, second: number) => number) {
  const [total, second] = (text ?? "").split(" ").map(number);
  if (!total || second === undefined || second > total) return undefined;
  return Math.round((used(total, second) * 100) / total);
}

export function parseHealth(text: string): Health {
  const found = new Map<string, string>();
  for (const line of text.split("\n")) {
    const at = line.indexOf("=");
    if (at > 0) found.set(line.slice(0, at), line.slice(at + 1).trim());
  }
  const health: Health = {
    os: found.get("os")?.slice(0, 60) || undefined,
    uptime: number(found.get("uptime")),
    load: number(found.get("load")),
    cpus: number(found.get("cpus")),
    memory: percent(found.get("mem"), (total, free) => total - free),
    disk: percent(found.get("disk"), (_, used) => used),
    updates: number(found.get("updates")),
    reboot: found.get("reboot") === "1",
  };
  return Object.fromEntries(Object.entries(health).filter(([, v]) => v !== undefined)) as unknown as Health;
}

export function warnings(h: Health): Warning[] {
  const found: Warning[] = [];
  if (h.load !== undefined && h.cpus && h.load > h.cpus) found.push("load");
  if (h.memory !== undefined && h.memory >= 90) found.push("memory");
  if (h.disk !== undefined && h.disk >= 90) found.push("disk");
  if (h.reboot) found.push("reboot");
  return found;
}

export function duration(seconds: number): string {
  if (seconds >= 86400) return `${Math.floor(seconds / 86400)} d`;
  if (seconds >= 3600) return `${Math.floor(seconds / 3600)} h`;
  return `${Math.floor(seconds / 60)} min`;
}
