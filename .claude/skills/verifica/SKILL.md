---
name: verifica
description: Controlli obbligatori prima di un commit in questo repo (fmt, clippy, test, audit, frontend). Usala prima di ogni commit e quando un controllo fallisce.
---
# Verifica prima del commit

    . ~/.cargo/env; export PATH=$HOME/.local/node/bin:$PATH   # se cargo o npm non sono nel PATH
    ./scripts/check.sh

Dura alcuni minuti. Il commit si fa solo se termina con successo: leggi il codice di uscita, non
solo le ultime righe.

Se tocchi SSH, SFTP o RDP aggiungi le prove con server veri (skill `prova-server`); se tocchi la
GUI provala a schermo (skill `prova-gui`).

## Quando fallisce
- `ld terminated with signal 7 [Bus error]` durante il link: quasi sempre disco pieno. Controlla
  `df -h .`; `target/debug` può superare i 40 GB.
- `cargo audit`: gli "allowed warnings" non fanno fallire. Una *vulnerabilità* sì: va risolta o
  portata al proprietario, mai ignorata di nascosto.
- clippy è con `-D warnings`: correggi la causa, non aggiungere `allow` senza un motivo scritto.
- `npm run check` fallisce anche per gli avvisi Svelte.
