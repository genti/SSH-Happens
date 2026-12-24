# Interfaccia: analisi e regole

## Analisi del tema (2026-12-22)
| Problema trovato | Prima | Ora |
|---|---|---|
| Testo sui pulsanti principali, tema scuro | contrasto 3,68:1, sotto il minimo di 4,5 | 5,17:1 |
| Bordo dei campi quasi invisibile | 1,21:1 scuro, 1,23:1 chiaro (minimo 3) | 3,58:1 e 4,76:1 |
| Testo secondario attenuato con trasparenza, illeggibile sulla riga selezionata | `opacity: 0.6` | colori pieni, verificati |
| Comandi del riquadro sovrapposti al testo del terminale, semitrasparenti | in sovraimpressione | barra del titolo con nome, host e stato |
| Stato della connessione visibile solo leggendo il terminale | nessuno | pallino colorato (in connessione, collegata, chiusa) |
| Colori ANSI predefiniti poco leggibili su fondo bianco | palette di xterm | palette dedicate e contrasto minimo 4,5 |
| Testo del terminale non ridimensionabile | fisso | Ctrl + / - / 0 |
| Elenco sessioni di larghezza fissa | 300 px | trascinabile e nascondibile |

## Regole
- I colori stanno solo in `ui/src/app.css` e `ui/src/lib/theme.ts`; `theme.test.ts` controlla
  i contrasti WCAG AA.
- Niente `<style>` in linea in `index.html`: Tauri irrigidirebbe la CSP e il terminale
  perderebbe font e colori. Il CSS della splash è in `public/splash.css`.
- I cursori sono in `ui/public/cursors`, disegnati da `scripts/cursors.py`: i temi di sistema
  possono non averli.
- Ciò che cambia il comportamento della tastiera (scrittura in diretta) deve essere sempre visibile.

## Non valutato
Nessuna prova con utenti, con lettori di schermo o su schermi ad alta densità.

## Logo
`ui/public/logo.svg` è provvisorio. Per il logo definitivo si sostituisce il file (oppure si passa
un PNG quadrato di almeno 1024 px) e si esegue `./scripts/logo.sh`; la splash usa `logo.svg`.
