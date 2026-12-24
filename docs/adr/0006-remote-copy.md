# 0006 - Copia remota del database

Stato: proposta (2026-12-24)

## Decisione
Per avere connessioni e profili su più computer, il database intero si copia in una cartella a
scelta (per esempio di un client OpenCloud). Si lavora sempre sul database locale; la copia si
legge e scrive **solo a comando**.

- Si confrontano le impronte del contenuto (locale, remoto, ultimo comune): se è cambiato un solo
  lato si va in quella direzione, se entrambi si chiede quale tenere. Nessuna fusione.
- Ciò che viene sostituito resta in `<file>.previous`.
- La copia remota non viene mai aperta in scrittura: si legge da una copia temporanea e si scrive
  un file nuovo che la sostituisce con un rename.
- La cartella scelta è di questo computer (`~/.config/ssh-happens/remote-copy.json`).

## Sicurezza
Segreti cifrati con la master password; il resto è in chiaro, come nel database (ADR 0002).

La copia si prende solo se porta il **sigillo** di chi conosce la chiave del vault: l'impronta di
righe e schema, cifrata con la cifratura autenticata già in uso. Senza, chi può scrivere la
cartella poteva cambiare host, chiavi note e comandi e farsi consegnare le password.

- Per inviare serve il vault aperto; senza master password la copia remota non si usa.
- Una copia sigillata con un altro vault chiede la sua master password.
- Una copia alterata o senza sigillo si rifiuta; si può solo sostituirla con i dati locali.
- Non protegge dal ripristino di una copia **vecchia** ma autentica.

## Scartato
- Database aperto direttamente nella cartella sincronizzata: il client lo sostituisce mentre è in
  uso e SQLite rifiuta poi le scritture.
- WebDAV dentro l'applicazione: il client della cartella fa già il trasporto.
- Fusione voce per voce: le sessioni cambiano di rado e sono personali.
