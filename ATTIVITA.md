# Registro delle attività — Fieldbus-Toolkit

Registro delle attività svolte dagli agenti (Claude Code, Codex) in questo
progetto. Regole in `PlatformIO/AGENTS.md`, sezione «Registro delle attività
per progetto». Voci più recenti in alto, in forma estesa; nessun segreto.

## Voci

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
