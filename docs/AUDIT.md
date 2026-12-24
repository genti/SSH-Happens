# Audit del 2026-12-22

Lettura di tutto il codice di `core`, `protocols`, `gui` e `tui`, più prove mirate.
"Provato": riprodotto. "Codice": dedotto dalla lettura, non eseguito.

## Stato delle correzioni (2026-12-22)

| # | Stato | Verifica |
|---|---|---|
| A1 | Corretto: blocchi binari, conferma di lettura, finestra di 512 KB | GUI su Xvfb: con `yes` la vista web resta a circa 300 MB per 20 s, Ctrl+C immediato |
| A2 | Corretto: un thread blocca e pulisce anche durante una sessione | test unitario; non riprovato a mano in una sessione lunga |
| A3 | Corretto: livello `2` | **non provato su Windows** |
| M1 | Corretto: 30 s per scambio chiavi e autenticazione, escluse le risposte dell'utente; connessione annullabile (GUI: chiudere il pannello; TUI: Ctrl+C) | server muto contro container e test del conteggio |
| M2 | Corretto: a vault bloccato non si cambia destinazione a una sessione con segreti | test unitario. Spostare una sessione senza segreti propri in una cartella con profilo resta possibile |
| M3, M4, M7 | Corretti (M7: backup completo del database) | test unitari |
| M5 | Corretto | codice condiviso; dalla GUI non riprovato |
| M6 | Corretto: identità distinta per percorso di jump host | test di integrazione SSH |
| M8 | Corretto | non riprovato a mano |
| M9 | Il CSV resta invariato: per le cartelle di Remote Desktop Manager c'è l'[import dedicato](rdm.md) | |

Bassa: corretti lo sblocco proposto dalla GUI, la cronologia degli appunti (solo Linux), gli
argomenti FreeRDP, la maschera nell'anteprima CSV, la conferma di chiusura, l'ordine dei tasti,
la rimozione delle connessioni terminate e il limite di dimensione dei file importati.
**Restano**: copie non azzerate di password (keyboard-interactive, form, JavaScript), terminali
visibili a vault bloccato, uscita senza messaggio se il database non si apre, strumenti AppImage
non verificati, pacchetti scaricabili senza autenticazione. La conferma di chiusura non è stata
provata (il server grafico di prova non ha un gestore di finestre).

## Alta
| # | Problema | Dove | Prova | Correzione |
|---|---|---|---|---|
| A1 | La GUI non frena il server: con `yes` la memoria passa da 0,4 a 1,8 GB in 20 s e arriva a 3,5 GB, ancora in crescita 20 s dopo Ctrl+C | `gui/src/connections.rs`, `TerminalPane.svelte` | provato | blocchi binari, conferma di lettura da xterm e contropressione |
| A2 | TUI: durante una sessione SSH non scattano né il blocco automatico né la pulizia degli appunti | `tui/src/main.rs` (`term::open` ferma il ciclo) | codice | eseguire il `tick` anche durante la sessione |
| A3 | Windows: `authentication level:i:1` vieta la connessione se il server non è autenticabile (tipico con certificati autofirmati) | `protocols/src/rdp.rs` | [documentazione](https://learn.microsoft.com/en-us/azure/virtual-desktop/rdp-properties) | usare `2` e provare su Windows |

## Media
| # | Problema | Prova |
|---|---|---|
| M1 | Nessun timeout né annullamento dopo la connessione TCP: con un server muto SSH attende ancora dopo 120 s. Nella TUI resta solo Ctrl+C, che chiude l'app | provato (TUI: codice) |
| M2 | A vault bloccato si può cambiare l'host di una sessione e la password salvata resta associata; l'unica barriera è la conferma dell'identità del nuovo server. Vale anche per import CSV e profili | provato |
| M3 | Passando da credenziali proprie ad altre, il collegamento KeePass viene cancellato | provato |
| M4 | Import CSV "sovrascrivi": una cella protocollo vuota trasforma una sessione RDP in SSH | provato |
| M5 | GUI: i percorsi con `~` non sono espansi, anche se un'etichetta suggerisce `~/.ssh/config` | provato nel core, GUI: codice |
| M6 | Le identità sono salvate per host e porta: lo stesso IP interno dietro due bastion diversi risulta "identità cambiata" | codice |
| M7 | Non esiste un backup completo: il CSV perde profili, forwarding, chiavi e collegamenti KeePass | codice |
| M8 | GUI: svuotare "Blocco dopo" disattiva il blocco automatico senza avviso | codice |
| M9 | Import CSV: `\` è il carattere di escape, quindi le cartelle di Remote Desktop Manager si fondono (`A\B` diventa `AB`) | provato |

## Bassa
- A vault bloccato la GUI dà errore (salva, duplica, anteprima CSV) invece di proporre lo sblocco.
- Gli appunti non sono esclusi dalla cronologia dei gestori di appunti.
- Copie di password non azzerate: argomenti FreeRDP, keyboard-interactive, campi dei form, stringhe JS.
- L'anteprima CSV maschera solo la colonna associata a `password`.
- GUI: chiude senza conferma con sessioni aperte; il blocco non nasconde i terminali; se il database
  non si apre esce senza messaggio; le connessioni terminate restano in elenco interno.
- GUI: ogni tasto è un comando asincrono, l'ordine non è garantito (non osservato).
- File da importare letti per intero prima del controllo di dimensione.
- `package.sh` usa strumenti AppImage scaricati senza verifica.
- I pacchetti pubblicati nel registro sono scaricabili senza autenticazione (provato).

## Copertura dei test
Nessun test per i comandi Tauri e i componenti Svelte (i 4 test frontend coprono solo l'albero);
4 test per la TUI.

## Controllato senza problemi
Argon2id e XChaCha20-Poly1305 con segreto legato al proprietario; query parametrizzate; nessun
`@html`, `innerHTML` o `eval`; CSP e permessi Tauri ristretti; FreeRDP rifiuta un certificato con
impronta diversa e non ripete la password negli errori di argomenti (provato).

## Fuori portata
Windows e macOS, server RDP Windows, fuzzing, revisione del codice delle dipendenze.
