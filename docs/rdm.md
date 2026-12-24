# Import da Remote Desktop Manager

GUI: menu File › Importa › Da Remote Desktop Manager. TUI: tasto `R`.

## Cosa esportare
Dalla cartella da migrare, **comprese le voci di credenziali** usate dalle sessioni:
- il file `.rdm` (non protetto da password): struttura, tipo, host e collegamenti alle credenziali;
- il CSV **con le password**: le password del `.rdm` sono cifrate da RDM e non vengono lette.

Il CSV contiene le password in chiaro: cancellalo dopo l'import.

## Cosa diventa cosa
| Remote Desktop Manager | Qui |
|---|---|
| Cartelle (`A\B`) | cartelle annidate |
| SSH Shell, RDP | sessioni SSH e RDP |
| Voce di credenziali condivisa | profilo |
| Credenziali nella sessione | credenziali proprie |

Le sessioni già presenti (stessa cartella e nome) vengono saltate. Gli altri tipi di voce sono
ignorati con un avviso. Le credenziali non incluse nell'export lasciano la sessione
su "eredita dalla cartella".

## Verifiche
Provato su un export reale di 7 sessioni (RDP e SSH) senza le voci di credenziali.
La lettura delle voci di credenziali condivise è provata solo su file costruiti nei test:
serve un export che le contenga per confermare i nomi dei campi.
