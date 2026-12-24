---
name: rilascio
description: Rilasciare una versione e pubblicarla nel registro privato o nelle Releases di GitHub. Usala quando si chiede di rilasciare, pubblicare o aggiornare l'app installata.
---
# Rilascio

Si rilascia da `develop`, con i sorgenti puliti e le novità in `CHANGELOG.md` sotto
"Unreleased". Versione: minore per le funzioni nuove, di correzione per i soli difetti.

    ./scripts/release.sh X.Y.Z          # aggiorna la versione, esegue i controlli, commit e tag

## Registro privato (di tutti i giorni)

    git push origin develop vX.Y.Z
    ./scripts/package.sh                # deb e AppImage, solo quando il proprietario chiede di compilare
    ./scripts/publish.sh                # con la sua conferma; solo da HEAD = tag, sorgenti puliti

Indirizzo e token stanno in `~/.config/rsm/registry.env`: non stamparli in file tracciati e non
passare il token come argomento. Dopo la pubblicazione scarica senza credenziali e confronta
(codice 200, stesso `sha256sum`, `dpkg-deb -f FILE Version`), poi dai il comando `curl` di
AGENTS.md.

## Releases di GitHub (solo quando chiede di inviare là)

L'invio avvia la CI (`.github/workflows/build.yml`); con un tag compila per Linux, Windows e macOS
e crea una release **in bozza** con i pacchetti e `SHA256SUMS`. La bozza si pubblica con la sua
conferma (`gh release edit vX.Y.Z --draft=false --latest`): `ssh-happens --update` prende da lì
l'ultima pubblicata.

La PR `develop` -> `main` non fa parte del rilascio: si apre solo dopo la prova manuale e la
conferma, e il merge lo fa il proprietario.
