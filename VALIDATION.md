# Collaudo Fieldbus Toolkit 0.1.2

Pacchetti per Linux amd64 e Windows x64, preparati in container isolati.

- 14 test automatici: configurazione, mappe, profili SQLite e integrità referenziale, identità adattatore, Aurora, Modbus RTU/ASCII/TCP, Refusol, timeout e arresto.
- 4 test seriali ripetuti con il worker Linux distribuito nel pacchetto.
- Applicazione Linux compilata: enumerazione di una porta simulata, controllo identità, lettura RTU su tre indirizzi e due blocchi, chiusura pulita.
- Interfaccia verificata in Chromium a 1440 e 390 pixel: allineamento, barra di stato stabile, paginazione, dettagli accessibili, autorizzazione locale e ricaricamento pagina.
- Runtime Windows x64 verificato con Wine: catalogo, SQLite, enumerazione, API locale, lettura TCP da worker Windows, timeout del processo bloccato e chiusura della connessione.
- Installer MSI x64 verificato in un container Wine separato: installazione in Program Files, corrispondenza SHA-256 dei 192 file, collegamento nel menu Start, self-test, lettura Modbus TCP simulata e disinstallazione di file e collegamento.
- MSI 0.1.1: aggiunto il collegamento desktop, verificato con installazione pulita, aggiornamento da MSI 0.1.0 (rimozione della precedente registrazione) e disinstallazione di entrambi i collegamenti. Il runtime applicativo resta 0.1.0. Firma digitale non disponibile: gli avvisi di sicurezza Windows non sono stati eliminati né verificati tramite Wine.
- MSI 0.1.2: destinazione esplicita sul desktop pubblico mediante API Windows; interfaccia MSI nativa con conferma finale. Verificati in Wine con display virtuale annullamento, installazione, conferma effettiva, ripristino del collegamento cancellato alla reinstallazione e rimozione. Verificato aggiornamento da 0.1.1.
- Dalla 0.1.2 programma e installer leggono una sola versione. Preparazione release con incremento automatico; le build individuali conservano la versione corrente.
- Helper nativi YASDI compilati per Linux e Windows; caricamento verificato. Su Linux verificato anche il rilascio della porta dopo timeout.

Le prove usano pseudo-terminali e simulatori locali: non certificano la comunicazione con ogni modello e firmware del catalogo. Il collaudo con adattatore USB/RS485 fisico e inverter reale resta da eseguire su entrambe le piattaforme. Wine non sostituisce un collaudo su Windows fisico. Nessuna operazione su router, VPN o impianti remoti.

Il launcher Windows non è firmato digitalmente. Distribuire l’intera cartella estratta, compreso il runtime.

## Aggiornamento 0.1.3 — 2 dicembre 2026

- Aggiunto filtro Azienda ricavato dal catalogo, con Tutte le aziende; conserva driver e parametri quando compatibili e si riallinea caricando un profilo.
- Configurazione e Risultati affiancati e della stessa altezza su desktop; pannelli impilati su mobile. Barra di stato condivisa sotto i pannelli e Traccia comunicazione a tutta larghezza.
- Campi di configurazione raggruppati, numerici compatti, parametri seriali su una riga desktop. Indicazioni accessibili per intervalli e liste Unit/Slave.
- 16 test automatici superati in container; verifiche Chromium a 1440 e 390 pixel superate sia dalle sorgenti sia dal binario Linux distribuito. Controllati tutti i filtri azienda, conservazione parametri, caricamento profilo con filtro diverso, normalizzazione di 1-5,6,7,8, altezze desktop, layout mobile e barra di stato stabile.
- Pacchetti DEB, ZIP Windows e MSI generati con tools/release.py, versione unica 0.1.3 e checksum in build/release-0.1.3/SHA256SUMS.

## Aggiornamento 0.1.4 — 2 dicembre 2026

- Popup diagnostico con Unit/Slave, driver, collegamento e trasporto del test effettivamente eseguito.
- Errori identici raggruppati dal worker con tutti i blocchi di registri coinvolti; riconoscimento del diniego di accesso e indicazioni sui permessi. Nessuna modifica automatica ai permessi della porta.
- Dettaglio tecnico e messaggio originale integrale in sezioni espandibili. Componente di apertura condiviso per informazioni, parametri e diagnostica; testo inserito come testo DOM.
- 18 test automatici superati in container. Chromium desktop/mobile: raggruppamento, dettagli completi, assenza di overflow, apertura da tastiera, Escape e pulizia del contenuto passando tra diversi popup.

## Aggiornamento 0.1.5 — 2 dicembre 2026

- DEB con regola udev generale per adattatori USB `ttyUSB*` e `ttyACM*`: accesso gestito da systemd-logind per la sessione desktop locale attiva, senza vincoli di marca o modello. Ricaricamento delle regole e applicazione alle porte presenti durante la configurazione; installazioni offline rinviano l'applicazione all'avvio.
- Documentazione e diagnostica aggiornate: distinti accesso desktop automatico e permessi effettivi per sessioni SSH/senza desktop. La regola opera anche a riconnessione USB e cambio sessione; non è stato eseguito un logout forzato dell'utente per il collaudo.
- 18 test automatici superati in container. Verificati dal DEB estratto regola distribuita, hook con udev disponibile/offline, aggiornamento e rimozione, self-test del binario. Lettura RTU simulata dal binario distribuito su tre unità e due blocchi; interfaccia Chromium a 1440 e 390 pixel superata.
- MSI: aggiornamento da 0.1.4, corrispondenza di 193 hash, menu Start e desktop pubblico, riparazione, self-test, lettura Modbus TCP simulata e disinstallazione verificati con Wine in container.
- Installazione locale aggiornata a 0.1.5; regola validata con udevadm e permessi lettura/scrittura verificati sulle due porte presenti senza aprire gli adattatori o interrogare impianti. Pacchetti DEB, MSI e ZIP Windows con checksum in `build/release-0.1.5/SHA256SUMS`.

## Aggiornamento 0.1.6 — 16 dicembre 2026

- Applicazione riscritta in Rust: eseguibile nativo unico per Linux e Windows, senza runtime Python. DEB 1,7 MB (prima 8,5 MB), MSI 3,1 MB (prima 13,2 MB). Motore di protocollo `vendor/fieldbus-core`, porting dei lettori condivisi di NoWireOS-U al commit 125df82, con hash delle sorgenti in `vendor/provenance.json`; tabelle, catalogo e sorgenti YASDI rigenerati identici da quel commit.
- Risultati multi-indirizzo in forma sintetica: una riga per indirizzo con esito OK, parziale, errore, in attesa o non letto (pallino colorato e testo), totali e legenda; popup per indirizzo con valori e diagnostica, apribile da clic, tastiera e tocco.
- Porta seriale riservata con `flock` esclusivo, rilasciato anche quando il worker viene terminato. Il precedente `TIOCEXCL` restava attivo dopo l'arresto forzato: verificato che il test di regressione fallisce con il vecchio comportamento.
- Output non strutturato del worker conservato nel log; suggerimento completo sui permessi; valori interi del catalogo e di SMA senza parte decimale.
- Icona dell'applicazione: SVG unico per menu Linux, favicon, eseguibile Windows, collegamenti e voce MSI in Installazione applicazioni.
- 42 test `cargo test` in container: trame Modbus RTU/ASCII/TCP, Aurora con eco e rumore, Refusol 8E1, parser, configurazione, profili SQLite con FK e piano di esecuzione, identità adattatore, diagnostica, CSV, worker reale su pseudo-terminali e TCP, job, budget, arresto, chiusura.
- Pacchetti: DEB (solo binario nativo, versione, icona, hook udev, self-test); binario del DEB su nodo USB simulato con quattro indirizzi, uno muto; Windows sotto Wine (API, profili, worker TCP su due indirizzi, timeout, chiusura) superato 3 volte su 3 dopo un caso isolato di chiusura oltre 15 s non più riprodotto; MSI con aggiornamento dalla 0.1.5 Python senza file residui, 13 hash, riparazione, lettura Modbus TCP e disinstallazione; finestre dell'installer; interfaccia Chromium a 1440 e 390 pixel.
- Wine 8 non fornisce `bcryptprimitives.dll` (ProcessPrng), richiesta dalla libreria standard Rust e presente in Windows 10/11: i controlli Windows aggiungono una DLL sostitutiva solo nel prefisso Wine di prova. Non è inclusa nei pacchetti; il collaudo su Windows fisico resta da eseguire.
- I profili seriali salvati con versioni precedenti chiedono una volta di riselezionare l'adattatore (identità calcolata dal programma nativo).
- Installazione locale aggiornata da 0.1.5 a 0.1.6: runtime Python rimosso, self-test superato, database profili esistente aperto senza migrazione, collegamento nei preferiti GNOME già presente con la nuova icona. Nessun adattatore o impianto interrogato.

## Allineamento motore condiviso — 16 dicembre 2026 (non ancora rilasciato)

- Motore allineato a NoWireOS-U `00d9294` (quattro commit dopo `125df82`), letto in sola lettura con `tools/refresh-shared-engine.py`, ora esteso a `driver_engine.py`. Hash in `vendor/provenance.json`; tabelle Aurora/Refusol invariate.
- Indirizzi: espressione unica con etichetta (`Modbus`, `USS Refusol`), stessi messaggi del motore e limite di 2048 caratteri.
- Registri: blocchi oltre 125 elementi divisi in finestre (`0:2000` diventa 16 richieste), mappa limitata a 4096 caratteri; prima venivano rifiutati.
- Eccezioni Modbus con codice tipizzato: l'eccezione 2 non viene ritentata e, con `extent: auto`, chiude l'area con bisezione. Su TCP un'eccezione non forza più la riconnessione, perché la risposta è completa.
- Catalogo: 61 mappe eseguibili, nuova `contrel-emm-simplified` (EMM µD3). `higeco-gwc` (area float con decoder a layout) è esclusa come estensione da definire, insieme alla nota di sorgente che cita gli impianti; esclusione registrata in `vendor/provenance.json`. Il decoder dei layout Higeco è un modulo dei server (`shared/drivers/higeco_gwc.py`) e non è portato: il Toolkit mostra i registri grezzi dell'area.
- Interfaccia: logo Studio Rizzi in alto a sinistra su targhetta chiara; testata allineata al bordo delle schede (prima era calcolata su 1200 px mentre la pagina arriva a 1600).
- Decoder del catalogo: tipi `signed`, `ulong`/`slong` (anche `_cdab`), `uint64`/`int64` e `float_abcd/badc/cdab/dcba`, con la semantica del postprocessore IOTGate (verificata con valori noti, per esempio 49,9 come `float_dcba`). Prima ogni campo numerico veniva letto come intero senza segno. I float sono mostrati con la rappresentazione f32 più breve.
- 46 test `cargo test` superati, compresi bisezione, area che termina esattamente su una finestra, errori diversi dall'eccezione 2 e worker reale su un dispositivo TCP con area di 310 registri; interfaccia Chromium superata a 1440 e 390 pixel. Pacchetti non ricostruiti.

## Aggiorna DB Modbus — 16 dicembre 2026 (non ancora rilasciato)

- Repository privato con chiave di accesso; pacchetto verificato con il
  manifest e con il motore; chiavi sconosciute rifiutate invece di essere perse.
- Database schema 2 (migrazione dalla 1): `map_catalogs`, `catalog_maps`,
  `catalog_blocks`, `map_decoders`, `decoder_fields`, `decoder_registers` con
  chiavi esterne; tabella `drivers` ora aggiornata (prima `INSERT OR IGNORE`).
- `cargo test --workspace`: 51 test superati, incluso un finto GitHub privato
  (chiave errata, verifica, importazione, persistenza al riavvio, ritorno alle
  mappe incorporate, chiave mai restituita).
- `browser_check` superato a 1440 e 390 px in quattro esecuzioni consecutive:
  dialogo senza scorrimento orizzontale, «i» circolari, controlli alla stessa
  altezza, barra di stato e dialogo a dimensioni stabili con errore di rete.
  Corrette nel test due corse con il polling (legenda iniziale, risultati
  simulati).

## Release 0.1.8 — 16 dicembre 2026

Comprende l'allineamento del motore condiviso, i tipi signed/float del decoder
e l'esclusione delle estensioni (0.1.7, mai pubblicata), il dialogo della
traccia, «Aggiorna DB Modbus» e il manuale operativo.

- `tools/release.py`: test in container superati, manuale generato con
  schermate reali, DEB, ZIP e MSI costruiti.
- `deb_check`, `deb_usb_check`, `windows_check`, `msi_check` (anche
  aggiornamento dalla versione precedente) superati.
- Installazione locale da 0.1.7 a 0.1.8: `--version` 0.1.8, self-test OK;
  migrazione del database profili alla versione 2 provata prima su una copia
  (schema 2, nessuna chiave esterna orfana).
- Nessun adattatore, impianto o GitHub reale interrogato: il repository
  Modbus-Maps non esiste ancora, la verifica delle mappe è provata con un
  finto GitHub locale.

## Release 0.1.9 — 16 dicembre 2026

Le mappe Modbus si scaricano dalle release pubbliche di `somotechsrl/Modbus-Maps`,
senza chiave di accesso. Build con `tools/release.py`, controlli `deb_check`,
`deb_usb_check`, `windows_check`, `msi_check` (con aggiornamento) superati;
installazione locale 0.1.9 con self-test OK. Il pacchetto della bozza
Modbus-Maps (80 mappe) è stato verificato e importato da questa versione
tramite un GitHub simulato in locale; la prova su GitHub reale segue la prima
release del repository.

## Italiano e inglese — 16 dicembre 2026

Interfaccia e manuale bilingui tramite cataloghi: `fieldbus_toolkit/i18n/<lingua>.json`
per il programma, `docs/manuale/i18n/<lingua>.json` per il manuale. Una nuova
lingua si aggiunge con un file per catalogo, senza modificare il codice.

- `cargo test`: 58 test superati (motore 11, unitari 29, server 11, worker 7).
- `browser_check` superato a 1440 e 390 px, anche con l'interfaccia in inglese.
- Manuali IT ed EN (HTML e PDF) generati con schermate reali nella rispettiva
  lingua; stesse 161 chiavi e stessi segnaposto nei due cataloghi.

## Release 0.1.10 — 16 dicembre 2026

Interfaccia e manuale in italiano e inglese. Build con `tools/release.py`
(58 test, manuali IT/EN, DEB, ZIP, MSI), `deb_check`, `deb_usb_check`,
`windows_check`, `msi_check` (anche aggiornamento) superati; installazione
locale 0.1.10 con self-test OK.

## Check rapido — 16 dicembre 2026

Casella «Check rapido» che legge la mappa di verifica collegata dal campo
`check` di Modbus-Maps. Schema SQLite 3 (`catalog_maps.check_map_id` con chiave
esterna, `profiles.quick`), migrazioni da 0, 1 e 2.

- `cargo test`: 61 test superati, compresa la prova completa su server con
  GitHub e dispositivo Modbus TCP simulati (una sola richiesta, funzione 4,
  registri della mappa rapida, valori decodificati) e il profilo che conserva
  i registri completi.
- `browser_check` superato a 1440 e 390 px: casella disattivata senza
  collegamento, valori della mappa rapida e ripristino, nessuno spostamento di
  scheda, barra di stato e riga comandi, casella 16×16 e «i» circolare.

## Release 0.1.11 — 16 dicembre 2026

Check rapido. Build con `tools/release.py` (61 test, manuali IT/EN, DEB, ZIP,
MSI), `deb_check`, `deb_usb_check`, `windows_check`, `msi_check` (anche
aggiornamento) superati; installazione locale 0.1.11 con self-test OK.
Verifica e importazione della release reale Modbus-Maps `v2026.12.16.2`
(118 mappe, 45 driver con mappa rapida); check rapido di `sungrow-default` su
dispositivo TCP simulato: una sola richiesta (funzione 4, 4989:22), 7 campi
decodificati. Modbus-Maps è solo letto: nessuna scrittura dal Toolkit.

## Release 0.1.12 — 16 dicembre 2026

Alias di Modbus-Maps e avviso di nuove versioni. Build con `tools/release.py`
(64 test, manuali IT/EN, DEB, ZIP, MSI), `deb_check`, `deb_usb_check`,
`windows_check`, `msi_check` (anche aggiornamento da 0.1.11) superati.
Release reale Modbus-Maps `v2026.12.16.4`: 122 voci verificate, 112 mappe
uniche, 10 alias risolti alla mappa canonica senza doppioni nel catalogo.
Avviso di aggiornamento in Chromium a 1440 e 390 pixel (IT/EN) con GitHub
simulato: barra di stato a 64/80 px invariati, scorrimento interno su mobile,
nessuno scorrimento orizzontale. Modbus-Maps è solo letto.

## Release 0.1.13 — 16 dicembre 2026

Formato 2 di Modbus-Maps e controllo orario delle nuove versioni. Build con
`tools/release.py` (68 test, manuali IT/EN, DEB, ZIP, MSI), `deb_check`,
`deb_usb_check`, `windows_check`, `msi_check` (anche aggiornamento da 0.1.12)
superati. Release reale `v2026.12.16.10`: formato 2 con 120 mappe, 1280
scritture scartate, vocabolario di 191 voci tradotto per intero; formato 1 e
formato 2 equivalenti. Prova completa con GitHub simulato in formato 2 e
dispositivo TCP: registri e bobine sulla stessa connessione, campi decodificati.
Chromium a 1440 e 390 pixel (IT/EN) sul binario di release: circolino «i» dei
campi 22×22 px, righe su una linea, avviso orario senza ripetizioni né sopra un
test in corso, barra di stato 64/80 px invariata. Modbus-Maps è solo letto.

## Release 0.1.14 — 16 dicembre 2026

Correzione: il pacchetto Modbus-Maps `v2026.12.16.17` marca le mappe di check
rapido con `role: "check"` e la 0.1.13 lo rifiutava («chiave non supportata:
role»). Il ruolo è ora validato e salvato in `catalog_maps.role` (schema v6).
Build con `tools/release.py` (70 test, manuali IT/EN, DEB, ZIP, MSI) e
`deb_check` superati. Pacchetto reale verificato: 121 mappe, 45 con ruolo
«check», 48 collegamenti `check`, 1280 scritture scartate, estensione
`higeco-gwc` esclusa. Binario installato su una copia del database profili
reale: migrazione 5 → 6, verifica e import da GitHub riusciti, nessuna
violazione di chiave esterna. Nessuna modifica all'interfaccia. Prima della
pubblicazione superati anche `windows_check`, `msi_check` (aggiornamento dalla
0.1.13) e `deb_usb_check`. Modbus-Maps è solo letto.

## Release 0.1.15 — 18 dicembre 2026

Solo mappe Modbus-Maps in formato 2: nessun ripiego sul formato 1 nelle
importazioni e pacchetto formato 2 `v2026.12.16.17` (121 mappe, vocabolario
IT/EN) incorporato nel programma in `vendor/modbus-maps`, verificato come
un'importazione. Il catalogo NoWireOS-U fornisce solo driver generico,
protocolli proprietari e attributi di motore. Corretto il filtro Azienda che
mostrava aziende con le sole mappe di check rapido (elenco driver vuoto).
Build con `tools/release.py` (73 test, manuali IT/EN, DEB, ZIP, MSI);
`deb_check`, `deb_usb_check`, `windows_check`, `msi_check` con aggiornamento
dalla 0.1.14 superati; `browser_check` a 1440 e 390 px superato. Installata
sulla workstation (DEB, `dpkg -V` integro, self-test OK) e nella VM Incus
`windows11` (MSI silenzioso da 0.1.2, self-test, menu Start e desktop
pubblico). Modbus-Maps è solo letto.
