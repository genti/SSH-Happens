# Changelog

Versions follow [SemVer](https://semver.org/). While at 0.x, new features raise the second number
and fixes alone raise the third. Releases are made with `./scripts/release.sh X.Y.Z`; the section
of a version is also the text of its GitHub release.

## Unreleased

## 0.19.1 - 2026-12-25

### Added
- The home page lists the latest vulnerabilities used in attacks (CISA catalogue), each opening its page in the browser. The list is downloaded and read locally; Settings turns it off.
- Right-click in a terminal: copy, paste, search, file transfer, split, reconnect, close.
- A web session can be opened through an SSH session (“Open through”): the router or panel of a far network, without a VPN or tunnels set up by hand (Linux only for now). Versions up to 0.18.0 sharing the same database ignore the choice and load the address from the computer they run on.
- A shell whose connection is lost reconnects by itself, waiting longer each time, for about five minutes; Esc stops it, and Settings turns it off. It does not retry a refused password.
- Health of a folder of hosts (Linux servers): system, uptime, load, memory, disk and pending updates in one table, from “All hosts” in the menu of the folder.
- Search in a terminal, through its whole scrollback: Ctrl+Shift+S or the lens on the pane.
- At startup the application looks on GitHub for a newer version and offers it beside the version number. On Windows, and on Linux when installed from the `.deb`, it downloads it, checks its SHA256 and installs it after a yes; elsewhere it opens the download page. Settings turns the look off.

### Changed
- Menus reorganised: Host acts on what is selected in the list, Session on the open pane (Broadcast is inside it); shorter right-click menus with the rare entries under Advanced; “Telnet” is now “Check ports” and “Available” is “Check reachability”.
- One Settings window (Ctrl+,) for theme, reconnection, update check, auto-lock and clipboard.

### Security
- A web page opened through SSH lets this computer reach only the port of its address (80 and 443 together), not every port of that host.
- “Paste” in the menu of a terminal does not read back a password the application copied; Ctrl+Shift+V still pastes it.

## 0.18.0 - 2026-12-24

### Added
- Web sessions: an `http` or `https` address opens inside the pane. Certificates that cannot be verified are accepted by fingerprint and blocked if they change; cookies and logins are forgotten on closing (Linux; no automatic login yet). Buttons on the pane copy the saved user name and password, to paste in the page.
- Remote copy of the database (connections and profiles) in a folder of your choice, for instance an OpenCloud one: File › Database › Remote copy… and “Sync with remote copy”; in the TUI `sshh --remote <folder>` and `sshh --sync`. You always work on the local database; if both copies changed you choose which one to keep, and the other stays beside it as `.previous`.
- Text selected in a terminal can be pasted with the middle button, there and in other applications (Linux). Programs that use the mouse get the click; Shift pastes anyway.

### Changed
- Changelog in English; GitHub releases show the section of their version.
- Closing by hand a session that is still logged in (the × of a tab or pane, Ctrl+Shift+W) asks first.
- A pane closes by itself when you log out of its session; if the connection is lost it stays, with the reason.

### Security
- A new jump host brought by sync on an existing session now asks for confirmation.
- VPN commands run only after this computer has agreed to them, once for each command: a database that comes from someone else cannot choose what runs here. Profiles you already have ask once.
- The SSH sync no longer writes through a link left beside the shared file on the server.
- Remote copy: a copy is taken only if it carries the seal of your vault, so whoever can write the folder cannot change hosts, keys or commands. It needs a master password, and on another computer it asks for the one of the sender. It no longer writes through a link left in place of `.previous`.
- A web session whose address was changed by sync asks for confirmation before loading it.

### Fixed
- Errors of the SSH sync no longer start with an Italian word.

## 0.17.0 - 2026-12-24

### Changed
- Packages and `--update` now come from GitHub Releases.
- The application is now called **SSH Happens**: package `ssh-happens`, commands `ssh-happens` (GUI) and `sshh` (TUI). The database you already have stays where it is and remains in use. `rsm --update` does not see the new package: install it by hand the first time, and it replaces the old one.
- The line at the top of the home page changes every 8 seconds.
- README in English.
- The top of the left column has a button that hides it, in place of the action search (still on Ctrl+Shift+P and in the Help menu); the same button, beside the tabs, brings it back.
- The application is in English: GUI, TUI, guide, messages and `--update`.
- The port checks in the menu of a session are grouped under “Telnet” (From localhost, From this host).

### Fixed
- Translated the texts still in Italian: the “Connect” entries of the palette, the summary of the CSV preview, the errors of the sync file and of the CSV export.
- Dragging terminals to reorder them no longer scrambles the grid: dropped on the title of another, or with three or more in the same tab, the two swap places.

## 0.16.0 - 2026-12-23

### Added
- Clipboard in the in-app remote desktop: text, images and files. What you copy on your computer leaves only when you paste it over there; files copied over there arrive at once in a temporary folder (at most 500 MB and 1000 entries).

### Changed
- On Linux, RDP sessions open inside the app. The external FreeRDP window stays in the session menu.
- “Available” on a folder checks only the hosts directly in it: subfolders stay closed.
- Home page in two columns: the three actions on the right; on the left the title, the details of the host picked in the list (address, port, user, password to copy without showing it) and the favorites.

## 0.15.0 - 2026-12-23

### Added
- VPN profiles (FortiGate, SonicWall, NetworkManager, WireGuard, custom command) to assign to folders or sessions: opening an unreachable host starts the client in a terminal, where codes are typed, and then the session opens.
- `rsm --update` and `rsm-gui --update`: download the latest published version, check its checksum and install it with `apt` (Debian and derivatives, amd64).

### Changed
- Consistent labels: confirmation buttons say what they will do; “Login profile” and “VPN profile”; “Saved commands” distinct from “Find an action”; several selected sessions can also be moved from the menu.

## 0.14.0 - 2026-12-22

### Added
- Dragging one of the selected sessions moves them all.
- “Available” on a folder, on the selected sessions or on all: a dot beside each host, grey until checked, then green or red.
- Results of commands on several hosts in columns.
- Saved commands: set up in Tools, run on an SSH host from the list, showing only the output.
- The same command on all the SSH hosts of a folder or on the selected ones, with one outcome per host, a filter for problems, grouping of equal answers and copy of the report.

## 0.13.0 - 2026-12-22

### Added
- Port check and ping, from this computer or from an SSH host to a host in the list or typed by hand, without opening a shell.

## 0.12.0 - 2026-12-22

### Added
- Shared folders: a top folder syncs, both ways, with a file on an SSH server. Logins stay local, except the profiles chosen for sharing, with passwords encrypted by a group passphrase.

### Changed
- Redesigned interface: icons in place of emoji, new light and dark themes, more readable sidebar, tabs and dialogs.
- Start screen with the main actions and the favorite sessions.
- Small windows: closing panes and “Stop” for broadcast are always visible, buttons of long forms do not scroll away.

## 0.11.0 - 2026-12-22

### Added
- Help › User guide…: features and shortcuts explained inside the application.

## 0.10.0 - 2026-12-22

### Added
- Tools › KeePass…: browse a `.kdbx` file by group, search, copy user name or password (the clipboard empties itself). Read only; the file is closed again on lock.

## 0.9.0 - 2026-12-22

### Added
- Quick connection (Ctrl+Shift+K or ⚡): IP and protocol, without saving the session.
- Icons in the list for folders, SSH and RDP sessions (files in `crates/gui/ui/public/icons/`).
- **Experimental:** RDP desktop inside a pane (right-click an RDP session › “Open in pane”). Screen, mouse and keyboard; no clipboard or Kerberos. “Connect” still uses the external client.

## 0.8.0 - 2026-12-22

### Added
- Terminals side by side by dragging: a title (or tab) dropped on the edge of a terminal puts it on that side, in the middle swaps the two. A preview shows where it will end up.

### Changed
- With broadcast on, the tabs holding receiving shells are colored too.

## 0.7.0 - 2026-12-22

### Added
- Editing several sessions at once (GUI): Ctrl+click and Shift+click in the list, or right-click on a folder. Credentials, folder, port, jump host and tags; only what you fill in changes, and if one session fails none is changed.

## 0.6.1 - 2026-12-22

### Changed
- With broadcast on, the title bar of each receiving shell turns yellow (or the color of the group).

### Fixed
- The application's own cursors (hand, resize, text): they no longer depend on the system theme, which may not provide them.

## 0.6.0 - 2026-12-22

### Changed
- Broadcast: pick the shells with 📡 in the pane titles (or start a group) and what you type in one reaches all of them, without going through a bar. A strip at the bottom lists the receivers and stops it. Ctrl+Shift+M starts and stops.
- The “one command at a time” line stays in the Broadcast menu › Command bar.

## 0.5.0 - 2026-12-22

### Added
- Folder logo: right-click › Logo › choose a PNG image. It is reduced to 64 pixels and saved in the database (on shares, backups and copies of the folder too).

### Changed
- Buttons and the list keep the arrow pointer, as in desktop applications: with some cursor themes the hand was missing and the terminal filled with “Unable to load pointer”.

## 0.4.0 - 2026-12-22

### Added
- Menu bar with sections and submenus (File, Session, View, Broadcast, Tools, Help).

### Changed
- Command palette and right-click menus follow the same grouping.

### Fixed
- Right-clicking empty areas opened the browser menu with “Reload”, which would have closed all sessions.

## 0.3.0 - 2026-12-22

### Added
- Database location of your choice, a share too (`docs/database.md`).

### Fixed
- “Import CSV” with a Remote Desktop Manager export merged the folders and imported everything as SSH. Wrongly created folders must be deleted before importing again.
- The GUI quit without a message if the database could not be opened.

## 0.2.0 - 2026-12-22

### Added
- Duplication of active sessions: a pane (Ctrl+Shift+T) or a whole tab.
- Broadcast groups: a command sent to several shells at once, or live typing (Ctrl+Shift+M).
- Layouts (grid, columns, rows, main), draggable separators, moving panes between tabs, zoom, gathering all shells.
- Splash screen, provisional logo, version number in the interface.
- SFTP file transfer in GUI and TUI.
- Import from Remote Desktop Manager and full database backup.

### Changed
- Theme revised for contrast and readability; terminal text can be resized.

### Fixed
- High and medium findings of the audit (`docs/AUDIT.md`).

## 0.1.0 - 2026-12-22
First version: SSH and RDP sessions, vault, folders and profiles, CSV, read-only KeePass, GUI and TUI.
