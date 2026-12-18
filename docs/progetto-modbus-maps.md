# Progetto Modbus-Maps — mappe Modbus unificate e aggiornabili senza ricompilare

Bozza del 16 dicembre 2026. Ambito: IOTGate, NoWireOS-U, Fieldbus-Toolkit.
Rilievo eseguito in sola lettura; nessun repository modificato.

## Obiettivo

Una sola fonte delle mappe Modbus (registri, funzione, aree, decoder, fonti
documentali), pubblicata come pacchetto dati con versione, in un repository **pubblico**
letto dalle applicazioni senza credenziali. I tre
progetti la caricano a runtime: correggere o aggiungere una mappa non richiede
di ricompilare né di rilasciare le applicazioni. Il motore (letture, finestre,
aree, tipi del decoder) resta nel codice e cambia solo per nuove capacità.

Perimetro deciso:

- **Solo Modbus** (RTU, ASCII, TCP; funzioni di lettura). I protocolli
  proprietari (Aurora, Refusol, SMA/YASDI) e le loro tabelle restano nel codice
  del motore di ciascun progetto e non fanno parte della fonte mappe.
- **Una sola fonte** su GitHub, in un progetto separato dai consumatori.
- **Tre consumatori**: IOTGate, NoWireOS-U (Linux, Teltonika, ESP32) e
  Fieldbus-Toolkit.
- Le **estensioni** (mappe che richiedono decoder scritti nel codice, oggi
  Higeco GWC) sono escluse finché non ne viene definito il modello.

## Situazione attuale

Esiste già un canale a runtime per i registri di acquisizione:

`NoWireOS-U/shared/drivers/catalog.json` → `export_modbus_bundle.py` →
commit manuale in `somotechsrl/NoWireOs-U-Config/modbus-catalog` → IOTGate
(`workers/modbus_catalog.py`, `GET /api/nowireos/modbus/manifest` e
`/catalog/<version>`) → dispositivi (`current.json` / `previous.json`).

| Consumatore | Oggi | Lacune |
|---|---|---|
| NoWireOS-U Linux | Catalogo nel pacchetto + `current.json` remoto fuso all'avvio e dopo ogni aggiornamento; validazione schema, dimensione, SHA-256; rollback | Nessuna firma; aggiornamento solo manuale (console/RPC) |
| NoWireOS-U Teltonika | Scarica e valida `current.json` | **Nessuno lo legge**: console e runtime usano la copia dell'ipk; le righe salvate copiano i registri in UCI e non seguono le correzioni |
| NoWireOS-U ESP32 | Catalogo remoto su SPIFFS con precedenza sulla copia nel firmware; rollback | URL e token fissati in compilazione; dimensione non verificata; rotazione file non atomica; decoder di layout solo compilati |
| IOTGate | Distribuisce il pacchetto (ETag, token opzionale) | Decoder da JSON copiato nell'immagine (redeploy) e da import manuale nelle tabelle MySQL; mappe Solis/SolaX/SMA scritte negli script di import, fuori dal catalogo; nessuna migrazione versionata dello schema |
| Fieldbus-Toolkit | Catalogo incorporato con `include_str!` | Ogni mappa richiede ricompilazione e release; la tabella `drivers` usa `INSERT OR IGNORE` e non aggiorna né rimuove i driver modificati |

Copie non allineate rilevate: il pacchetto pubblicato su NoWireOs-U-Config ha
60 mappe (16 novembre), la sorgente 62 (mancano `contrel-emm-simplified` e
`higeco-gwc`); anche `shared/drivers/dist/catalog.json` è indietro.

## Proposta

### 1. Repository pubblico `somotechsrl/Modbus-Maps`

Decisione finale dell'utente (16 dicembre 2026): **tutto Modbus-Maps è
pubblico** — mappe, strumenti, storia e release — perché una chiave di accesso
complicava troppo l'uso. Le applicazioni scaricano le release senza
credenziali. Ipotesi precedenti (repository privato con chiave, oppure release
pubbliche separate) sono superate.

- Una mappa per file (`maps/<costruttore>/<modello>.json`): revisioni leggibili
  e conflitti rari. Profili di connessione in un file dedicato.
- Per ogni mappa: nome stabile, costruttore, modello, funzione, registri,
  `extent`/`batch`, decoder (campi tipizzati o layout), profilo di connessione
  e **provenienza**: documento del costruttore (URL, revisione, SHA-256) e
  stato di verifica (`documento`, `simulatore`, `dispositivo` con data,
  firmware). Essendo tutto pubblico, nessun nome di impianto o cliente entra
  nel repository: né nelle mappe né nella provenienza.
- Schema JSON versionato e validatore; prova di lettura con simulatore per
  ogni mappa; GitHub Actions su ogni pull request.
- Le mappe Solis/SolaX/SMA oggi negli import di IOTGate vengono migrate qui.
- Ogni mappa dichiara le **capacità del motore** richieste (per esempio
  `extent:auto`): un consumatore che non le ha la ignora e la segnala, invece
  di leggerla in modo errato.
- Le mappe che richiedono codice dedicato (decoder a layout come Higeco GWC)
  sono **estensioni**: per ora restano fuori dal pacchetto dati; il loro
  modello (moduli, distribuzione, firma) è da definire.

### 2. Pacchetto dati

- Pubblicazione con tag (`vAAAA.MM.GG[.N]`) come release GitHub **pubblica** di
  `Modbus-Maps`: asset `catalog.json` (formato attuale di
  `export_modbus_bundle`) e `manifest.json` (versione = SHA-256[:16],
  SHA-256, dimensione, numero mappe, capacità richieste, commit sorgente).
- Schema 2 compatibile con l'attuale 1 (stessi campi `maps[].modbus`, più
  decoder completi, profili e provenienza); i consumatori esistenti continuano
  a funzionare durante la migrazione.
- Integrità: HTTPS più SHA-256 e dimensione del manifest, e validazione con le
  regole del motore prima dell'uso. Una firma Ed25519 del manifest (chiave
  pubblica nei consumatori, privata solo nella pipeline) è il passo successivo
  consigliato, dato che il pacchetto è pubblico.
- A ogni commit e release un controllo automatico rifiuta nel repository
  testi che identificano impianti o clienti (per esempio le note «due impianti
  CCI» o «Villa Giardino» presenti oggi in sorgenti e decoder legacy).

### 3. Distribuzione

IOTGate scarica le release pubbliche (invece dei commit manuali in NoWireOs-U-Config, che resta per le
configurazioni dei datalogger), verifica SHA-256 e schema e serve manifest e
pacchetto come oggi, mantenendo la versione precedente per i rollback. I
dispositivi NoWireOS continuano a usare il canale IOTGate esistente con il
proprio token: nessun accesso
diretto a GitHub (certificati ESP32, reti chiuse).

### 4. Consumatori

| Consumatore | Modifiche |
|---|---|
| NoWireOS-U Linux | Riceve da IOTGate; aggiornamento pianificato opzionale oltre a quello manuale; copia nel pacchetto come ripiego |
| NoWireOS-U Teltonika | Console e runtime leggono il catalogo fuso (ipk + `current.json`); le righe salvate conservano il nome del driver e risolvono i registri alla lettura, non una copia in UCI |
| NoWireOS-U ESP32 | URL e token configurabili; verifica della dimensione; rotazione atomica; i layout restano compilati e sono dichiarati come capacità |
| IOTGate | Import automatico di ogni nuova versione nelle tabelle tipizzate `Maps_Modbus`/`Maps_Modbus_Regs` (con `word_registers` come colonna o tabella collegata, non JSON); migrazioni versionate dello schema; i decoder smettono di arrivare dall'immagine |
| Fieldbus-Toolkit | **Realizzato** (16 dicembre 2026, non ancora rilasciato): pulsante «Aggiorna DB Modbus» in Configurazione con stato, confronto installata/GitHub (nuove, modificate, rimosse, alias); dalla 0.1.13 formato 2 (letture multiple, vocabolario, scritture ignorate); poi esclusivamente formato 2, senza ripiego sul formato 1, e pacchetto formato 2 di una release incorporato nel programma al posto delle mappe del catalogo NoWireOS-U (non ancora rilasciato) e importazione su azione esplicita, senza credenziali; catalogo incorporato come ripiego e ritorno con un clic; mappe in tabelle SQLite tipizzate (driver, blocchi, campi decoder) aggiornate a ogni import, senza JSON nel database; versione del catalogo visibile in interfaccia |

### 5. Flusso di una modifica

Pull request su Modbus-Maps → validazione, simulatore e revisione → tag →
release pubblica → IOTGate la rileva → aggiornamento dei dispositivi (manuale o
pianificato) con rollback; il Toolkit la importa su richiesta. Nessuna
ricompilazione dei tre progetti.

## Migrazione

1. **Fatto il 16 dicembre 2026:** repository pubblico https://github.com/somotechsrl/Modbus-Maps
   (checkout `PlatformIO/Modbus-Maps`), 81 mappe da NoWireOS-U, IOTGate, PVPortal e proposta
   Contrel con provenienza e validatore; prima release `v2026.12.16` (80 mappe, versione
   `6a862172e97b803a`), verificata e importata dal Toolkit 0.1.9 su GitHub reale. CI da aggiungere.
2. Ripubblicare subito il pacchetto attuale (oggi fermo a 60 mappe).
3. IOTGate: lettura delle release pubbliche, import automatico dei decoder,
   migrazione delle mappe Solis/SolaX/SMA.
4. NoWireOS-U: verifiche su Linux ed ESP32, correzione Teltonika; la sorgente in
   `shared/drivers` diventa una copia generata o viene sostituita dal
   pacchetto incorporato al rilascio.
5. Fieldbus-Toolkit: import a runtime, tabelle tipizzate, correzione della
   tabella `drivers`.

## Decisioni aperte

- Spostare la fonte autorevole da NoWireOS-U a Modbus-Maps (decisione dei
  responsabili di NoWireOS-U).
- Firma Ed25519 del manifest e custodia della chiave di firma.
- Aggiornamento dei dispositivi: solo manuale o anche pianificato.
- PVPortal (driver nativi in `pvportal/native_drivers`, mappe importate dal
  vecchio PHP) è una fonte da unire, su indicazione dell'utente del 16 dicembre
  2026, e **quarto consumatore** (deciso lo stesso giorno). PVPortal è in
  produzione: l'adeguamento come consumatore è rinviato a un intervento
  pianificato separato, da non avviare insieme alla creazione di Modbus-Maps.
- Estensioni (decoder a layout, oggi Higeco GWC): come descriverle,
  distribuirle e caricarle nei tre progetti. Fino ad allora sono escluse dal
  Toolkit e dal pacchetto dati.
