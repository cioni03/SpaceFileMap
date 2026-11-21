# Release e aggiornamenti

## Prima release

1. Il repository di distribuzione deve essere **pubblico**: il client non usa token. Attiva GitHub Actions, consenti `contents: write` al job di pubblicazione e verifica che eventuali ruleset consentano la creazione del tag. Non servono segreti aggiuntivi. Il workflow deve essere presente sul branch predefinito.
2. Apri **Actions → Release → Run workflow**, scegli il branch sorgente e inserisci una versione stabile nuova, per esempio `1.2.3` (senza `v`, niente zeri iniziali, componenti da 0 a 65535 per le risorse Windows). Per collaudare la build, seleziona **dry_run**: i pacchetti e `SHA256SUMS.txt` saranno scaricabili dagli artifact del run, ma non verranno creati tag o release.
3. Per pubblicare davvero, esegui il workflow con **dry_run** disattivato. Le tre build usano lo stesso commit, impostano la versione in `Cargo.toml` e nella sola voce `spacefilemap` di `Cargo.lock` e compilano con `--locked`. Il branch e le versioni delle dipendenze non vengono modificati. Il checkout non usa Tauri: non ci sono configurazioni Tauri da aggiornare.
4. Solo dopo il successo di tutti i pacchetti, il workflow crea la bozza `v1.2.3`, carica i tre pacchetti e `SHA256SUMS.txt`, poi la pubblica come release stabile più recente. GitHub crea il tag sul commit della build se non esiste. Usa versioni crescenti. Il workflow non sovrascrive release o bozze: in caso di upload interrotto, controlla la bozza rimasta e rimuovila prima di riprovare. Non rimuovere tag o release già pubblicati per riutilizzare un numero.

I nomi degli asset (`SpaceFileMap-macOS.dmg`, `SpaceFileMap-Windows.exe`, `SpaceFileMap-Linux.AppImage`) restano uguali tra le release per i link GitHub `/releases/latest/download/` del README. Tag e metadati dei pacchetti riportano la versione. L’updater riconosce anche i precedenti nomi con versione.

### Firma macOS e permessi delle cartelle

Per far riconoscere a macOS la stessa app tra due release, firma entrambe con un certificato **Developer ID Application** dello stesso team, mantenendo il bundle ID `io.github.spacefilemap`. Esporta il certificato con la chiave privata in un `.p12` protetto da password. Configura i segreti Actions `MACOS_CERTIFICATE_P12_BASE64` (il `.p12` codificato in base64) e `MACOS_CERTIFICATE_PASSWORD`. Il workflow importa il certificato in un portachiavi temporaneo, firma e verifica il bundle prima di creare il DMG. Senza i due segreti usa una firma ad hoc: macOS può richiedere nuovamente il consenso dopo un aggiornamento. La firma non è una notarizzazione.

Per collaudare l’accesso, copia il bundle in Applicazioni e aprilo dal Finder. Premi **Scrivania**: deve partire l’analisi senza aprire il selettore, salvo l’eventuale richiesta di accesso di macOS. Poi ripeti con **Aggiorna** e dopo aver riaperto l’app. Verifica anche che annullare **Sfoglia…** non avvii analisi e che una scansione della Home non chieda l’accesso a Scrivania, Documenti o Download. Se il servizio Finder era stato attivato con una versione precedente, rimuovilo e riattivalo dall’app prima di provarlo. Per verificare il mantenimento del consenso dopo un aggiornamento, usa due pacchetti firmati con la stessa identità.

## Installazione: cosa è supportato

| Piattaforma | Comportamento |
|---|---|
| Linux x86_64 | Installazione automatica solo dall’AppImage distribuito: il file deve appartenere all’utente, essere scrivibile e risiedere su un filesystem che supporta hard link e sostituzione atomica. Nessun `sudo`. Per build da sorgente, altri tipi di installazione o filesystem non adatti, usa il link alla release. |
| macOS, Intel e Apple Silicon | Download manuale del DMG universale. Chiudi l’app e sostituisci il bundle tramite Finder. Nessuna modifica a Gatekeeper. |
| Windows x86_64 | Download manuale dell’EXE portatile. Chiudi quello precedente prima di sostituirlo. Nessuna modifica a SmartScreen. |

Il footer, il confronto numerico e le risorse dei pacchetti usano la stessa versione di build; il tag GitHub aggiunge soltanto `v`. Il controllo all’avvio interroga l’API delle release pubbliche, con timeout. Non propone downgrade, bozze, prerelease o pacchetti per piattaforme e architetture non supportate. L’opzione di salto salva il tag nel file `SpaceFileMap/skipped-update` della directory di configurazione dell’utente.

Su Linux, **Aggiorna** scarica in una directory privata accanto all’AppImage. Prima di offrire **Installa e riavvia**, controlla nome, URL HTTPS, dimensione, SHA-256 pubblicato dall’API GitHub e intestazione AppImage x86_64. Puoi continuare a usare l’app durante il download; il riavvio richiede conferma a scansioni terminate. Un download non valido lascia l’app aperta e il file originale al suo posto. L’installazione sostituisce il file allo stesso percorso, mantenendo una copia precedente fino al riavvio. Se il nuovo processo non parte o termina subito, il file precedente viene ripristinato. Se il ripristino non è possibile, l’errore indica il percorso della copia conservata. Non è un controllo di salute dopo il riavvio: non copre problemi che emergono più tardi.

[L’updater ufficiale Tauri](https://v2.tauri.app/plugin/updater/#signing) richiede firme per gli aggiornamenti e non consente di disabilitarne la verifica. Questo progetto non usa quel plugin né gestisce chiavi dedicate. HTTPS e SHA-256 verificano il download rispetto a quanto pubblicato da GitHub: **il checksum non è una firma** e non protegge da un account o repository compromesso. Se GitHub non fornisce un digest utilizzabile, l’app offre solo la pagina della release. I pacchetti non acquisiscono una firma o una notarizzazione tramite questo meccanismo.

## Collaudo tra due versioni

1. Esegui `cargo test --locked` e lancia due build **dry_run** con versioni successive (`1.2.3` e `1.2.4`). Verifica i checksum e controlla il footer di entrambi i pacchetti. Su macOS e Linux puoi anche leggere la versione con `--version` sull’eseguibile o AppImage.
2. Per provare il controllo GitHub completo, usa **solo con autorizzazione** un repository pubblico di collaudo. Il workflow incorpora il repository in cui gira; per build locali di test puoi impostare `SPACEFILEMAP_UPDATE_REPOSITORY=proprietario/repo`. Pubblica lì `1.2.3`, avviala e verifica che non ci sia popup. Pubblica poi `1.2.4`: riaprendo `1.2.3` deve comparire la proposta. Usa un profilo di prova separato per evitare di conservare preferenze di salto nel profilo normale.
3. Seleziona **Salta questa versione** e riapri `1.2.3`: non deve riproporre `v1.2.4`. Per provare anche l’installazione fra le stesse due versioni, rimuovi dal profilo di prova il file `skipped-update` e riapri `1.2.3`. Verifica anche che, senza connessione, l’app si avvii e possa eseguire una scansione.
4. Su Linux, avvia l’AppImage da un percorso scrivibile, inizia una scansione lunga, poi premi **Aggiorna**. Il riavvio deve restare disattivato finché il lavoro non è terminato. Premi **Installa e riavvia**: si deve aprire `1.2.4` dallo stesso percorso e non proporre ulteriori aggiornamenti. Su macOS e Windows, il pulsante deve aprire GitHub senza chiudere né sostituire l’app.
5. I test automatici simulano checksum errato, download troncato o troppo grande, sostituzione fallita, mancato avvio e conservazione del backup se non è ripristinabile. Non serve modificare asset online per provarli.
