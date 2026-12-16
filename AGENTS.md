# Fieldbus Toolkit

- Applicazione indipendente: nessun NoWireOS installato, servizio, VPN, MQTT o credenziale di impianto a runtime.
- Eseguire build e test in container. Non installare dipendenze sull'host.
- Nessun contatto con impianti o adattatori fisici senza richiesta esplicita: test con simulatori e pseudo-terminali.
- Trasporti e protocolli riusano il componente fieldbus-core incluso in vendor, generato dalle sorgenti condivise; non copiare parser nelle schermate.
- Prove in sola lettura. Non esporre comandi Modbus di scrittura, reboot o reset.
- Profili in SQLite con colonne tipizzate, chiavi numeriche interne e FK; niente documenti JSON serializzati nel database.
- Messaggi operativi solo nella barra di stato condivisa a dimensioni stabili. Verificare desktop e mobile.
- Versione unica in `fieldbus_toolkit/__init__.py`: ogni nuova release usa `python tools/release.py` per incrementarla automaticamente una sola volta e costruire tutti i pacchetti nei container. Non mantenere versioni applicative o installer separate e non pubblicare pacchetti modificati sotto una versione già rilasciata. Per ripetere una build della release ancora in preparazione usare `--reuse-version`.
