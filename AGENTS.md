# Peersus: contract

Peersus trimite fișiere și text între dispozitive, numai când cel care primește spune da. Este un workspace Rust, cu interfața pe Xen și extensii opționale. Pe larg: [`docs/`](docs/README.md).

**Stadiu: sursă publică în dezvoltare, fără o lansare susținută.** Un build `release` nu dă voie de publicare, de etichetă sau de altă versiune.

## Cine răspunde de ce

| Crate | Răspunde de |
|---|---|
| `peersus-api` | contractul extensiilor: date și verificarea lor. Fără broker, procese, interfață, sistem, rețea sau produs |
| `peersus-plugin` | brokerul, pornirea și supravegherea extensiilor |
| `peersus-plugin-runtime`, `peersus-plugin-canvas` | programele în care rulează o extensie WASM, fără și cu desen |
| `peersus-render` | desenul unei extensii, în procesul ei |
| `peersus-core` | modelul, comenzile, asocierea, setările. Nicio extensie anume |
| `peersus-net` | identitatea, transportul criptat, transferul, codurile QR |
| `peersus-app` | owner-ul: execuția, CLI, IPC, instanța unică, gazda extensiilor |
| `peersus-ui` | fereastra și ecranele, fără logică de produs și fără calculul unei extensii |
| `peersus-ui-android`, `peersus-plugin-android` | intrarea Android și adaptoarele JNI, singurele cu `unsafe` |
| `peersus-diagnostics`, `peersus-diag` | rapoartele locale; captura de crash, din alt program decât cel urmărit |
| `peersus-mount`, `peersus-clipboard-platform`, `peersus-store-fetch` | montarea dosarelor, clipboardul, descărcarea din magazin. Încrederea o verifică aplicația |
| `xtask` | poarta, buildurile, împachetarea |

## Extensiile

1. **Opționale.** Aplicația pornește fără niciuna și este întreagă așa. O schimbare se încearcă și cu extensia, și fără ea, când nu rămâne nicio urmă a ei în interfață.
2. **Niciuna nu este numită** în nucleu, interfață, gazdă sau adaptoare, nici prin ID, cheie, pagină ori adresă. ID-ul îl dă gazda, nu manifestul. Ce aduce una este declarat ca date și arătat generic; fluxurile de rețea merg după `(serviciu, versiune)`, permisiunile și setările stau în hărți după ID.
3. **O capabilitate, nu o excepție.** Ce îi trebuie uneia intră în `peersus-api` așa încât oricare alta, și una viitoare, s-o folosească fără o schimbare a aplicației. Întâi se caută ce există și cine consumă cu adevărat. Ce nu folosește nimeni, logica unei extensii numită „API” sau codul păstrat „pentru viitor” nu sunt capabilități.
4. **Extensia hotărăște ce înseamnă** setările și funcțiile ei; aplicația le redă cu componentele care există și transmite apăsările.
5. **Vorbesc numai prin broker:** importuri și exporturi cu versiuni exacte, furnizori permiși pe nume, capabilități acordate.
6. **O extensie este un program.** Calculul, starea, desenul și motorul ei rulează în procesul ei; un browser își aduce motorul înăuntru și se arată prin `canvas`. Peersus oferă rețea, permisiuni, dispozitive, setări, fișiere, intrare și `peersus-render`, compune imaginea gata făcută și nu calculează, nu așază și nu rasterizează nimic din ea, nici cu o bibliotecă grafică nativă.
7. **Ale aplicației rămân** câmpul de text, butoanele, comutatoarele, alegerea dispozitivului, acordurile și permisiunile. O extensie le folosește prin contract, fără o variantă a ei.
8. **Izolare dură.** O extensie nu poate opri, bloca, încetini sau deconecta aplicația. Ce vine de la ea se verifică la graniță și se refuză explicit: fără `panic`, `unwrap` sau `expect` pe datele ei, fără bucle sau așteptări fără termen în bucla principală. Una care cade este oprită sau repornită singură, cu un mesaj fix.
9. **Cote** pentru apeluri, evenimente, notificări, date și conexiuni. Peste ele cererea se refuză sau se amână, nu se adună la nesfârșit; una care insistă este suspendată, iar omul află.
10. **Izolarea se spune exact:** WASM rulează cu limite, în procesul lui. Pe desktop procesul nu este încă un sandbox al sistemului, iar o bibliotecă nativă are drepturile omului.
11. **[Formate](docs/development.md#extension-execution-by-distribution):** WASM este recomandat și singurul din magazin. O bibliotecă nativă sau un executabil sunt alegerea autorului, instalate manual; executabilul nu primește suport. Toate au același guest; se verifică arhivele, nu rețeta.
12. **Licență și notice** în fiecare manifest, altfel pachetul este refuzat, și de instalator. Overlay-ul îl desenează numai aplicația; nicio cale de instalare nu îl ocolește, iar un pachet din afara magazinului cere în plus avertismentul ei ([regulile întregi](docs/extension-store.md#licence-and-notice-required)).
13. **Numai prezentul.** În dezvoltare nu există căi de rezervă, aliasuri sau trepte pentru vreo versiune veche.

## Contractul de asociere

Cei doi aleg separat același număr din trei; dacă aleg diferit, asocierea se refuză. Numerele sunt aceleași pe ambele ecrane, dar niciunul nu stă în același loc: contează numărul, niciodată poziția. Un transfer nu asociază niciodată un dispozitiv.

## Interfața

- Ecranele sunt în `crates/peersus-ui/src/native/`: fiecare cadru compune o scenă din starea curentă, fără un arbore păstrat.
- Ce se arată, ce i se spune omului și la ce dispozitiv ajunge ceva se hotărăște în `crates/peersus-ui/src/view.rs`, care nu știe de nicio bibliotecă grafică.
- Aceleași ecrane pe desktop și pe telefon, dar telefonul are așezarea lui, nu una micșorată. Rama, antetul, navigarea și butoanele ferestrei le desenează aplicația.
- Câmpurile de text au o singură cale; cine cere unul dă numai profilul: normal, secret, căutare, adresă. Un secret mascat nu este încă introdus în siguranță.
- Ce ține de un sistem se traduce o singură dată, în adaptorul lui.
- O pagină web încorporată numai pentru conținut web, niciodată ca bază a interfeței.

## Cum se lucrează

- O schimbare servește un scop și nu contrazice arhitectura; la fel un pachet preluat și modificat, cu `PATCHES.md`. Întâi se urmărește tot traseul, cu toți consumatorii. Se schimbă sursa unică și se refolosește ce există; două înțelesuri nu se unesc sub flaguri. La sfârșit se citește diff-ul: dubluri, cod nefolosit, alocări, date expuse, schimbări străine.
- Un defect se verifică pe traseul și pe dispozitivul pe care a fost raportat; altul, o compilare sau un jurnal gol nu îl infirmă. Cauza dovedită se scrie separat de presupunere.
- O schimbare locală nu cere un agent, o revizuire la distanță sau o publicare. Ce găsește o revizuire se cântărește, nu aduce alt refactor.
- Testele urmează comportamentul și riscul, nu șiruri din sursă ([strategia](docs/qa-strategy.md)). O schimbare la intrare se încearcă pe dispozitivul real: focalizare, scriere, selecție, compunere, trimitere, și într-un câmp secret.
- Ce atinge gazda extensiilor, protocolul sau interfața se încearcă pe desktop și pe NX, cu cazuri limită și o extensie care face rău ([lista](docs/qa-strategy.md#devices)); aplicația rămâne receptivă și conectată. ROG este telefonul personal al proprietarului: numai instalarea cerută, fără teste, capturi sau măsurători.
- Nivelul atins se scrie exact: compilat, instalat, sumă verificată, comportament văzut, blocat. Instalat nu înseamnă reparat.
- După fiecare instalare se compară memoria: `scripts/memory-gate.py --check` pe Linux, `dumpsys meminfo` pe telefoane. O creștere oprește acceptarea.
- Resursele se măsoară la cerere sau la o schimbare mare: înainte și după, în aceleași condiții, niciodată `debug` față de `release`. Sondele se opresc la sfârșit; una permanentă cere o nevoie concretă.
- O schimbare a aplicației își schimbă paginile din `docs/`; cele de pe GitHub, numai când e nevoie. Una în CI care contrazice arhitectura cere acordul proprietarului, dacă nu repară ceva stricat.

## Comenzi

| Ce | Comanda |
|---|---|
| Dezvoltare | `./dev.sh desktop`, `./dev.sh android`. Nu construiesc extensii |
| Deploy | `./dev.sh deploy msi hp nx rog`: build proaspăt, instalare, repornire, extensiile deja instalate. Un dispozitiv oprit se raportează, nu se înlocuiește. Mașinile virtuale sunt numai pentru teste, apoi se opresc |
| Optimizat | `./build.sh desktop`, `./build.sh android`. Nu instalează; pachete de distribuție numai la cerere |
| Poarta | `./check.sh`, sau o parte: `./check.sh clippy` |

Alt set de comenzi nu se ține. Un fișier salvat, un APK vechi sau altă țintă nu dovedesc buildul de acum. [Unde ajung artefactele](docs/development.md#output-directories) hotărăște `scripts/build_layout.py`; unul vechi nu se alege pe tăcute, iar `CARGO_TARGET_DIR` stă pe disc, nu în `/tmp`.

## Fluxul Git

- `main` crește prin cereri de integrare. Un snapshot care îl înlocuiește rescrie istoria: numai când proprietarul cere exact asta, cu [`scripts/deploy.py`](docs/development.md#explicit-repository-publication), iar vechiul vârf rămâne singurul `backup/main-<sha7>`.
- O lucrare are un singur PR. O corectură intră în el; una mică, fără build, prin `git commit --amend` și push cu lease exact.
- Extensiile nu sunt pe `main`: sursa stă pe ramura `extensions`, în `extension/<nume>/`, iar o trimitere este `submission/<id>-<dată>`, cu PR către ea. `plugins/` este copia locală, ignorată de git.
- Versiunea stă pe loc; numai extensia Test o crește pe a ei. Un build se recunoaște după commit și sumă.
- Ștergerea ramurilor și acceptarea unei trimiteri cer cuvântul proprietarului. Etichetele și lansările le face CI.

<!-- common to all projects: changed in site-kit/agents/common.md, copied by kit.js -->
## În toate proiectele proprietarului

1. **Ce există este adevărul.** Unde fișierul acesta și codul spun altceva, codul are dreptate, iar fișierul se corectează în aceeași schimbare. Versiunile, datele, numerele și stările stau unde sunt ținute, nu aici.
2. **Numai la cuvântul proprietarului** se face commit, push, lansare, deploy sau publicare, ori se schimbă alt proiect. Fiecare se cere separat.
3. **Agnostic.** Nucleul nu numește niciun plugin, furnizor sau produs. Ce îi trebuie unuia este o capabilitate pe care o poate folosi oricare altul. Ce ar putea vrea altfel un om este o setare cu o valoare implicită, și fiecare setare are un efect.
4. **Nimic nu se simulează.** Ce s-a cerut pe nume se dă, sau se refuză cu motivul; nu se înlocuiește pe tăcute. Ce nu poate merge undeva spune asta acolo.
5. **În repaus nu rulează nimic.** Lucrul pornește de la un eveniment sau de la un singur termen, nu dintr-o întrebare repetată.
6. **Numai cifre măsurate,** cu locul în care au fost măsurate. Un buget se numește buget.
7. **Un secret rămâne unde este păstrat:** nu ajunge în jurnal, eroare, diagnostic, clipboard, argument sau test. Numele, adresa și mașina unui om real nu stau într-un depozit.
8. **Un program testat nu atinge ce este al omului:** fișiere, setări, chei, desktopul, programul care îi rulează. Are foldere de unică folosință în `target/` și un desktop izolat (`scripts/places`); pe telefon (NX) este alt pachet, în profilul de lucru al agenților, pe un ecran virtual, cu al lui stins. Herdr, în care rulează toți agenții, nu se oprește, nu se mută, nu se înlocuiește, iar socketurile lui nu se ating.
9. **Făcut o singură dată.** Ce îi trebuie unei interfețe se face în Xen, pentru toți: scrie ce vrea să facă un om, sau un test care pică, în `~/Projects/Xen/docs/todo/`. Nu se repară și nu se ocolește în altă parte. Pachetele Xen au toate aceeași versiune exactă și se mută împreună, după notele din `docs/user/migrations/` de acolo. Codul și scripturile comune se schimbă în `~/Projects/site-kit`; proiectele au copii.
10. **O singură versiune a unei biblioteci.** Dependențele se declară o dată, în `Cargo.toml` din rădăcină. `cargo common` oprește un build cu o versiune mai veche decât a altui proiect; `cargo common update` o aduce pe cea nouă. Verificarea nu se oprește.
11. **`unsafe`** stă numai în crate-uri mici, fiecare pentru o platformă, cu motivul la fiecare bloc.
12. **Scris în aceeași zi:** o regulă care leagă mai mult de un fișier, în `docs/decisions/NNNN-nume.md` (o schimbare împotriva uneia începe prin a o schimba pe ea, și numai proprietarul face una `Accepted`); ce s-a întâmplat, și ce n-a mers, în jurnal, ca `E-NNN`. `VERIFIED` înseamnă văzut prin intrarea reală. Un pas pe care îl vede un om îl închide proprietarul.
13. **Limba.** Codul și documentele sunt în engleză, fișierul acesta în română. `docs/todo/` și `docs/user/` pot fi în română.
<!-- /common -->
