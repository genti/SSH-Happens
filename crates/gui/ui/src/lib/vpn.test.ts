import { describe, expect, it } from "vitest";
import type { Session, Tree } from "./api";
import { noVpns, vpnOf, type VpnEntry } from "./vpn";

const folders = [
  { id: 1, parent_id: null },
  { id: 2, parent_id: 1 },
] as Tree["folders"];
const session = { id: 7, folder_id: 2 } as Session;
const entry = (id: number) => ({ id }) as VpnEntry;

describe("the VPN of a session", () => {
  const vpns = { ...noVpns(), list: [entry(10), entry(11)] };

  it("is none without links", () => {
    expect(vpnOf(vpns, folders, session)).toBeNull();
  });

  it("comes from the nearest folder, unless the session has its own", () => {
    expect(vpnOf({ ...vpns, folders: { 1: 10 } }, folders, session)?.id).toBe(10);
    expect(vpnOf({ ...vpns, folders: { 1: 10, 2: 11 } }, folders, session)?.id).toBe(11);
    expect(vpnOf({ ...vpns, folders: { 2: 11 }, sessions: { 7: 10 } }, folders, session)?.id).toBe(10);
  });
});
