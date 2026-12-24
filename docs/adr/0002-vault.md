# 0002 - Vault

Stato: accettata (2026-12-22)

- Master password (minimo 10 caratteri) -> Argon2id -> chiave di cifratura della chiave (KEK).
- Chiave dati casuale (DEK), salvata cifrata con la KEK: cambiare master password non
  richiede di ricifrare tutto.
- Ogni segreto è cifrato con XChaCha20-Poly1305; i dati autenticati includono tipo e id del
  record e nome del campo, così un valore cifrato non può essere spostato altrove.
- Argon2id: 64 MiB, 3 passaggi, 1 corsia. Parametri salvati nel database e limitati in
  lettura. Nessuna calibrazione automatica.
- Si cifrano **solo i segreti** (scelta del proprietario). Metadati (nomi, host, username,
  note, percorsi) in chiaro in SQLite, consultabili a vault bloccato.

## Limiti accettati
- I metadati non sono nemmeno autenticati: chi può scrivere nel database può cambiare
  l'host di una sessione per farsi inviare la password alla prossima connessione. La
  verifica delle host key (fase 2) lo rende visibile: l'host risulterebbe sconosciuto e
  chiederebbe conferma. La conferma va mostrata prima di inviare qualsiasi credenziale.
- L'azzeramento della memoria è "dove possibile": i buffer interni di SQLite, del parser CSV
  e dell'interfaccia non sono sotto controllo.
