---
name: prova-gui
description: Avviare la GUI su un display virtuale, usarla con mouse e tastiera e guardarne le schermate. Usala per provare ogni modifica visibile prima di dichiararla funzionante.
---
# Prova della GUI

    (cd crates/gui/ui && npm run tauri -- build --debug --no-bundle)
    scripts/gui-test/gui.sh start            # database nuovo e isolato in /tmp/rsm-gui-test
    scripts/gui-test/gui.py sleep 6 shot /tmp/rsm-gui-test/1.png
    scripts/gui-test/gui.py click 690 400 type "testo" key Return sleep 2 shot /tmp/rsm-gui-test/2.png
    scripts/gui-test/gui.sh stop

Comandi di `gui.py`: `click X Y`, `rclick X Y`, `dbl X Y`, `move X Y`, `drag X1 Y1 X2 Y2`,
`type TESTO`, `key NOME` (anche `Control+Shift+l`), `down`/`up` per i modificatori, `sleep S`,
`shot FILE`,
`size W H` (ridimensiona la finestra: il minimo è 720×480). Lo schermo è 1200×760. Guarda sempre la schermata: le coordinate si ricavano da lì.

- Al primo avvio non c'è il vault: l'app chiede la master password (usane una di prova).
- Usa solo dati di prova: mai il database, gli export o le password veri dell'utente.
- Per due "computer" (sync) usa due `GUI_DIR` diversi, uno alla volta o su display diversi.
- Ferma solo ciò che hai avviato (`gui.sh stop`), mai con `pkill` per nome.
- Cambiare schermata non basta: verifica anche l'effetto (file, database, server).
