---
name: prova-server
description: Test di integrazione contro server veri in Docker (SSH, SFTP, RDP). Usala quando tocchi protocols, l'autenticazione, le host key, il trasferimento file o RDP.
---
# Prove con server veri

    ./scripts/test-ssh.sh     # OpenSSH in Docker
    ./scripts/test-rdp.sh     # xrdp: client esterno e client nel riquadro (serve anche xvfb)

Servono Docker. Gli script rimuovono i propri container: non toccare gli altri container della
macchina.

I test che richiedono un server sono `#[ignore]` e leggono porte e chiavi da variabili
d'ambiente impostate dagli script: aggiungendo un file di test, aggiungilo anche allo script.

Per un server a mano durante le prove dalla GUI, guarda in `scripts/test-ssh.sh` come vengono
costruiti e avviati l'immagine e il container. `docker pause` simula un server che non risponde.

Cosa queste prove non coprono: Windows vero (RDP), server SSH diversi da OpenSSH, reti lente.
Dillo quando riporti il risultato.
