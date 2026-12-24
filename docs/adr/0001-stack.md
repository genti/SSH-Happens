# 0001 - Stack e dipendenze

Stato: accettata (2026-12-22)

| Ambito | Scelta | Versione | Licenza | Note |
|---|---|---|---|---|
| Toolchain | Rust stable | 1.100.1 | - | IronRDP richiede >= 1.94 |
| SSH | russh | 0.66.2 | Apache-2.0 | agent Unix, named pipe e Pageant presenti nei sorgenti; forwarding dinamico (SOCKS) da scrivere sopra direct-tcpip |
| ssh config | ssh2-config | 0.10.0 | MIT | |
| Database | rusqlite (bundled) | 0.44.0 | MIT | scelto al posto di sqlx: app locale, API sincrona sufficiente |
| KDF / AEAD | argon2, chacha20poly1305 | 0.6.0, 0.11.0 | MIT/Apache-2.0 | XChaCha20-Poly1305 |
| Memoria | zeroize, secrecy | 1.9.2, 0.10.3 | MIT/Apache-2.0 | |
| CSV | csv | 1.4.0 | MIT/Unlicense | |
| Casualità | getrandom, rand | 0.4.4, 0.10.5 | MIT/Apache-2.0 | |
| Passphrase | EFF Large Wordlist | - | CC BY 3.0 US | inclusa nel repo; parole inglesi |
| KeePass | keepass | 0.18.9 | MIT | scrittura KDBX4 dietro `save_kdbx4`, dichiarata sperimentale |
| Fuzzy | nucleo-matcher | 0.3.1 | MPL-2.0 | ultima versione del 2024 |
| TUI | ratatui, crossterm | 0.30.2, 0.29.0 | MIT | |
| GUI | tauri | 2.13.1 | MIT/Apache-2.0 | la 3.0 è in alpha: esclusa |
| Frontend | svelte, @xterm/xterm, vite | 5.63.0, 6.0.0, 8.4.5 | MIT | |
| TypeScript | 6.0.x | 6.0.3 | Apache-2.0 | non la 7: typescript-eslint 8.77 richiede < 6.1 |
| RDP integrato | ironrdp | 0.19.0 | MIT/Apache-2.0 | pre-1.0, non integrato (ADR 0003) |

Nota di build: russh usa di default aws-lc-rs; se la build Windows crea problemi si usa la feature `ring`.

Aggiunte durante lo sviluppo: tokio, tokio-rustls e sha2 (sonda del certificato RDP), arboard
(appunti), dirs, rpassword, rustix (terminale Unix), tauri-plugin-dialog.

SFTP: russh-sftp 4.0.0 (Apache-2.0), per il trasferimento file; è il protocollo usato oggi anche da
`scp`. Import da Remote Desktop Manager: roxmltree 0.21 (MIT/Apache-2.0), che rifiuta le DTD.
