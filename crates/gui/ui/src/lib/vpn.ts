// VPN profiles: which one a session takes, and the hints for writing one.
import type { Id, Session, Tree } from "./api";

export type VpnKind = "openfortivpn" | "netextender" | "networkmanager" | "wireguard" | "custom";

export interface Vpn {
  id: Id;
  name: string;
  kind: VpnKind;
  target: string;
  options: string;
  command: string;
  down: string;
  probe: string;
  profile_id: Id | null;
}

export interface VpnEntry extends Vpn {
  commands: { up: string; down: string };
}

export interface Vpns {
  list: VpnEntry[];
  folders: Record<Id, Id>;
  sessions: Record<Id, Id>;
}

export const noVpns = (): Vpns => ({ list: [], folders: {}, sessions: {} });

export const blankVpn = (): Vpn => ({
  id: 0,
  name: "",
  kind: "openfortivpn",
  target: "",
  options: "",
  command: "",
  down: "",
  probe: "",
  profile_id: null,
});

/** The session's own VPN, or the one of its nearest folder. */
export function vpnOf(vpns: Vpns, folders: Tree["folders"], session: Session): VpnEntry | null {
  let id: Id | undefined = vpns.sessions[session.id];
  let folder = session.folder_id;
  for (let steps = 0; id === undefined && folder !== null && steps <= folders.length; steps++) {
    id = vpns.folders[folder];
    folder = folders.find((f) => f.id === folder)?.parent_id ?? null;
  }
  return vpns.list.find((v) => v.id === id) ?? null;
}

interface Kind {
  label: string;
  target: string;
  example: string;
  options: string;
  hints: string[];
}

export const kinds: Record<VpnKind, Kind> = {
  openfortivpn: {
    label: "FortiGate (openfortivpn)",
    target: "Server and port",
    example: "vpn.example.com:443",
    options: "--trusted-cert …  --realm …  --saml-login",
    hints: [
      "Needs “sudo apt install openfortivpn”. The terminal asks for the sudo password first, then the VPN password and the code.",
      "Browser login (SAML): add --saml-login and open https://<server>/remote/saml/start?redirect=1.",
      "If it reports an unknown certificate, check the fingerprint with whoever runs the firewall before adding --trusted-cert.",
      "Closing the client disconnects: no command is needed.",
    ],
  },
  netextender: {
    label: "SonicWall (NetExtender, nxcli)",
    target: "nxcli profile name",
    example: "office",
    options: "",
    hints: [
      "Needs NetExtender 10.3 or later. Create the profile once from a terminal: nxcli connection add office --server host:4433 --username user --domain domain",
      "Command taken from the documentation, not yet tried against a SonicWall: check it on your client.",
    ],
  },
  networkmanager: {
    label: "NetworkManager (OpenVPN and others)",
    target: "Connection name",
    example: "office",
    options: "",
    hints: [
      "The name is the one shown by “nmcli connection show”. Import an .ovpn file with: nmcli connection import type openvpn file office.ovpn",
      "--ask prompts in the terminal for the password and code that are not saved.",
    ],
  },
  wireguard: {
    label: "WireGuard (wg-quick)",
    target: "Interface or .conf file",
    example: "wg0",
    options: "",
    hints: [
      "Needs “sudo apt install wireguard-tools”. “wg0” uses /etc/wireguard/wg0.conf.",
      "No codes are asked: only the sudo password. It stays up until you disconnect it.",
    ],
  },
  custom: {
    label: "Custom command",
    target: "",
    example: "",
    options: "",
    hints: [
      "Write the full command. It does not go through a shell: no |, && or variables (for those, write a script and name it).",
      "If the client keeps running, closing it disconnects; otherwise give the command to disconnect.",
    ],
  },
};
