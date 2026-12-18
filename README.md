# Fieldbus Toolkit

Applicazione autonoma per prove di lettura tramite USB/RS485. Non richiede
NoWireOS, MQTT, VPN, Docker o Python sul computer dell'operatore. L'interfaccia
si apre nel browser predefinito e comunica soltanto con il processo locale su
127.0.0.1. Nessuna connessione agli impianti avviene all'avvio.

## Installazione

Pacchetti pubblici: https://github.com/somotechsrl/Fieldbus-Toolkit-Releases/releases/latest.
La repository pubblica ospita istruzioni e pacchetti, senza il checkout sorgente.

- Debian 12+ e Ubuntu 24.04+ amd64: installare il `.deb`, quindi aprire
  **Fieldbus Toolkit** dal menu applicazioni. Il pacchetto assegna automaticamente
  l'accesso agli adattatori seriali USB (`ttyUSB*` e `ttyACM*`) alla sessione
  desktop locale attiva tramite udev e systemd-logind, indipendentemente da marca
  e modello. La regola viene applicata anche alle porte già collegate e resta
  valida dopo riconnessione USB, riavvio e logout/login. Le sessioni SSH o senza
  desktop richiedono invece i permessi del gruppo della porta (di solito `dialout`).
- Windows 10/11 x64: installare il `.msi` e aprire **Fieldbus Toolkit** dal desktop
  o dal menu Start; disinstallazione dalle impostazioni Windows. In alternativa estrarre tutta la cartella ZIP e aprire
  **Fieldbus-Toolkit.exe**. Il programma è un eseguibile nativo, senza runtime
  aggiuntivi; la cartella `native` contiene i componenti SMA (YASDI). L'adattatore deve essere
  riconosciuto come porta COM in Gestione dispositivi; usare il driver firmato
  fornito dal produttore dell'adattatore quando necessario.

Filtrare i driver per **Azienda**, oppure scegliere **Tutte le aziende** per
consultare il catalogo completo. Caricando un profilo salvato il filtro si allinea
all’azienda del driver, conservando i parametri del profilo.

Selezionare modello, porta, indirizzi (anche `1-5,7,11-13`), velocità, parità,
bit dati/stop, timeout e limite complessivo. Gli adattatori cellulari riconosciuti
sono esclusi; su Linux vengono preferiti i nomi USB persistenti disponibili.
L’identità della porta viene ricontrollata prima dell’apertura: dopo una
rimozione o sostituzione occorre aggiornare la selezione. I profili senza
seriale USB verificabile richiedono una scelta esplicita dell’adattatore presente. Avviare il test. Arresto e timeout
terminano il processo di lettura e conservano i risultati già ricevuti. Il
pulsante **Chiudi applicazione** arresta anche il processo locale.

Con più indirizzi Unit/Slave i risultati compaiono in forma sintetica: una
riga per indirizzo con esito colorato e testuale (OK, parziale, errore, in
attesa o non letto), il numero di indirizzi riusciti e in errore e una legenda.
Un clic sulla riga, o sul pulsante «i» anche da tastiera, apre i valori letti e
la diagnostica di quell’indirizzo. Con un solo indirizzo la tabella mostra
direttamente i valori.

I profili possono essere preparati e salvati anche senza adattatore collegato;
la porta va selezionata prima della prova. I profili vengono creati direttamente nel programma, in SQLite con colonne
tipizzate e FK; non vengono importati dati o credenziali NoWireOS. Risultati
correnti e log possono essere esportati in CSV/testo. I risultati rimangono in
memoria fino alla chiusura o al nuovo test. Dalla 0.1.6 l’identità degli
adattatori è calcolata dal programma nativo: i profili seriali salvati con le
versioni precedenti chiedono una sola volta di riselezionare l’adattatore.

Il **manuale operativo** (PDF e HTML, con schermate reali) è incluso nei
pacchetti e allegato a ogni release, in ogni lingua disponibile; il pulsante
«Manuale» nella testata apre la copia nella lingua dell'interfaccia. Il modello
unico `docs/manuale/manual.html` prende i testi dai cataloghi
`docs/manuale/i18n/<codice>.json` (`it.json` è completo; una chiave assente in
un'altra lingua ripiega sull'italiano): per aggiungere una lingua basta un nuovo
catalogo. `tools/build-manual.py` genera `Fieldbus-Toolkit-manual-<codice>.html`
e `.pdf`, con schermate dell'interfaccia nella stessa lingua, avviando il
programma contro un simulatore Modbus TCP locale (immagine
`nowireos-playwright:local`, senza rete).

## Protocolli

- Le 61 mappe Modbus eseguibili del catalogo incluso, più configurazione
  generica. RTU e ASCII su seriale; TCP solo verso l'IP impostato dall'operatore.
  Funzioni di lettura 01/02/03/04. Registri a base zero, blocchi
  `indirizzo:quantità`: come nel motore condiviso, i blocchi oltre 125 elementi
  sono letti in finestre consecutive da 125 e quelli adiacenti vengono uniti
  finché stanno in una richiesta. Nessuna funzione di scrittura.
- Aree a estensione automatica (`extent: auto`): la mappa è un limite superiore; la prima eccezione 2 (indirizzo non
  valido) segna la fine dell'area, individuata per bisezione, e la parte leggibile
  viene mostrata come registri grezzi. Le altre eccezioni restano errori e non
  vengono ritentate inutilmente quando il dispositivo risponde con eccezione 2.
- Le mappe che richiedono un decoder scritto nel codice (`modbus.decoder.layout`,
  oggi il gateway Higeco GWC) sono considerate estensioni e restano fuori dal
  catalogo del Toolkit finché le estensioni non saranno definite; lo strumento
  di refresh le esclude e le elenca in `vendor/provenance.json`.
- Aurora proprietario, 8N1: stato, misure DSP, energia e identificazione, con
  recupero di eco/rumore/CRC e ritentativi. I dati parziali restano consultabili.
- Refusol USS su seriale, 8E1, indirizzi 0–31, usando la mappa condivisa esistente.
- SMA SMANet e SMAData1 attraverso la libreria ufficiale YASDI. Il numero di
  dispositivi attesi sostituisce Unit/Slave. Non è disponibile una traccia raw
  dei singoli byte per questo trasporto; sono disponibili risultati ed errori.
- SunSpec: lettura dei blocchi del profilo incluso e controllo della firma alla
  base selezionata. Non è una promessa di decodifica di tutti i modelli SunSpec.

I profili privi di mappa eseguibile o non seriali (JSON/IEC non implementati)
non vengono presentati come protocolli supportati. Le mappe sono una fotografia
verificabile del catalogo; la compatibilità con il firmware reale va collaudata.
I profili con decoder nel catalogo (oggi GoodWe) mostrano nomi, unità e scale
dichiarati; gli altri conservano indirizzi e valori grezzi, senza unità inventate.
Tipi dei campi con la stessa semantica del postprocessore dei server (IOTGate):
`unsigned`/`signed` a 16 bit, `ulong`/`slong` a 32 bit (anche `_cdab`, parola
bassa per prima), `uint64`/`int64`, `float` con ordine `abcd`/`badc`/`cdab`/`dcba`
e `string`. Per convenzione storica dei server la sequenza di byte scelta è letta
little-endian: un float IEEE-754 con parola alta per prima è `float_dcba`. I tipi
sconosciuti e i valori non finiti non vengono mostrati.
RTS e DTR sono configurabili per Aurora/Modbus/Refusol; SMA li gestisce tramite YASDI.
La traccia ha limiti di memoria dichiarati, con conservazione degli eventi recenti.

## Aggiornamento delle mappe Modbus

Il programma incorpora un pacchetto in formato 2 di una release di
Modbus-Maps (`vendor/modbus-maps`, con tag, data e SHA-256 in `release.json`),
verificato all'avvio con le stesse regole di un'importazione: è la fonte delle
mappe finché non se ne importa una più recente, e il ripiego con «Usa mappe
incorporate». Lo si aggiorna con `python3 tools/refresh-modbus-maps.py`
(ultima release, o `--tag`). Il catalogo condiviso di NoWireOS-U fornisce solo
la configurazione generica, i protocolli proprietari e gli attributi di motore
delle mappe note (per esempio il protocollo SunSpec); le sue mappe Modbus
assenti dal pacchetto restano disponibili soltanto per i profili salvati che le
usano. Il pulsante «Aggiorna DB
Modbus» in Configurazione mostra la fonte attiva e, su richiesta, confronta le
mappe installate con l'ultima release del repository **pubblico**
`somotechsrl/Modbus-Maps` (nuove, modificate, rimosse, alias), poi le
importa.
Nessuna credenziale: le release si scaricano anonimamente. Si usa **solo il
formato 2** (`manifest-v2.json`, `catalog-v2.json` e, se allineato, il
vocabolario inglese `fields_en.json`): gli asset del formato 1
(`manifest.json`, `catalog.json`) sono ignorati e una release che non
pubblica il formato 2 viene rifiutata.
- **Formato 2**: ogni mappa ha `reads` (una lettura per funzione 1–4),
  `decoder` (ogni campo con la funzione della propria lettura) e `writes`.
  Il test legge in sequenza tutte le letture della mappa sulla stessa
  connessione; il modulo mostra la prima. Cambiando la funzione nel modulo la
  prova diventa una lettura personalizzata singola. Le **scritture** sono
  verificate e scartate, mai salvate né offerte: le prove restano in sola
  lettura (il confronto indica quante sono state ignorate).
- **Vocabolario dei campi**: nomi canonici con unità, classe e descrizione in
  italiano e inglese. Nei risultati il circolino «i» accanto al campo ne mostra
  la descrizione nella lingua dell'interfaccia (anche schemi `{n}`,
  `_unit_<n>`, `_sf` e campi `x_` dei costruttori).
- Il pacchetto è verificato con il manifest (dimensione, SHA-256, versione,
  numero di mappe) e con le regole del motore; le estensioni sono escluse.
- Le mappe importate sono salvate in tabelle SQLite tipizzate (schema 5: mappe, letture e blocchi, campi del decoder
  con funzione, alias, vocabolario e testi per lingua) e
  restano attive ai riavvii; «Usa mappe incorporate» torna al catalogo del
  programma. I profili salvati su mappe rimosse restano utilizzabili.
- **Alias**: in Modbus-Maps una mappa ha una sola definizione; i nomi
  precedenti dei doppioni uniti sono i suoi `aliases`. Le voci di
  compatibilità del pacchetto (`alias_of`) sono verificate (copia identica
  della mappa che le dichiara) e poi unite alla mappa canonica, salvata con i
  propri alias in `catalog_map_aliases` (schema 4). Driver, check rapido e
  profili salvati con un nome precedente aprono la mappa canonica; il profilo
  passa al nome canonico al successivo salvataggio. Le mappe incorporate
  diventate alias non compaiono più come doppioni: il confronto le mostra come
  «Alias» con la mappa che le sostituisce.
- **Nuove versioni**: all'apertura dell'interfaccia e poi ogni ora il
  programma fa una richiesta anonima a ciascun repository pubblico (release del programma
  `somotechsrl/Fieldbus-Toolkit-Releases` e `somotechsrl/Modbus-Maps`) e, se c'è una
  versione più recente o una release di mappe diversa da quella attiva, lo
  segnala nella barra di stato. Ogni avviso compare una sola volta e mai
  durante un test in corso. Nulla viene scaricato o installato: il
  download e l'importazione delle mappe restano azioni esplicite; senza rete
  il controllo tace.
- **Check rapido**: una mappa completa può indicare con `check` la propria
  mappa di verifica (una richiesta breve con identità o stato e una misura
  viva). Con la casella «Check rapido» il server legge quella mappa: funzione
  e registri vengono dalla mappa rapida, non dal modulo; il collegamento è
  salvato come chiave esterna (`catalog_maps.check_map_id`) e i profili
  conservano i registri completi e il flag (`profiles.quick`). Le mappe rapide
  non compaiono come driver nell'elenco.

## Indipendenza e motore condiviso

Il programma è scritto in Rust. `vendor/fieldbus-core` contiene i lettori
Aurora, Refusol, Modbus, le finestre registri e la lettura per area e l'accesso
seriale: è un porting dei lettori Python condivisi di NoWireOS-U (`modbus.py`,
`legacy.py` e la parte di lettura di `driver_engine.py`), usato da interfaccia e worker senza copie nelle
schermate. `vendor/provenance.json` registra il commit di riferimento e lo
SHA-256 di ogni sorgente usata. `tools/refresh-shared-engine.py <checkout>
--commit <commit>` legge quel commit in sola lettura (`git show`), copia catalogo
e sorgenti YASDI e genera le tabelle dei protocolli; i parser vanno confrontati
con le sorgenti di riferimento prima di una nuova release. Non è una dipendenza
del programma: nessun checkout NoWireOS è necessario per costruirlo o usarlo.

YASDI è collegata dinamicamente (LGPL 2.1); sorgente originale e script delle
modifiche di compatibilità sono distribuiti insieme all'applicazione. Le patch
riguardano include Windows/MinGW, handle Windows, termios e inizializzazione
memoria. Non vengono installati driver kernel, servizi o regole VPN.

La porta seriale è riservata con un `flock` esclusivo, rilasciato dal sistema
anche quando il worker viene terminato per arresto o timeout.

## Sviluppo e build

Build e test avvengono nel container `packaging/Dockerfile.rust`, senza
dipendenze aggiunte all'host. Con l'immagine `fieldbus-toolkit:rust-windows`:

```sh
docker run --rm --network none -v "$PWD":/work fieldbus-toolkit:rust-windows \
  env CARGO_TARGET_DIR=/work/build/rust-target cargo test --locked --offline --workspace
```

I test coprono parser e trame del motore condiviso, configurazione, profili
SQLite, identità adattatore, diagnostica, esportazione CSV, worker reale su
pseudo-terminali e TCP simulati, job, timeout, arresto e rilascio della porta.
Nessun inverter o impianto reale viene interrogato.

Controlli dei pacchetti, nel container dopo la build:

- `python3 tests/deb_check.py` e `python3 tests/deb_usb_check.py`: contenuto del
  DEB, hook udev, binario distribuito e lettura RTU da un nodo USB simulato;
- `python3 tests/windows_check.py`: eseguibile Windows sotto Wine;
- `python3 tests/msi_check.py`, anche con `MSI_TEST_UPGRADE=1`: installazione,
  aggiornamento dall'MSI precedente senza file residui, riparazione, lettura
  Modbus TCP e disinstallazione;
- `xvfb-run -a python3 tests/msi_ui_check.py` (Docker con `--init`): finestre
  dell'installer, guidate da un piccolo programma Windows compilato con MinGW;
- `TOOLKIT_BINARY=… python3 tests/browser_check.py` in un'immagine Playwright:
  interfaccia a 1440 e 390 pixel.

Le build Windows sono provate con Wine: questo non sostituisce il collaudo con
un adattatore fisico su Windows. Wine 8 non include `bcryptprimitives.dll`,
presente in Windows 10/11 e richiesta dall'eseguibile: `tests/wine_prefix.py`
aggiunge una sostituta solo nel prefisso Wine di prova, mai nei pacchetti.

L'icona ha un'unica sorgente, `packaging/icon/fieldbus-toolkit.svg`;
`tools/render-icon.sh` rigenera nel container il file `.ico` per Windows.

L'installer MSI è generato da `tools/package-msi.py` nel container Rust.
L’installer crea il collegamento sul desktop pubblico, visibile a tutti gli utenti,
e mostra una schermata di completamento, annullamento o errore. Rieseguendo
l’installer si possono ripristinare anche i collegamenti mancanti.

La versione canonica è `fieldbus_toolkit/__init__.py`, accanto a interfaccia
web e catalogo inclusi nell'eseguibile: API, interfaccia, eseguibile Windows,
MSI e nomi dei pacchetti la riutilizzano. `python3 tools/release.py` incrementa
automaticamente la patch una sola volta, esegue i test e costruisce tutti i
pacchetti nei container, preparando i checksum della release.
`--bump minor` e `--bump major` scelgono l’incremento. `--prepare-only` prepara
soltanto la versione; `--reuse-version` ricostruisce quella corrente senza
incrementarla. Le build dei singoli pacchetti non incrementano la versione.
L’MSI rifiuta una build Windows con versione diversa dalla sorgente corrente.


I pacchetti Windows non sono firmati: possono comparire avvisi di editore
sconosciuto o SmartScreen. Occorre un certificato di firma software riconosciuto
per identificare l’editore; la firma non garantisce da sola l’assenza di avvisi
SmartScreen per un programma nuovo.
