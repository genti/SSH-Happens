# Dove sta il database, e usarlo su uno share

GUI: menu File › Database › Posizione (share). TUI, da terminale:

    sshh --db /percorso/della/cartella   # usa (e ricorda) quel posto
    sshh --db-default                   # torna al database locale
    sshh --db-info                       # quale è in uso

La scelta vale per questo computer, per GUI e TUI, ed è scritta in
`~/.config/ssh-happens/database-path`. La variabile `SSHH_DB` ha la precedenza. Chi arriva da
Remote Sessions Manager (il vecchio nome) continua a usare i file che ha già.

- Se nella cartella non c'è `ssh-happens.sqlite` (né un vecchio `rsm.sqlite`), vi viene **copiato** il database in uso; se c'è, si usa
  quello. Nessun file viene sovrascritto, e il database locale resta dov'è (fermo a quel momento).
- Se all'avvio il file scelto non si trova (share non montato) l'applicazione lo segnala e non ne
  crea uno vuoto.

## Uso da più computer: cosa sapere
- La master password è una sola: chi la conosce legge tutte le password. Cambiarla vale per tutti.
- Sullo share restano in chiaro nomi, host, utenti, note e identità dei server; limita l'accesso
  alla cartella. Chi può scrivere sul file può alterarli.
- **Evita di modificare da due computer contemporaneamente.** L'integrità dipende dai blocchi sui
  file dello share: con alcune configurazioni (per esempio `cifs` montato con `nobrl`, o NFS senza
  servizio di lock) non funzionano e il database si può danneggiare. Non montare con `nobrl`.
- Le modifiche fatte altrove compaiono quando la finestra torna in primo piano (TUI: F5).
- Fai un backup periodico ("Backup del database") su un disco diverso.

## Non verificato
Provato con cartelle locali: mai con un vero share SMB o NFS, né con due computer insieme.
