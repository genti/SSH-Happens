# AGENTS.md

**SSH Happens**: gestore di sessioni SSH e RDP, con GUI desktop (`sshh-gui`) e TUI
(`sshh`) sugli stessi dati. Piattaforme: Linux, Windows e macOS.
Finora provato **solo su Linux**; per Windows e macOS la CI compila i pacchetti, mai provati.

Prima di iniziare leggi `docs/ROADMAP.md` (stato, cosa è provato e cosa no, limiti) e `docs/adr/`
(decisioni). Si risponde in italiano; applicazione, documentazione, codice e identificatori sono in inglese
(la documentazione scritta finora in italiano è in traduzione).

## Architettura

| Crate | Contenuto |
|---|---|
| `crates/core` | modello dati (SQLite), vault, cartelle, profili, import/export, RDM, generatore, KeePass |
| `crates/protocols` | SSH, jump host, forwarding, SFTP, RDP (client esterno e IronRDP), `Plan` |
| `crates/gui` | Tauri 2 (`src/`) e Svelte 5 + xterm.js (`ui/`). Solo presentazione |
| `crates/tui` | ratatui. Solo presentazione |

- Nessuna logica duplicata tra `gui` e `tui`: va in `core` o `protocols`.
- SQL e crittografia stanno in `core`.
- `Plan` legge dal database tutto ciò che serve **prima** di usare la rete: non si tiene il
  lock del database durante un `await`.
- Comandi Tauri: scritti in `crates/gui/src/*.rs` e registrati in `main.rs`. Errori al frontend
  come `Failure { kind, message }`; il `kind` guida la reazione (sblocco, KeePass, host key).
- Frontend: stato in `ui/src/lib/store.svelte.ts`, azioni in `lib/actions.ts`, menu in
  `App.svelte` (`lib/menu.ts`), testo della guida in `lib/help.ts`. La logica testabile sta in
  `lib/*.ts` con il suo `*.test.ts`.

Dati dell'utente: `~/.local/share/ssh-happens/ssh-happens.sqlite` (o `SSHH_DB`, o il percorso
scelto in File › Database). I segreti sono cifrati, il resto no (ADR 0002).

## Comandi

    . ~/.cargo/env; export PATH=$HOME/.local/node/bin:$PATH    # se non sono nel PATH
    ./scripts/check.sh      # obbligatorio prima di ogni commit (fmt, clippy, test, audit, frontend)
    ./scripts/test-ssh.sh   # server veri in Docker
    ./scripts/test-rdp.sh
    ./scripts/package.sh    # deb e AppImage
    (cd crates/gui/ui && npm run tauri -- build --debug --no-bundle)   # GUI di debug
    scripts/gui-test/gui.sh start   # GUI su display virtuale, con dati isolati

Rust stable (minima dichiarata 1.94), Node 26. La CI è `.github/workflows/build.yml` (GitHub Actions).

Skill del progetto in `.claude/skills/`: `verifica`, `prova-gui`, `prova-server`, `rilascio`.
Agenti in `.claude/agents/`, da avviare solo su richiesta del proprietario: `revisore` (rilegge un
diff, sola lettura) e `collaudatore` (compila e prova, solo quando dice di compilare).

## Qualità

Una funzione è **finita** quando:
1. ha test per la logica, ed è stata provata davvero (GUI a schermo, protocolli contro un server);
2. `./scripts/check.sh` passa;
3. sono aggiornati `CHANGELOG.md` ("Unreleased"), `docs/ROADMAP.md`, e se serve `README.md`,
   la guida in-app (`lib/help.ts`) e un ADR;
4. il resoconto dice cosa funziona, cosa no e **cosa non è stato provato**.

Non si dichiara completato ciò che non è stato eseguito. Un difetto trovato si riproduce con un
test prima di correggerlo. A fine fase: riporta, poi fermati e aspetta conferma.

## Convenzioni

- Commit piccoli, Conventional Commits, un argomento per commit.
- `unsafe` vietato; clippy senza avvisi.
- Commenti solo dove spiegano un perché; stessa densità del codice attorno.
- Una dipendenza nuova va motivata (mantenuta, licenza, cosa porta con sé) e passa `cargo audit`.
- Schema del database: aggiunte con `CREATE ... IF NOT EXISTS` senza alzare la versione, così
  le versioni precedenti che condividono il file continuano ad aprirlo.

## Sicurezza (vincolante)

- Nessuna crittografia fatta in casa: Argon2id + cifratura autenticata da librerie mantenute.
- Segreti mai in chiaro su disco, nei log, negli errori o negli argomenti dei processi.
  Azzera la memoria dove possibile.
- Host key SSH e certificati RDP: conferma al primo accesso, blocco con avviso se cambiano.
  Nessun bypass silenzioso.
- Export CSV senza password per default; includerle richiede scelta esplicita, avviso e
  di nuovo la master password.
- Il frontend non riceve segreti se non indispensabile. Permessi Tauri minimi
  (`crates/gui/capabilities`).
- Tutto ciò che arriva da fuori (file importati, server) si valida come un dato digitato.
- Nei test e nelle prove solo dati inventati. I dati veri dell'utente non entrano nel repo e non
  si stampano.

## Git

- Si lavora su `develop`: commit e push su `origin` sono autorizzati. Verso GitHub si invia **solo
  quando lo chiede il proprietario**: lì la CI gira su tag, `main` e pull request (non sul solo `develop`). Anche pacchetti e build
  dell'app si compilano in locale solo su richiesta.
- Se il proprietario chiede un branch dedicato per una funzione, si lavora e si fa push lì finché non l'ha provata.
- Mai push su `main`, mai force push, mai segreti nel repo.
- `.claude/` va su `origin` ma **non su GitHub**: là si invia solo con
  `./scripts/publish-github.sh --push [vX.Y.Z]` (senza `--push` mostra cosa partirebbe), mai con
  `git push github`. Su un nuovo clone: `cp scripts/hooks/pre-push .git/hooks/`.
- La PR `develop` -> `main` si apre solo con test verdi e conferma dopo prova manuale.
  Il merge lo fa il proprietario del repo.
- Il repository pubblico è `genti/SSH-Happens` su GitHub (usa `gh`): tutto ciò che vi si invia è
  visibile a chiunque.

## Versioni

La versione sta solo in `Cargo.toml`. Ogni modifica visibile va annotata in `CHANGELOG.md` (in inglese) sotto
"Unreleased": la sezione di una versione diventa il testo della sua release su GitHub. Si rilascia con `./scripts/release.sh X.Y.Z`, che crea commit e tag `vX.Y.Z`.
Le strade sono due (skill `rilascio`), entrambe solo **con la conferma del proprietario**:

- **registro privato** (quella di tutti i giorni): compilazione locale con `package.sh`, poi
  `publish.sh`; restano l'ultima versione e le 2 precedenti;
- **Releases di GitHub**: quando chiede di inviare là, compila la CI e, se tutto riesce, pubblica
  subito la release come ultima: inviare il tag è la conferma, non c'è bozza né passo successivo.

Prima di **ogni** invio a GitHub: `revisore` sulle modifiche, correzioni di ciò che trova, prove,
e solo alla fine l'invio, **chiedendo sempre conferma** al proprietario.

Indirizzo e token del registro privato stanno in `~/.config/rsm/registry.env`, fuori dal
repository: non vanno scritti in nessun file tracciato.

## Quando il proprietario chiede i comandi di installazione

Ogni volta che si compila in locale, e quando li chiede, si dà il solito comando: scarica il
pacchetto dal registro privato con `curl` e lo installa. `<registro>` è `REGISTRY_URL` del file
locale, da scrivere per intero nella risposta:

    curl -fL -o ~/Downloads/ssh-happens_X.Y.Z.deb <registro>/api/packages/g3nti/debian/pool/noble/main/ssh-happens_X.Y.Z_amd64.deb && sudo apt install ~/Downloads/ssh-happens_X.Y.Z.deb

`X.Y.Z` è l'ultima versione **pubblicata** (fino alla 0.16.0 il pacchetto si chiama
`remote-sessions-manager`). Se le novità da provare non sono pubblicate, si chiede la conferma per
rilasciarle.

## Trappole note

- CSP: niente `<style>` in linea in `index.html` (il CSS della splash è in `public/splash.css`).
- `dragDropEnabled` è disattivato in Tauri, altrimenti il trascinamento nella pagina non funziona.
- I temi dei cursori di sistema possono essere incompleti: i cursori sono in `ui/public/cursors`.
- I futuri di IronRDP non sono `Send`: ogni desktop ha un suo thread.
- Dentro un trigger SQLite la clausola `OR REPLACE` è scavalcata da quella dell'istruzione
  esterna: usa `ON CONFLICT ... DO UPDATE`.
- `target/` cresce di decine di GB; a disco pieno il linker muore con "Bus error".
