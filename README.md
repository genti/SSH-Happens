# SSH Happens

SSH and RDP connection manager, with a desktop GUI (`ssh-happens`) and a TUI (`sshh`) on the same data.

**[Download](https://github.com/genti/SSH-Happens/releases)** · [Features](#features) ·
[Usage](#usage) · [Security](#security) · [Changelog](CHANGELOG.md)

## Download

Get the latest version from **[Releases](https://github.com/genti/SSH-Happens/releases)**.

| System | File | Install |
|---|---|---|
| Debian, Ubuntu, Pop!_OS (64-bit) | `.deb` | `sudo apt install ./<file>.deb` |
| Other Linux | `.AppImage` (GUI only) | `chmod +x <file>.AppImage`, then run it |
| Windows 10/11 | `-setup.exe` | double-click; SmartScreen: “More info” › “Run anyway” |
| macOS | `.dmg` | drag to Applications; if blocked: `xattr -dr com.apple.quarantine "/Applications/SSH Happens.app"` |

The packages are **not signed**, hence the warnings on Windows and macOS.

Tried on Linux. The **Windows and macOS** packages are built by the CI but **have not been tried
yet**. RDP is tested only against an xrdp server, not a real Windows one. Details (in Italian):
[`docs/ROADMAP.md`](docs/ROADMAP.md).

![Several SSH shells side by side](docs/screenshots/terminals.png)

| Home page | Command palette |
|---|---|
| ![Home page with the details of a session](docs/screenshots/home.png) | ![Command palette](docs/screenshots/palette.png) |
| **Password generator** | **CSV import** |
| ![Password generator](docs/screenshots/generator.png) | ![CSV import preview](docs/screenshots/csv-import.png) |

## Features

- The home page shows the latest vulnerabilities used in attacks (CISA catalogue).
- A lost connection is opened again by itself, and a folder of Linux servers has a health table.
- Web sessions: a page (router, NAS, admin panel) opens in a pane beside the shells.
- Several shells at once: resizable panes in a grid, duplication, broadcast groups (GUI only).
- SSH and RDP sessions in nested folders, with tags, notes, favorites and fuzzy search.
- Profiles (user, domain, password or key) inherited from folders, with overrides.
- Encrypted vault (Argon2id, XChaCha20-Poly1305), auto-lock, clipboard clearing.
- SSH: password, keys, ssh-agent, jump hosts, port forwarding, `~/.ssh/config` import.
- RDP: remote desktop inside the app on Linux, or with the system client (FreeRDP, mstsc).
- Port and ping tests from this computer or from an SSH host; saved commands on one or many hosts.
- File transfer on SSH sessions (SFTP), from GUI and TUI.
- CSV import and export ([format](docs/csv.md)), password and passphrase generator.
- Import from [Remote Desktop Manager](docs/rdm.md) with folders and credentials.
- Full database backup.
- Database in a folder of your choice, [on a network share](docs/database.md) too.
- A copy of the whole database in a cloud folder (OpenCloud…), sent and received on request.
- Folders shared between computers through a file on an SSH server.
- VPN profiles that bring the VPN up when a host needs it.
- KeePass, **read only**: file browser, and linking an entry to a session or profile.
- Quick connection, without saving the session.

## Building from source

On Linux you need stable Rust (rustup), Node 26 and:

    sudo apt install build-essential cmake libwebkit2gtk-4.1-dev libxdo-dev libssl-dev \
      libayatana-appindicator3-dev librsvg2-dev freerdp3-x11

    ./scripts/package.sh
    sudo apt install ./target/release/bundle/deb/*.deb

The `.deb` installs `ssh-happens` (GUI) and `sshh` (TUI), and `sshh --update` (or
`ssh-happens --update`) installs the latest published version, asking for the `sudo` password. The GUI also looks
for one at startup and offers to install it (Help › Check at startup turns this off). `target/release/bundle/appimage/` holds the AppImage
(GUI only). TUI only: `cargo build --release -p sshh-tui`.

## Usage

On first run you choose the master password (at least 10 characters). **It cannot be recovered.**

Data: `~/.local/share/ssh-happens/ssh-happens.sqlite`, or the file given by `SSHH_DB`. If you come
from Remote Sessions Manager (the former name), the database you already have stays in use.
Only secrets are encrypted: names, hosts, users and notes stay readable in the database.

### GUI

Double-click or Enter connects, right-click shows the other actions, drag to move. Every function
is in the menu bar; **Help › User guide…** summarizes them. A folder can have a PNG logo
(right-click › Logo), shown in the GUI.

| Keys | Action |
|---|---|
| Ctrl+Shift+P | command palette (every function) |
| Ctrl+Shift+N | new session |
| Ctrl+Shift+K | quick connection |
| Ctrl+Shift+F | search |
| Ctrl+Shift+D / E | split right / down |
| Ctrl+Tab | next tab |
| Ctrl+Shift+T | duplicate the active session |
| Ctrl+Shift+A | gather all shells in a grid |
| Ctrl+Shift+M / G | broadcast, groups |
| Ctrl+Shift+arrows / Enter | change pane, zoom |
| Ctrl+Shift+B | show or hide the list |
| Ctrl + / - / 0 | terminal text size |
| Ctrl+Shift+L | lock the vault |

**Panes**: drag a terminal's title onto another one in the same tab to swap them; the layout
stays. On an edge it goes beside it, if the tab has two or it comes from another tab. On a tab it
moves there, on **+** it opens a new one. Drag the separators to resize; double-click restores
equal sizes.

**Broadcast**: press the Broadcast button in the title of the panes to include (or Ctrl+Shift+M
for all shells of the tab, or “Broadcast” on a group): what you type in one of them, passwords
included, reaches all of them, even in other tabs. The strip at the bottom lists them; stop with
“Stop”, Ctrl+Shift+M or by locking the vault. To send a single line without it: Session menu › Broadcast ›
Command bar.

**Port check and ping**: right-click a session, “Check ports” › “From this computer” or “From this host”,
or Tools › Port check and ping. From an SSH host, ports are tried through a forwarding channel,
without a shell; ping needs a Linux or Unix host. TCP only.

**Saved commands**: Tools › Saved commands, then right-click an SSH session › “Run command”. Only
the output is shown, without opening a shell. On a folder it runs on all its hosts, with one
outcome each. There is no terminal: no password prompts or input. They stay in the local
database, unencrypted, and are not synced.

**Quick connection** (lightning button or Ctrl+Shift+K): IP or host name and protocol; nothing is
saved but the server identity you accept.

**Icons**: the default ones are in `crates/gui/ui/public/icons/` (`folder.svg`, `ssh.svg`,
`rdp.svg`); replace the files and rebuild to change them.

**KeePass** (Tools › KeePass…): open a `.kdbx` file, browse and search, copy user name or
password. The file is only read and is closed when you lock the application.

**Shared folders**: right-click a top folder › “Sync”. Give an SSH server, a file and a login
profile (preferably with a key or agent); whoever uses the same file sees the same connections.
Logins stay private, except the profiles you tick to share: their passwords travel encrypted with
a group passphrase. Sync runs at start-up and with “Sync now”; it is set up in the GUI only.
Details: [`docs/adr/0004-sync.md`](docs/adr/0004-sync.md).

**On several computers**: File › Database › Remote copy… picks a folder, for instance an OpenCloud
one; “Sync with remote copy” then sends or receives the whole database, profiles and passwords
included. You always work on the local database. If only one side changed, the sync goes that way;
if both did, nothing is touched until you choose which to keep (they are **not merged**). A copy is
sealed with your vault and an altered one is refused, so a master password is required. The
copy you do not keep stays beside it as `.previous`. On a new computer, choose the folder and sync. Passwords are
encrypted with the master password; names, hosts, users and notes are not.
[Details](docs/database.md) (in Italian).

**Web pages**: a session with protocol “Web page” opens its `http` or `https` address inside the
pane. A certificate that cannot be verified (self-signed, say) is shown once, to accept by its
fingerprint; if it changes, the page is blocked. The page cannot reach the application, and its
cookies are forgotten when the pane closes. There is no automatic login yet: two buttons on the pane
copy the saved user name and password, to paste in the page. While a menu or dialog
is open the page is hidden, and with the keyboard inside it the application shortcuts do not work.
With “Open through” the page is loaded as an SSH session sees it (router or panel of a far
network, Linux only). Tried on Linux only. In the TUI web sessions can be edited but not opened.

**Several sessions at once**: Ctrl+click or Shift+click in the list (Ctrl+Space and Shift+arrows
from the keyboard), then right-click › “Edit N sessions…”; on a folder, “Edit all its sessions…”.
Only what you fill in changes.

**RDP**: on Linux “Connect” draws the desktop inside the app, with screen, mouse, keyboard and
clipboard (text, images, files); no audio, Kerberos or resizing while open. For those,
right-click › “Open in external window” (FreeRDP). On Windows “Connect” uses mstsc, and “Open in
pane (experimental)” draws it inside the app.

**Files**: right-click an SSH session, “File transfer (SFTP)…”, or the two-arrows button on the
terminal.

### TUI

`?` shows the help.

| Keys | Action |
|---|---|
| j/k, gg/G, h/l | move, top/bottom, close/open |
| Enter, / | connect, search |
| a, A, e, d, y, m | new session, new folder, edit, delete, duplicate, move |
| p, P, K | profiles, generator, link KeePass |
| H, I, X, R | import ssh config, import CSV, export CSV, import from RDM |
| T, B | file transfer (`help` lists the commands), backup |
| u, L, M, S, q | unlock, lock, master password, settings, quit |

The remote copy works from the command line: `sshh --remote <folder>`, `sshh --sync`
(`--keep local|remote` when both changed), `sshh --remote-off`.

During an SSH session the terminal belongs to the server: close the shell to go back to the list.
RDP from the TUI opens the graphical client; without a display you are told. Quick connection,
KeePass browser, in-pane RDP and broadcast are in the GUI only.

## VPN

In **Profiles** › **+ VPN profile** choose the type, fill in the fields and see the resulting
command; user and password come from a login profile. Assign the VPN by right-clicking a folder
(it applies to everything in it) or a session. Opening a host that does not reply, the app shows
the command and, once confirmed, runs it in a terminal: answer `sudo` and the code there. When the
host replies, the session opens. The clients must be installed (`openfortivpn`, NetExtender,
`nmcli`, `wg-quick`).

## Backup and restore

“Backup” (TUI: `B`) writes a full copy, secrets encrypted. To restore it, close the application
and put it in place of `ssh-happens.sqlite`, or of `rsm.sqlite` if the database comes from Remote
Sessions Manager (remove the matching `-wal` and `-shm` files too), or point `SSHH_DB` at it. The
master password is the one in use when the backup was made.

## Security

- SSH host keys and RDP certificates: confirmed on first access, blocked if they change. If the
  change is legitimate, “Forget server identity” (TUI: `F`).
- On Windows mstsc asks for the password and handles certificates itself: the application checks
  only before starting it.
- CSV export holds no passwords, unless explicitly chosen and the master password repeated.

## Development

    cargo install cargo-audit --locked
    ./scripts/check.sh       # lint, tests, audit (frontend and Rust)
    ./scripts/test-ssh.sh    # SSH against a server in Docker
    ./scripts/test-rdp.sh    # RDP against xrdp in Docker (needs xvfb too)
