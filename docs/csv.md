# Formato CSV

Un CSV esportato da Remote Desktop Manager è riconosciuto dalle colonne `ConnectionType`, `Group` e
`Name`: lì `\\` separa le cartelle e i tipi di connessione di RDM diventano SSH o RDP. Per le
credenziali condivise è meglio l'[import dedicato](rdm.md).

UTF-8 (con o senza BOM), prima riga di intestazione, limite 10 MB. In import il separatore
(`,` `;` tabulazione) è rilevato dall'intestazione; l'export usa la virgola.

## Colonne

| Colonna | Alias accettati | Contenuto |
|---|---|---|
| `folder` | cartella, group, gruppo | percorso, es. `Clienti/Rossi`. `/` in un nome si scrive `\/`, `\` si scrive `\\` |
| `name` | nome, title | nome sessione; se vuoto si usa l'host |
| `protocol` | protocollo, type | `ssh` (default) o `rdp` |
| `host` | hostname, address, indirizzo, ip, server | **obbligatorio** |
| `port` | porta | default 22 o 3389 |
| `profile` | profilo | `inherit`, `none`, `custom`, nome di un profilo esistente, o vuoto |
| `username` | user, utente, login | |
| `domain` | dominio | |
| `auth` | autenticazione | `password`, `keyfile`, `storedkey`, `agent` |
| `password` | | solo se richiesta esplicitamente |
| `key_path` | keypath, keyfile, chiave | file della chiave privata |
| `jump_host` | jumphost | percorso completo della sessione, es. `Clienti/bastion` |
| `tags` | tag | separati da `;` |
| `notes` | note, description | |
| `favorite` | preferito | `true`, `1`, `yes`, `si` |

Le colonne si possono associare a mano; quelle non riconosciute sono ignorate.

Con `profile` vuoto: se ci sono `username`, `domain`, `auth`, `key_path` o `password` le
credenziali sono proprie della sessione, altrimenti ereditate dalla cartella.

## Import
- Cartelle mancanti create automaticamente.
- **Duplicato**: stessa cartella e stesso nome (senza distinguere maiuscole). Scelte: salta,
  sovrascrivi, tieni entrambe.
- Sovrascrivendo, le colonne assenti restano invariate; una cella `password` vuota non
  cancella la password salvata.
- Le righe errate sono elencate con il numero di riga; le altre vengono importate.
- L'anteprima (simulazione) non salva nulla.
- Con password nel file il vault deve essere sbloccato.

## Export
- Senza password per default. Includerle richiede di nuovo la master password; il file le
  contiene **in chiaro**.
- Il file è leggibile solo dal proprietario (Unix).
- **Non esportati**: password dei profili, chiavi importate nel vault, passphrase delle
  chiavi, port forwarding, i profili stessi. Il CSV non è un backup completo.

## Protezione dalle formule
I fogli di calcolo eseguono le celle che iniziano con `= + - @`. In export questi testi (e
quelli che iniziano con `'`, tab o CR) ricevono un apostrofo, rimosso in import.
La colonna `password` è scritta tale e quale: non aprire quel file con un foglio di calcolo.
