# Changelog

Versioni secondo [SemVer](https://semver.org/lang/it/). Finché è 0.x: nuove funzioni alzano il
secondo numero, sole correzioni il terzo. Si rilascia con `./scripts/release.sh X.Y.Z`.

## Unreleased

## 0.17.0 - 2026-12-24

### Cambiato
- I pacchetti e `--update` passano dalle Releases di GitHub.
- L'app si chiama **SSH Happens**: pacchetto `ssh-happens`, comandi `ssh-happens` (GUI) e `sshh` (TUI). Il database che c'è già resta dov'è e continua a essere usato. `rsm --update` non vede il nuovo pacchetto: la prima volta va installato a mano, e sostituisce il vecchio.
- La frase in cima alla pagina iniziale cambia ogni 8 secondi.
- README in inglese.
- In cima alla colonna di sinistra, al posto del cerca azioni (ancora su Ctrl+Shift+P e nel menu Help), c'è il pulsante che la nasconde; lo stesso, accanto alle schede, la riapre.
- L'applicazione è in inglese: GUI, TUI, guida, messaggi e `--update`.
- Le verifiche di porta nel menu di una sessione sono raccolte in «Telnet» (From localhost, From this host).

### Corretto
- Tradotti i testi rimasti in italiano: voci «Connect» della palette, riepilogo dell'anteprima CSV, errori del file di sincronizzazione e dell'export CSV.
- Riordinare i terminali trascinandoli non stravolge più la griglia: sul titolo di un altro, o con
  tre o più nella stessa scheda, i due si scambiano di posto.

## 0.16.0 - 2026-12-23

### Aggiunto
- Appunti nel desktop remoto dentro l'app: testo, immagini e file. Ciò che copi sul PC parte solo
  quando lo incolli di là; i file copiati di là arrivano subito in una cartella temporanea (al
  massimo 500 MB e 1000 voci).

### Cambiato
- Su Linux le sessioni RDP si aprono dentro l'app. La finestra esterna di FreeRDP resta nel menu
  della sessione.
- «Available» su una cartella verifica solo gli host che contiene direttamente: le sottocartelle
  restano chiuse.
- Pagina iniziale su due colonne: a destra le tre azioni, in verticale; a sinistra il titolo,
  i dettagli dell'host scelto nell'elenco (indirizzo, porta, utente, password da copiare senza
  mostrarla) e le preferite.

## 0.15.0 - 2026-12-23

### Aggiunto
- Profili VPN (FortiGate, SonicWall, NetworkManager, WireGuard, comando personalizzato) da
  assegnare a cartelle o sessioni: aprendo un host non raggiungibile si avvia il client in un
  terminale, dove si inseriscono i codici, e poi la sessione si apre.
- `rsm --update` e `rsm-gui --update`: scaricano l'ultima versione pubblicata, ne controllano
  l'impronta e la installano con `apt` (Debian e derivate, amd64).

### Cambiato
- Etichette coerenti: i pulsanti di conferma dicono cosa faranno; «Profilo di accesso» e «Profilo
  VPN»; «Comandi salvati» distinto da «Cerca un'azione»; anche più sessioni selezionate si spostano
  dal menu.

## 0.14.0 - 2026-12-22

### Aggiunto
- Trascinando una delle sessioni selezionate si spostano tutte.
- «Available» su una cartella, sulle sessioni selezionate o su tutti: pallino accanto a ogni host,
  grigio finché non è verificato, poi verde o rosso.
- Risultati dei comandi su più host incolonnati.
- Comandi salvati: configurati in Strumenti, eseguiti su un host SSH dall'elenco, mostrando solo
  l'output.
- Lo stesso comando su tutti gli host SSH di una cartella o su quelli selezionati, con un esito per
  host, filtro dei problemi, raggruppamento delle risposte uguali e copia del resoconto.

## 0.13.0 - 2026-12-22

### Aggiunto
- Verifica porte e ping, da questo PC o da un host SSH verso un host dell'elenco o scritto a mano,
  senza aprire shell.

## 0.12.0 - 2026-12-22

### Aggiunto
- Cartelle condivise: una cartella principale si sincronizza, nei due sensi, con un file su un
  server SSH. Le utenze restano locali, salvo i profili scelti per la condivisione, con le
  password cifrate da una passphrase di gruppo.

### Modificato
- Interfaccia ridisegnata: icone al posto delle emoji, nuovi temi chiaro e scuro, barra laterale,
  schede e finestre di dialogo più leggibili.
- Schermata iniziale con le azioni principali e le sessioni preferite.
- Finestre piccole: chiusura dei riquadri e «Interrompi» del broadcast restano sempre visibili, i
  pulsanti dei moduli lunghi non scorrono via.

## 0.11.0 - 2026-12-22

### Aggiunto
- Aiuto › Guida…: le funzioni e le scorciatoie spiegate dentro l'applicazione.

## 0.10.0 - 2026-12-22

### Aggiunto
- Strumenti › KeePass…: sfoglia un file `.kdbx` per gruppi, cerca, copia utente o password (gli
  appunti si svuotano da soli). Solo lettura; il file si richiude al blocco.

## 0.9.0 - 2026-12-22

### Aggiunto
- Connessione veloce (Ctrl+Shift+K o ⚡): IP e protocollo, senza salvare la sessione.
- Icone nell'elenco per cartelle, sessioni SSH e RDP (file in `crates/gui/ui/public/icons/`).
- **In prova:** desktop RDP dentro un riquadro (tasto destro su una sessione RDP › "Apri nel
  riquadro"). Schermo, mouse e tastiera; senza appunti né Kerberos. "Connetti" usa ancora il
  client esterno.

## 0.8.0 - 2026-12-22

### Cambiato
- Con il broadcast attivo si colorano anche le schede in alto che contengono shell che ricevono.

### Aggiunto
- Terminali affiancati col trascinamento: il titolo (o la scheda) rilasciato sul bordo di un
  terminale lo mette da quel lato, al centro scambia i due. Un'anteprima mostra dove finirà.

## 0.7.0 - 2026-12-22

### Aggiunto
- Modifica di più sessioni insieme (GUI): Ctrl+clic e Shift+clic nell'elenco, oppure tasto
  destro su una cartella. Credenziali, cartella, porta, jump host e tag; cambia solo ciò che si
  compila, e se una sessione dà errore non ne cambia nessuna.

## 0.6.1 - 2026-12-22

### Cambiato
- Con il broadcast attivo la barra del titolo di ogni shell che riceve diventa gialla (o del
  colore del gruppo).

### Corretto
- Cursori propri dell'applicazione (mano, ridimensionamento, testo): non dipendono più dal tema
  del sistema, che può non fornirli.

## 0.6.0 - 2026-12-22

### Cambiato
- Broadcast: si scelgono le shell con 📡 nel titolo dei riquadri (o si avvia un gruppo) e ciò che
  si digita in una arriva a tutte, senza passare da una barra. Una striscia in basso elenca chi
  riceve e permette di interrompere. Ctrl+Shift+M avvia e interrompe.
- La riga "un comando alla volta" resta nel menu Broadcast › Barra comandi.

## 0.5.0 - 2026-12-22

### Aggiunto
- Logo per cartella: tasto destro › Logo › Scegli immagine PNG. L'immagine viene ridotta a
  64 pixel e salvata nel database (anche su share, backup e copie della cartella).

### Cambiato
- Su pulsanti ed elenco resta la freccia, come nelle applicazioni desktop: con alcuni temi dei
  cursori la manina mancava e il terminale si riempiva di "Unable to load pointer".

## 0.4.0 - 2026-12-22

### Aggiunto
- Barra dei menu con sezioni e sottomenu (File, Sessione, Visualizza, Broadcast, Strumenti, Aiuto).

### Cambiato
- Palette dei comandi e menu col tasto destro seguono gli stessi raggruppamenti.

### Corretto
- Il tasto destro nelle aree vuote apriva il menu del browser con "Reload", che avrebbe chiuso
  tutte le sessioni.

## 0.3.0 - 2026-12-22

### Aggiunto
- Posizione del database a scelta, anche su uno share (`docs/database.md`).

### Corretto
- "Importa CSV" con un export di Remote Desktop Manager fondeva le cartelle e importava tutto
  come SSH. Le cartelle create male vanno eliminate prima di reimportare.
- La GUI usciva senza messaggio se il database non si apriva.

## 0.2.0 - 2026-12-22

### Aggiunto
- Duplicazione delle sessioni attive: riquadro (Ctrl+Shift+T) o scheda intera.
- Gruppi broadcast: comando inviato a più shell insieme, o scrittura in diretta (Ctrl+Shift+M).
- Disposizioni (griglia, colonne, righe, principale), separatori trascinabili, spostamento dei
  riquadri tra schede, ingrandimento, riunione di tutte le shell.
- Splash screen, logo provvisorio, numero di versione nell'interfaccia.
- Trasferimento file SFTP in GUI e TUI.
- Import da Remote Desktop Manager e backup completo del database.

### Cambiato
- Tema rivisto per contrasto e leggibilità; testo del terminale ridimensionabile.

### Corretto
- Problemi alti e medi dell'audit (`docs/AUDIT.md`).

## 0.1.0 - 2026-12-22
Prima versione: sessioni SSH e RDP, vault, cartelle e profili, CSV, KeePass in lettura, GUI e TUI.
