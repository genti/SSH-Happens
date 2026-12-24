# Roadmap

Ultimo aggiornamento: 2026-12-24

| Fase | Contenuto | Stato |
|---|---|---|
| 0 | Analisi, stack, file per gli agenti | Fatta |
| 1 | Core: modello dati, vault, cartelle, profili, generatore, CSV | Fatta |
| 2 | SSH + TUI | Fatta, in attesa di prova manuale |
| 3 | GUI Tauri | Fatta, in attesa di prova manuale |
| 4 | RDP con client esterno | Fatta su Linux contro xrdp; Windows da provare |
| 5 | KeePass in sola lettura | Fatta; scrittura non implementata |
| 6 | Pacchetti e documentazione | Fatta; PR dopo la prova manuale |
| 7 | Correzioni dall'[audit](AUDIT.md) | Fatte quelle alte e medie; restano alcune basse |
| 8 | Import da Remote Desktop Manager | Fatto; voci di credenziali da verificare su un export reale |
| 9 | Trasferimento file (SFTP) in GUI e TUI | Fatto su Linux; in attesa di prova manuale |
| 10 | 0.2.0: duplicazione, broadcast, disposizioni, [tema](ui.md), splash | Fatto; in attesa di prova manuale |
| 11 | 0.3.0: database a scelta, correzione CSV di RDM | Fatto; share di rete vero da provare |
| 12 | 0.4.0: barra dei menu | Fatto; in attesa di prova manuale |
| 13 | 0.5.0: logo per cartella, freccia del mouse | Fatto; in attesa di prova manuale |
| 14 | 0.6.0: broadcast digitando in una shell | Fatto; in attesa di prova manuale |
| 15 | 0.6.1: titoli gialli nel broadcast, cursori propri | Fatto; in attesa di prova manuale |
| 16 | 0.7.0: modifica di più sessioni insieme (GUI) | Fatto; in attesa di prova manuale |
| 17 | 0.8.0: schede in broadcast colorate, affiancamento col trascinamento | Fatto; in attesa di prova manuale |
| 18 | 0.9.0: prototipo RDP nel riquadro (IronRDP), connessione veloce, icone nell'elenco | Provato con xrdp; **Windows vero da provare** |
| 19 | 0.10.0: navigatore KeePass | Provato con un file di prova |
| 20 | 0.11.0: guida nell'applicazione, documentazione riallineata | Fatto |
| 21 | 0.12.0: cartelle condivise via SSH, utenze condivise | Provato con un server in Docker; unito in `develop`, **prova manuale da riportare** |
| 22 | Interfaccia ridisegnata, adattamento alle finestre piccole | Provata su Xvfb; **da valutare su schermo vero** |
| 23 | Verifica porte e ping da questo PC o da un host SSH (solo GUI) | Provata con OpenSSH in Docker; **da provare su rete vera** |
| 24 | Comandi salvati su un host o su tutta una cartella, con esito per host (solo GUI) | Provati con OpenSSH in Docker; **da provare sui server veri** |
| 25 | «Available»: pallino di stato accanto agli host (solo GUI) | Provato in locale; **da provare su rete vera** |
| 26 | `--update` per GUI e TUI (Debian e derivate) e controllo all'avvio della GUI, con installazione (Windows, `.deb`) | `--update`: download e controllo provati sul server vero. Avviso all'avvio, download e SHA256 provati con la release vera. **Installazione vera non provata** su nessun sistema (su Linux con un `pkexec` fittizio, Windows mai eseguito) |
| 27 | Profili VPN e avvio automatico aprendo un host (solo GUI) | Provato con un client finto; **mai provato con una VPN vera** |
| 28 | Pagina iniziale a due colonne con i dettagli dell'host (solo GUI) | Provata a schermo; password collegate a KeePass mostrate ma non copiabili da qui |

## Provato (Linux, 2026-12-22)
- `scripts/check.sh`: lint e test di frontend e Rust, audit.
- SSH contro container: password, chiavi, chiave nel vault, agent, jump host, forwarding locale,
  remoto e dinamico, host key rifiutata o cambiata.
- RDP contro xrdp: avvio di FreeRDP, password via stdin, certificato cambiato; desktop visto a
  schermo dalla GUI.
- TUI in tmux: creazione vault e sessione, connessione SSH, `vi`, ridimensionamento, ritorno.
- GUI su Xvfb: connessione, schede, split, riconnessione, host key, tema chiaro e scuro, command
  palette, ricerca, drag and drop, 2000 sessioni, import CSV e ssh config, export CSV,
  profili ereditati, KeePass, generatore, pulizia appunti, blocco automatico.
- Pacchetti: contenuto del `.deb` controllato; AppImage avviata.
- Trasferimento file contro container: caricamento e scaricamento di cartelle, sovrascrittura
  con conferma e permessi conservati, interruzione. GUI: scarica, carica un file, nuova cartella.
  TUI: `ls`, `cd`, `get`, `put`, `mkdir`.
- Import RDM su un export reale di 7 sessioni (senza voci di credenziali).
- RDP nel riquadro contro xrdp: certificato, accesso, schermo, tastiera, riconnessione.
- GUI su Xvfb: connessione veloce SSH e RDP senza nulla salvato; navigatore KeePass, copia della
  password, chiusura al blocco automatico.
- GUI su Xvfb: splash, broadcast a tutte le shell, gruppo e scrittura in diretta, spostamento di un
  riquadro in una nuova scheda senza perdere la shell, duplicazione, disposizione "principale",
  ridimensionamento nei due sensi, ingrandimento, tema chiaro e scuro.

## Non verificato
- Cartelle condivise: server diversi da OpenSSH, NAS, reti lente, computer con orologi molto
  diversi (decidono i conflitti), accesso con password o agent, la scelta «resta solo mio» e
  «Smetti di sincronizzare» dalla finestra, la conferma nella TUI.
- Windows e macOS: i pacchetti sono compilati dalla CI, ma l'applicazione non è mai stata
  installata né eseguita.
- RDP contro un Windows vero, né col client esterno né nel riquadro; fluidità del riquadro,
  effetto di mouse e rotella sul desktop remoto, tastiere non italiane o inglesi.
- KeePass: nel navigatore keyfile, copia del nome utente, «Chiudi file», più file, database reali.
- Installazione del `.deb` su un sistema pulito.
- TUI: appunti, RDP, KeePass, import CSV e ssh config dalle sue schermate (la logica è in core).
- GUI: export CSV con password (provato solo il rifiuto con master password errata; il core
  è coperto dai test), duplicazione e spostamento da menu.
- Versione minima di Rust dichiarata (1.94): provato solo con 1.100.1.
- Import RDM con voci di credenziali condivise (provato solo su file costruiti nei test).
- Trasferimento file: "Carica cartella" e "Interrompi" dai pulsanti della GUI, file molto grandi,
  server diversi da OpenSSH.
- Pagine web attraverso un host SSH (solo Linux): provate con OpenSSH in Docker e una pagina
  in ascolto solo sul server; **mai con un router vero**, con HTTPS o su Windows.
- Riconnessione automatica: provata uccidendo la connessione e spegnendo il server di prova,
  **mai con una rete vera**. Cruscotto degli host: provato **solo con Alpine**, un host; mai con
  Debian, Ubuntu o Fedora.
- Notizie sulle vulnerabilità nella pagina iniziale: provate col catalogo CISA vero; mai senza
  rete né su Windows.
- Menu riorganizzati, menu del terminale e Settings: provati a schermo i menu Host e Session,
  quello di un host, copia/incolla dal terminale e Settings; **non** i menu File, View, Tools e di
  cartella, né la selezione di più sessioni.
- Sessioni web: provate su Xvfb con pagine locali (certificato autofirmato), **mai con router o
  NAS veri**, né su Windows e macOS (dove un certificato non valido non si può accettare
  dall'app). Con la tastiera nella pagina le scorciatoie non funzionano. Manca l'accesso
  automatico.
- Audit di sicurezza del 2026-12-24 (opzione base, incompleto): corretti i 4 difetti alti e quello
  delle sessioni web. **Restano aperte le altre segnalazioni** (medie e basse), da rivedere; il
  report è fuori dal repository.
- Copia remota del database: provata con cartelle locali, **mai con un client OpenCloud né con
  due computer veri**.
- `--update` dalle Releases di GitHub: da provare con una release pubblicata.

- Riquadri e broadcast: con sessioni RDP nella stessa scheda, molte shell (decine) insieme,
  menu della scheda (rinomina, duplica scheda), scorciatoie di zoom del testo.

- Database su share: provato solo con cartelle locali; mai SMB o NFS, né due computer insieme.

## Limiti noti
- Il sync si configura e si avvia solo dalla GUI. La passphrase di gruppo non si cambia dalla
  finestra quando il file sul server ha già utenze.
- Scrittura KeePass assente: richiede prima test di round-trip e backup automatico.
- Riquadri, gruppi broadcast e disposizioni esistono solo nella GUI e non sono salvati alla
  chiusura. La TUI ha una shell alla volta.
- Il trasferimento file usa SFTP: i server senza quel sottosistema non sono supportati. I
  collegamenti simbolici dentro una cartella vengono saltati.
- RDP nel riquadro è un prototipo (ADR 0003): senza audio, Kerberos, ridimensionamento. Appunti:
  testo e immagini provati nei due sensi e file dal server al PC contro xrdp; **file dal PC al
  server non provati**, Windows vero mai provato;
  su Linux è comunque il predefinito, il client esterno resta nel menu della sessione.
- Il navigatore KeePass non mostra note, campi personalizzati né allegati.
- Proposta non pianificata: avviare MongoDB Compass da una sessione.
- Su Windows mstsc chiede la password e gestisce da sé i certificati.
- GUI e TUI aperte insieme: i controlli (nomi unici, jump host in uso) non sono in un'unica
  transazione; una scrittura concorrente può fallire con "database occupato".
- I metadati del database non sono cifrati né autenticati (ADR 0002).
- `cargo audit`: avviso "non mantenuto" su `chrono` (RUSTSEC-2026-0543), portato da `keepass`.

## Decisioni del proprietario
- Nome: Remote Sessions Manager (prefisso crate `rsm-`).
- Utente singolo, database locale. Si cifrano solo i segreti.
- RDP: servono appunti e uso del desktop grafico dell'host.
- Nessun runner CI: verifiche locali con `scripts/check.sh`. Nessuna licenza per ora.
