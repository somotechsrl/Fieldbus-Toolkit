# Fieldbus Toolkit

- Applicazione indipendente: nessun NoWireOS installato, servizio, VPN, MQTT o credenziale di impianto a runtime.
- Eseguire build e test in container. Non installare dipendenze sull'host.
- Nessun contatto con impianti o adattatori fisici senza richiesta esplicita: test con simulatori e pseudo-terminali.
- Applicazione Rust. Build e test (`cargo test --locked --offline --workspace`) nel container `packaging/Dockerfile.rust`.
- Trasporti e protocolli usano solo il crate `vendor/fieldbus-core`, porting Rust dei lettori condivisi di NoWireOS-U: commit e SHA-256 delle sorgenti in `vendor/provenance.json`. Aggiornarlo con `tools/refresh-shared-engine.py`, che legge NoWireOS-U in sola lettura, e confrontare i parser con le sorgenti di riferimento. Non modificare NoWireOS-U da questo progetto e non copiare parser nelle schermate.
- Mappe Modbus solo dal formato 2 di Modbus-Maps (sola lettura, release pubbliche): il pacchetto incorporato è in `vendor/modbus-maps`, aggiornato con `tools/refresh-modbus-maps.py`; nessun ripiego sul formato 1.
- Prove in sola lettura. Non esporre comandi Modbus di scrittura, reboot o reset.
- Profili in SQLite con colonne tipizzate, chiavi numeriche interne e FK; niente documenti JSON serializzati nel database.
- Messaggi operativi solo nella barra di stato condivisa a dimensioni stabili. Verificare desktop e mobile.
- Versione unica in `fieldbus_toolkit/__init__.py`: ogni nuova release usa `python3 tools/release.py` per incrementarla automaticamente una sola volta e costruire tutti i pacchetti nei container. Non mantenere versioni applicative o installer separate e non pubblicare pacchetti modificati sotto una versione già rilasciata. Per ripetere una build della release ancora in preparazione usare `--reuse-version`.
