# 0007 - Sessioni HTTP/HTTPS

Stato: implementata per Linux (2026-12-24), senza accesso automatico

## Decisione proposta
Un tipo di sessione «Web»: un URL che si apre nel riquadro di destra, in una webview nativa di
Tauri (non un `iframe`, che molti siti rifiutano).

## Verificato con un prototipo (Linux, Xvfb, pagina locale)
- La webview figlia si posiziona dove richiesto e mostra anche una pagina con `X-Frame-Options: DENY`.
- La pagina non può chiamare i comandi dell'applicazione né quelli dei plugin: rifiutati.
- Serve la funzione `unstable` di Tauri.

## Come è fatta
- Nel database la sessione è salvata come `ssh` con l'indirizzo nel campo host, più un marcatore
  nella tabella `web_sessions`: le versioni precedenti aprono ancora il file (la vedono come SSH).
  CSV, sync e copia remota trasportano l'indirizzo senza modifiche; una versione precedente che
  riceve dal sync SSH una sessione web rifiuta il file senza toccare nulla.
- Certificati: l'impronta accettata sta in `known_hosts` (tipo `web`).

## Vincoli emersi
- La webview sta **sopra** l'interfaccia: con finestre di dialogo, menu o palette aperti va nascosta.
- Non segue il ridimensionamento: posizione e misure le deve aggiornare il frontend.
- I permessi vanno legati alla webview `main`, non alla finestra.

## Deciso dal proprietario (2026-12-24)
- Certificati non validi ammessi (capita spesso): conferma al primo accesso e blocco se cambiano,
  come per RDP.
- Accessi e cookie si dimenticano alla chiusura.

## Accesso automatico (chiesto, da progettare e verificare)
Utente e password della sessione o del profilo: risposta alla richiesta HTTP Basic/Digest; per i
moduli di accesso, compilazione dei campi, solo sull'indirizzo configurato.

## Non verificato
Tastiera e scorciatoie con il fuoco nella pagina, Windows, macOS.
