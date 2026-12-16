# Fieldbus Toolkit

Applicazione autonoma per prove di lettura tramite USB/RS485. Non richiede
NoWireOS, MQTT, VPN, Docker o Python sul computer dell'operatore. L'interfaccia
si apre nel browser predefinito e comunica soltanto con il processo locale su
127.0.0.1. Nessuna connessione agli impianti avviene all'avvio.

## Installazione

Pacchetti pubblici: https://github.com/somotechsrl/Fieldbus-Tookit/releases/latest.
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
  **Fieldbus-Toolkit.exe**. Il runtime è incluso. L'adattatore deve essere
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

I profili possono essere preparati e salvati anche senza adattatore collegato;
la porta va selezionata prima della prova. I profili vengono creati direttamente nel programma, in SQLite con colonne
tipizzate e FK; non vengono importati dati o credenziali NoWireOS. Risultati
correnti e log possono essere esportati in CSV/testo. I risultati rimangono in
memoria fino alla chiusura o al nuovo test.

## Protocolli

- Le 60 mappe Modbus eseguibili del catalogo incluso, più configurazione
  generica. RTU e ASCII su seriale; TCP solo verso l'IP impostato dall'operatore.
  Funzioni di lettura 01/02/03/04. Registri a base zero, blocchi
  `indirizzo:quantità`, massimo 125 elementi per blocco. Nessuna funzione di scrittura.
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
Solo il profilo GoodWe con decoder incluso mostra i nomi/scalature dichiarati;
gli altri profili conservano gli indirizzi e i valori grezzi, senza unità inventate.
RTS e DTR sono configurabili per Aurora/Modbus/Refusol; SMA li gestisce tramite YASDI.
La traccia ha limiti di memoria dichiarati, con conservazione degli eventi recenti.

## Indipendenza e motore condiviso

`vendor/fieldbus_core-*.whl` contiene soltanto i lettori condivisi Aurora,
Refusol e Modbus. La sorgente canonica è registrata con commit e SHA-256 in
`vendor/provenance.json`; il codice di protocollo non viene ricopiato nelle
schermate. Il wheel incluso rende anche la build riproducibile senza un
checkout di NoWireOS. `tools/refresh-shared-engine.py` è uno strumento opzionale
per aggiornare quel componente dal progetto sorgente, non una dipendenza del programma.

YASDI è collegata dinamicamente (LGPL 2.1); sorgente originale e script delle
modifiche di compatibilità sono distribuiti insieme all'applicazione. Le patch
riguardano include Windows/MinGW, handle Windows, termios e inizializzazione
memoria. Non vengono installati driver kernel, servizi o regole VPN.

## Sviluppo e build

Build e test avvengono in container, senza dipendenze aggiunte all'host.
I Dockerfile sono in `packaging/`. Compilare la libreria nativa con
`tools/build-native.sh linux|windows`, poi usare `tools/package-linux.sh` e
`tools/package-windows.py`. Il runtime Windows ufficiale è verificato tramite
SHA-256 prima dell'estrazione. Il catalogo e le versioni delle dipendenze sono inclusi.

Le prove automatiche usano pseudo-terminali e server locali. Le build Windows
sono inoltre provate con Wine nel container. Questo non sostituisce il collaudo
con un adattatore fisico su Windows: nessun inverter o impianto reale viene
interrogato durante la preparazione.

Per generare l'installer MSI dalla build Windows completa usare
`packaging/Dockerfile.msi` e `python tools/package-msi.py` nel container.
`python tests/msi_check.py` verifica in Wine installazione, integrità dei file,
menu Start e desktop, lettura Modbus TCP simulata e disinstallazione.
Con `MSI_TEST_UPGRADE=1` verifica anche l’aggiornamento dall’MSI precedente.
L’installer crea il collegamento sul desktop pubblico, visibile a tutti gli utenti,
e mostra una schermata di completamento, annullamento o errore. Rieseguendo
l’installer si possono ripristinare anche i collegamenti mancanti.

La versione canonica è `fieldbus_toolkit/__init__.py`: API, interfaccia,
metadati Python, eseguibile Windows, MSI e nomi dei pacchetti la riutilizzano.
`python tools/release.py` incrementa automaticamente la patch una sola volta e
costruisce tutti i pacchetti nei container, preparando i checksum della release.
`--bump minor` e `--bump major` scelgono l’incremento. `--prepare-only` prepara
soltanto la versione; `--reuse-version` ricostruisce quella corrente senza
incrementarla. Le build dei singoli pacchetti non incrementano la versione.
L’MSI rifiuta una build Windows con versione diversa dalla sorgente corrente.

Per il collaudo grafico nei container usare `--init` con Docker e avviare
`xvfb-run -a python tests/msi_ui_check.py`: verifica annullamento, installazione,
conferma finale, ripristino dell’icona alla reinstallazione e disinstallazione.

I pacchetti Windows non sono firmati: possono comparire avvisi di editore
sconosciuto o SmartScreen. Occorre un certificato di firma software riconosciuto
per identificare l’editore; la firma non garantisce da sola l’assenza di avvisi
SmartScreen per un programma nuovo.
