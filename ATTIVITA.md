# Registro delle attività — Fieldbus-Toolkit

Registro delle attività svolte dagli agenti (Claude Code, Codex) in questo
progetto. Regole in `PlatformIO/AGENTS.md`, sezione «Registro delle attività
per progetto». Voci più recenti in alto, in forma estesa; nessun segreto.

## Voci

### 2026-12-18 — Sorgenti pubblici, release spostate, repository Releases eliminato

Su richiesta dell’utente («elimina *Releases e rendi Fieldbus-Kit pubblico»,
poi scelta «sposta poi elimina» e conferma che il repository da rendere
pubblico è `somotechsrl/Fieldbus-Toolkit`, non FX-Kit). Prima del cambio di
visibilità la cronologia (38 commit) è stata controllata per password,
chiavi, token e indirizzi interni: nulla trovato. `somotechsrl/Fieldbus-Toolkit`
è ora PUBBLICO. Le 14 release (0.1.0–0.1.15, 72 file) sono state scaricate da
`Fieldbus-Toolkit-Releases`, verificate per dimensione (la vecchia repository
non forniva SHA-256; un file della 0.1.5 è stato riscaricato dopo un errore di
rete) e ricreate con titoli e note originali nel repository dei sorgenti.
Nuovi tag: `v0.1.12` (2989bb6), `v0.1.13` (c5b7484); `v0.1.0`, `v0.1.1`,
`v0.1.2`, `v0.1.4`, `v0.1.5` puntano allo snapshot iniziale 5050eb8, perché i
loro sorgenti precedono questa cronologia (indicato nelle note). Verifica
anonima: tutti i 72 file con SHA-256 identico alle copie scaricate, `latest` =
v0.1.15, download del DEB senza login HTTP 200. Poi `Fieldbus-Toolkit-Releases`
è stato ELIMINATO (irreversibile). `src/updates.rs` e `README.md` puntano ora a
`somotechsrl/Fieldbus-Toolkit`; Website e descrizione del repository
aggiornati. 73 test superati nel container. Push di `main` e dei tag eseguito.
Conseguenza aperta: le copie già installate (≤ 0.1.15) interrogano ancora il
vecchio indirizzo, ora inesistente, e non segnaleranno nuove versioni finché
non si installa la prossima release (fallimento silenzioso previsto dal
codice). Copia locale delle release in uno scratchpad temporaneo della sessione.

### 2026-12-18 — Repository dei pacchetti rinominato in Fieldbus-Toolkit-Releases

Su richiesta dell’utente il repository pubblico dei pacchetti
`somotechsrl/Fieldbus-Tookit` è stato rinominato su GitHub in
`somotechsrl/Fieldbus-Toolkit-Releases` (`gh repo rename`). Il vecchio
indirizzo API risponde con 301 verso il nuovo, quindi le versioni già
installate (fino alla 0.1.15) continuano a vedere gli aggiornamenti. Aggiornati
`src/updates.rs` (costante `RELEASES`) e `README.md`; le voci storiche di questo
registro conservano il vecchio nome. Nel repository sorgenti
`somotechsrl/Fieldbus-Toolkit` il campo Website punta ora a
`https://github.com/somotechsrl/Fieldbus-Toolkit-Releases/releases/latest`.
`cargo test --locked --offline --workspace` nel container
`packaging/Dockerfile.rust` (immagine ricostruita): 73 test superati. Nessuna
nuova release: il nuovo indirizzo entrerà nel programma con la prossima.
Nessun push.

### 2026-12-18 — Installazione della 0.1.15 su windows10

Su richiesta dell’utente («installalo anche su windows10»). La VM Incus
`windows10`, spenta, è stata avviata (Guest Agent pronto in circa 10 s) e
lasciata accesa. Presente la 0.1.4, non in esecuzione. MSI 0.1.15 copiato
tramite QEMU Guest Agent in `C:\Windows\Temp` (SHA-256 identico) e installato
con `msiexec /qn`, uscita 0: registrata soltanto la 0.1.15, self-test OK,
collegamenti in menu Start e desktop pubblico, cartella di installazione con i
soli 17 file della 0.1.15 (nessun residuo della 0.1.4, aggiornamento da
questa versione mai provato prima). MSI temporaneo rimosso, log
`C:\Windows\Temp\fieldbus-toolkit-0.1.15-install.log` conservato. Nessuna
tastiera inviata alla console.

### 2026-12-18 — Release 0.1.15, installazione e pubblicazione

Su richiesta dell’utente («fai la release e installala», «anche su windows»,
«poi fai il deploy su github»). Release 0.1.15 con `tools/release.py` (73 test
superati, manuali IT/EN, DEB, ZIP, MSI); controlli nel container `deb_check`,
`deb_usb_check`, `windows_check` e `msi_check` con `MSI_TEST_UPGRADE=1` dalla
0.1.14, tutti superati (la prima esecuzione di `msi_check` era senza la
variabile di aggiornamento ed è stata ripetuta). DEB installato sulla
workstation con apt: `dpkg -V` integro, self-test OK. L’istanza 0.1.14 già
aperta (PID 3635638), senza test in corso, è stata poi chiusa con SIGTERM su
richiesta dell’utente e il programma riaperto dal collegamento del menu:
0.1.15 attiva (PID 3795333). Windows: nella VM Incus `windows11` (accesa; `windows10` spenta e
non toccata) l’MSI è stato copiato tramite QEMU Guest Agent in
`C:\Windows\Temp` (SHA-256 identico) e installato con `msiexec /qn`, uscita 0,
sopra la 0.1.2 presente: registrata 0.1.15, self-test OK, collegamenti in menu
Start e desktop pubblico; MSI temporaneo rimosso, log
`C:\Windows\Temp\fieldbus-toolkit-0.1.15-install.log` conservato. Nessuna
tastiera inviata alla console. Pubblicazione: release `v0.1.15` sul
repository pubblico dei pacchetti somotechsrl/Fieldbus-Tookit (DEB, MSI, ZIP,
manuali, SHA256SUMS) e push di `main` e del tag annotato `v0.1.15` su
somotechsrl/Fieldbus-Toolkit.

### 2026-12-18 — Pacchetto Modbus-Maps formato 2 incorporato nel programma

Su richiesta dell’utente («incorpora un pacchetto v2 di Modbus-Maps nel
programma»), dopo la voce precedente. Nuovo `tools/refresh-modbus-maps.py`:
scarica anonimamente da una release pubblica di somotechsrl/Modbus-Maps
(l’ultima o `--tag`) `manifest-v2.json`, `catalog-v2.json` e `fields_en.json`,
li controlla col manifest e li scrive in `vendor/modbus-maps` con
`release.json` (tag, data, SHA-256). Incorporata la release v2026.12.16.17
(versione ec6222e206ded95c, 122 voci, 121 mappe più l’estensione esclusa
higeco-gwc). Modbus-Maps solo letto. In `src/catalog.rs` il pacchetto incluso
è verificato come un’importazione (`BUNDLED`) e fornisce mappe e vocabolario
del catalogo incorporato; il catalogo NoWireOS-U resta per driver generico,
protocolli proprietari e attributi di motore (protocollo SunSpec di
sma-sunspec). Le sue sei mappe Modbus assenti dal pacchetto (contrel-emm-pv,
contrel-emu-8di, huawei-sunspec, sunguard-sensor, sunguard-stringbox,
zucchetti-zcs-sunspec) restano solo per i profili salvati che le usano
(«orphaned»), anche con le mappe incorporate. Ruolo, check e alias del
pacchetto sostituiscono quelli precedenti invece di sommarsi. Il worker usa
solo il catalogo condiviso più la voce risolta dal server. Interfaccia: fonte
«Incorporate v2026.12.16.17» con versione del pacchetto. Corretto un difetto
emerso nel controllo browser e già latente con le mappe importate: l’azienda
«SunSpec», con la sola mappa di check rapido sunspec-common-check, compariva
nel filtro con elenco driver vuoto; ora l’elenco aziende esclude come i driver
le mappe di check rapido (funzione comune `checkTargets`). `browser_check`
adeguato (mappa di check reale, legenda a quattro voci, etichette) e superato
a 1440 e 390 px due volte di seguito; un’esecuzione intermedia era fallita
una volta sul circolino dei risultati e non si è ripetuta. Test Rust nel
container superati (41 + 14 + 7 + 11), con il nuovo
`the_embedded_maps_are_the_bundled_format_two_release`. Nessuna release né
installazione. AGENTS.md del progetto, README e
`docs/progetto-modbus-maps.md` aggiornati.

### 2026-12-18 — Solo mappe Modbus-Maps in formato 2

Su richiesta dell’utente («modifica in modo che usi solo le mappe v2») il
Toolkit non ripiega più sul formato 1 delle release Modbus-Maps. In
`src/catalog.rs` `fetch` scarica soltanto `manifest-v2.json` e
`catalog-v2.json` (più `fields_en.json` se presente) e rifiuta una release
che non li pubblica («Release senza mappe in formato 2»); `verify` accetta
solo manifest e pacchetti con `schema_version` 2; `normalize` non ha più il
ramo del formato 1 e il bersaglio di ogni `check` deve sempre avere
`role: "check"`. Il catalogo incorporato (copia del catalogo NoWireOS-U,
sezione `modbus`) resta il ripiego interno ed è invariato: non è un pacchetto
Modbus-Maps. Test unitari e di integrazione convertiti al formato 2; nuovi
test `format_one_bundles_are_refused` e `releases_without_format_two_are_refused`.
Messaggi aggiunti a `i18n/it.json` ed `en.json`; README e
`docs/progetto-modbus-maps.md` aggiornati. `cargo test --locked --offline
--workspace` nel container superato (40 + 14 + 7 + 11). Nessuna release, né
installazione, né verifica grafica: l’interfaccia non cambia. Cartella non
versionata `proposals/` lasciata intatta.

### 2026-12-16 — Pubblicazione della 0.1.14 su GitHub

Su richiesta dell’utente («aggiorna i packages su GitHub») la 0.1.14 è stata
pubblicata come release `v0.1.14` del repository pubblico dei pacchetti
somotechsrl/Fieldbus-Tookit, quello controllato dall’avviso di aggiornamento
dell’applicazione. Allegati: DEB, MSI, ZIP, manuali IT/EN e SHA256SUMS. Note
di rilascio in italiano e in inglese, sullo stesso modello della 0.1.13. Prima
della pubblicazione sono stati eseguiti nel container `windows_check`,
`msi_check` con aggiornamento dalla 0.1.13 e `deb_usb_check`, tutti superati.
I tre controlli vanno eseguiti come root nel container: con `-u` dell’utente
fallisce la preparazione di Wine o del finto `/dev/ttyUSB`. Dopo la
pubblicazione l’API `releases/latest` restituisce `v0.1.14` e i file
scaricati corrispondono a SHA256SUMS. Inviati su somotechsrl/Fieldbus-Toolkit
il ramo `main` (fino a f253d0d) e il tag annotato `v0.1.14` sul commit
bf54441.

### 2026-12-16 — Release 0.1.14: ruolo «check» delle mappe Modbus-Maps

L’utente ha chiesto di aggiornare l’installazione locale. La 0.1.13 era già
installata e integra, ma «Update Modbus DB» falliva con «Map abb-pro33-check:
key not supported by this version: role». Il pacchetto Modbus-Maps
v2026.12.16.17 (commit 5ae780a di Modbus-Maps) introduce `role: "check"` nel
formato 2. Corretto `src/catalog.rs`: il ruolo è accettato solo con il valore
«check»; nel formato 2 deve averlo il bersaglio di ogni `check`, e una mappa
con un ruolo non ha a sua volta un `check`. Il ruolo è propagato in merge e
confronto e salvato nella nuova colonna tipizzata `catalog_maps.role` con il
vincolo CHECK (migrazione `schema-v6.sql`). Aggiunti test unitari e di
roundtrip SQLite. Commit 5234a33 della correzione, release 0.1.14 con
`tools/release.py` (tutti i test superati) e `deb_check` superato. DEB
installato sulla workstation con apt (`dpkg -V` integro). Su una copia del
database profili reale, la 0.1.14 installata ha migrato lo schema da 5 a 6 e
ha importato da GitHub la release v2026.12.16.17 (121 mappe, 45 con ruolo,
nessuna violazione FK). Non rieseguiti `windows_check` e `msi_check`, né
controlli grafici: l’interfaccia non è cambiata. Le istanze 0.1.13 aperte
dall’utente sono state poi chiuse su sua richiesta (nessun test in corso) e
l’applicazione è stata riaperta dal collegamento del menu: 0.1.14 attiva,
database profili reale migrato allo schema 6. L’utente ha confermato che
«Update Modbus DB» ora funziona. Il vincolo di Modbus-Maps «role ammesso solo se una mappa lo
indica» non è controllato dal Toolkit, perché le estensioni sono escluse dal
pacchetto. Cartella non versionata `proposals/` lasciata intatta.

### 2026-12-16 — Creazione del registro

Registro creato in applicazione della regola generale «Registro delle attività
per progetto» richiesta dall’utente per tutti i progetti sotto PlatformIO.
Nessuna attività precedente riportata: lo storico anteriore è nella cronologia
git e negli AGENTS.md.
