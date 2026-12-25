// The text of the in-app guide. Keep it in step with the README.

export interface Topic {
  title: string;
  lines: string[];
}

export const shortcuts: [string, string][] = [
  ["Ctrl+Shift+P", "search sessions and actions"],
  ["Ctrl+Shift+N", "new session"],
  ["Ctrl+Shift+K", "quick connection (not saved)"],
  ["Ctrl+Shift+F", "search"],
  ["Ctrl+Shift+S", "search in the terminal (Enter older, Shift+Enter newer, Esc closes)"],
  ["Ctrl+Shift+T", "duplicate the connection"],
  ["Ctrl+Shift+D / E", "split right / down"],
  ["Ctrl+Shift+A", "all shells in a grid"],
  ["Ctrl+Shift+arrows", "change pane"],
  ["Ctrl+Shift+Enter", "zoom"],
  ["Ctrl+Shift+R / W", "reconnect / close pane"],
  ["Ctrl+Shift+M", "start or stop broadcast"],
  ["Ctrl+Shift+G", "broadcast groups"],
  ["Ctrl+Shift+B", "show or hide the list"],
  ["Ctrl+Shift+L", "lock the vault"],
  ["Ctrl+,", "settings"],
  ["Ctrl+Tab", "next tab"],
  ["Ctrl + / - / 0", "terminal text"],
  ["F2 / Ctrl+D / Del", "in the list: edit, duplicate, delete"],
];

export const topics: Topic[] = [
  {
    title: "Getting started",
    lines: [
      "“+ Session” and the folder button create entries; double-click or Enter connects.",
      "With no tab open, clicking a session shows its address, user and password: “Copy” puts them on the clipboard, the password without showing it.",
      "Right-click shows an entry's actions (also in the Host menu); drag entries to move them.",
      "Right-click in a terminal for copy, paste, search, split and file transfer. Preferences are in Tools › Settings… (Ctrl+,).",
      "With no tab open and no host picked, the home page lists the vulnerabilities last added to the CISA catalogue of those used in attacks; a click opens the CVE. Settings turns it off.",
      "To update the app, from a terminal: “ssh-happens --update” (or “sshh --update”), then open it again.",
      "The master password protects the saved passwords and cannot be recovered.",
      "Profiles (Profiles, at the top) hold a user and a password or key: assigned to a folder, they apply to what it contains.",
      "At startup the application looks on GitHub for a newer version: the button beside the version number downloads and installs it (Windows and the .deb), or opens the download page. Settings turns this off.",
    ],
  },
  {
    title: "Quick connection",
    lines: [
      "The lightning button, or Ctrl+Shift+K: IP or host name, protocol, optional port and user.",
      "The session is not saved. The server identity you accept is remembered.",
    ],
  },
  {
    title: "Tabs and panes",
    lines: [
      "Drag a terminal's title onto another one in the same tab to swap them: the layout stays.",
      "On a terminal's edge it goes beside it, if the tab has two or it comes from another tab; on + it opens a new tab.",
      "Drag the separators to resize; double-click restores equal sizes.",
      "Selecting text in a terminal copies it for the middle button (Linux); Ctrl+Shift+C copies it to the clipboard. In vim or tmux with the mouse on, hold Shift to paste.",
    ],
  },
  {
    title: "Broadcast",
    lines: [
      "Press the Broadcast button in the title of the panes to include, or Ctrl+Shift+M for all those in the tab.",
      "What you type in one of them, passwords included, reaches all of them, in other tabs too. Their titles and tabs are highlighted.",
      "Stop with “Stop”, Ctrl+Shift+M or by locking the vault.",
    ],
  },
  {
    title: "Several sessions at once",
    lines: [
      "Ctrl+click or Shift+click in the list, then right-click › “Edit N sessions…”.",
      "Dragging one of the selected entries moves all of them to the destination folder.",
      "On a folder: “All hosts” › “Edit all…”. Only what you fill in changes.",
      "“All hosts” › “Health table” in the menu of a folder shows system, uptime, load, memory, disk and pending updates of its Linux servers. It only reads, and needs passwords or keys already saved.",
    ],
  },
  {
    title: "RDP",
    lines: [
      "On Linux “Connect” draws the desktop inside the app: screen, mouse, keyboard and clipboard (text, images, files), without audio, Kerberos or resizing while open.",
      "Files copied on the remote computer arrive on the PC at once (500 MB at most).",
      "Right-click › “Open in external window” uses FreeRDP. On Windows “Connect” uses mstsc.",
      "In the pane, keys go to the remote computer, except those with Ctrl+Shift.",
    ],
  },
  {
    title: "Ending a session",
    lines: [
      "Logging out (exit, Ctrl+D, signing out of a desktop) closes the pane.",
      "Closing a tab or pane while still logged in asks first, then ends the connection. A remote Windows session stays on the server, as when any client disconnects.",
      "If the connection is lost, or could not be opened, the pane stays with the reason: press Enter to try again.",
      "If the connection is lost, the shell reconnects by itself (Enter: now, Esc: stop). It is a new shell: what was running in the old one is not resumed. Settings turns this off.",
    ],
  },
  {
    title: "Web pages",
    lines: [
      "A session with protocol “Web page” opens its address (http or https) inside the pane.",
      "A certificate that cannot be verified is shown once: compare the fingerprint and accept it. If it changes, the page is blocked.",
      "There is no automatic login: the two buttons on the pane copy the saved user name and password, to paste in the page (Ctrl+V or right-click).",
      "Cookies and logins are forgotten when the pane closes. The page cannot reach the application.",
      "While a menu or dialog is open the page is hidden. With the keyboard inside the page, the application's shortcuts do not work.",
      "“Open through” loads the page as an SSH session sees it, for a router or panel of a far network (Linux). Only the server of that address is reached that way: a page that takes files from elsewhere shows without them. While the pane is open, other programs on this computer can reach that same port too (80 and 443 go together).",
    ],
  },
  {
    title: "Port check and ping",
    lines: [
      "Right-click a session › “Check ports” › “From this computer” or “From this host”, or Tools › Port check and ping…",
      "“All hosts” › “Check reachability”, on a folder, turns the dot next to its hosts green or red, grey until checked: ping and session port, from this PC or from its jump host. It updates only when you run it again.",
      "The check starts from this PC or from an SSH host, with its saved credentials: no shell is opened, but the server logs the login.",
      "From a server, “closed or unreachable” also covers an unknown name or no route. TCP only; ping needs a Linux or Unix host.",
    ],
  },
  {
    title: "VPN",
    lines: [
      "Profiles › “+ VPN profile”: choose the type and fill in the fields; the command that will run is shown below.",
      "Right-click a folder or a session › “VPN” to assign it.",
      "Opening a host that does not reply, you confirm the command and answer the client in the terminal (sudo, password, code).",
      "The first time a command runs on this computer you are asked to confirm it, unless you saved it here.",
      "Press “Send saved password” only when the VPN client asks for it, not sudo.",
      "The VPN name at the bottom left reopens the terminal, from which you disconnect.",
    ],
  },
  {
    title: "Saved commands",
    lines: [
      "Tools › Saved commands…: write the commands you use often, with a confirmation if you wish.",
      "Right-click an SSH session › “Run command”: only the output is shown, without opening a shell.",
      "On a folder (or several selected sessions) › “Run command on all hosts”: asks first and shows one outcome per host, subfolders included.",
      "With many hosts the app asks no questions: those without a saved password, or never confirmed, must be connected once by hand.",
      "There is no terminal: a command asking for a password (sudo) or input does not proceed; after 60 seconds the app stops waiting.",
      "They stay in this database, are not synced and are stored unencrypted: do not write passwords in them.",
    ],
  },
  {
    title: "Files and credentials",
    lines: [
      "SFTP: right-click an SSH session › “File transfer (SFTP)…”, or the two-arrows button on the terminal.",
      "Tools › KeePass…: open a .kdbx file, browse, search, copy user name or password. Read only.",
      "A clipboard holding a password is emptied after the time set in Settings.",
    ],
  },
  {
    title: "Shared folders",
    lines: [
      "Right-click a top folder › Sync › Set up: SSH server, file and login profile.",
      "Folders and connections are exchanged both ways. Notes travel unencrypted.",
      "Your logins stay on your computer. For generic ones, tick “Share the login” and choose a group passphrase: passwords travel encrypted, and whoever has the passphrase can read them.",
      "If you assign your own profile to a folder or a machine, yours applies and sync does not touch it.",
      "Sync runs at start-up (the server has 5 seconds) and with “Sync now”. With a password profile it starts after unlocking.",
      "The first time, a new server must be accepted with “Sync now”.",
      "If sync changes a session's address, you are asked to confirm before connecting.",
    ],
  },
  {
    title: "Import, export, keep",
    lines: [
      "File › Import: Remote Desktop Manager, CSV, ~/.ssh/config.",
      "File › Export › CSV: without passwords, unless you ask for them and repeat the master password.",
      "File › Database › Remote copy…: the whole database, profiles too, copied into a folder such as an OpenCloud one. “Sync with remote copy” sends or receives it; if both changed you choose which to keep. The copy is sealed with your vault: an altered one is refused, and on another computer the sender's master password is asked.",
      "File › Database: a backup copy, or a folder of your choice, a network share too.",
    ],
  },
  {
    title: "Security",
    lines: [
      "On the first connection, compare the server fingerprint before accepting it.",
      "If it changes, the connection is blocked. If the change is legitimate: right-click › Credentials › “Forget server identity…”.",
      "Only secrets are encrypted: names, hosts, users and notes stay readable in the database.",
    ],
  },
];
