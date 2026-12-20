# TMC-24 — Budgets, empreinte mémoire et indépendance des tests

**Implémentation réalisée ; revue indépendante et accord du mainteneur requis. PR #24 en Draft.**

## Référentiel et méthode

- Base qualifiée : `2a7a85a650e5f6f4e94c894376b27856911984a1` (TMC-23 fusionnée).
- Branche : `refactor/audit-budgets-footprint-tests`. Synchronisation avec `main` : `eb9ce0ca1c973dd03929d2dc673c46dc27ad08ae` ; intégration non destructive, document initial conservé, pas de réécriture de l'historique.
- Candidat logiciel distant : `415895ed47c17faf240aa2f05dbfc71212835d47`. Les contrôles locaux ont été réalisés sur `21372a115c9c484d88cb04897552c89cd4921031` (SHA dans le journal). Le push direct n’a pas été autorisé en écriture ; la publication via le connecteur a recréé un commit à métadonnées différentes mais avec le **même arbre Git complet** `99febcd29346723eaeeb603207056ee58172de34` (SHA local et distant vérifiés). Aucun octet du candidat n’a changé. Le commit de rapport qui suit ne change pas les sources exécutables ni les oracles.
- Référence normative : PDF TMC2209 Rev. 1.09 du 16/02/2023, SHA-256 vérifié `1d9e8eed9ad2edc17b112c1d54e3c468c34102a629bc3dbf729828919a7b0893` ; le PDF n'est pas redistribué.
- Hôte Linux x86-64, Rust/Cargo 1.100.1, rustfmt et Clippy correspondants ; cible RISC-V `riscv32imafc-unknown-none-elf`. Xtensa : Espressif Rust 1.97.0.0 (rustc `8ea53bcd7`), GCC esp-16.1.0_20260609. Dépendances verrouillées. Même chaîne, options et cible de chaque côté des comparaisons. Les sources de référence ont été vérifiées par SHA de blobs Git avant la mesure ; les 72 fichiers sources/manifests/locks/exemples/tests de la copie du candidat sont identiques au candidat committé.
- Phase A : suite historique sur la référence (172 PASS, doctest inclus), cartographie de `Session`/`Guard`, mesures de disposition des structures via symboles ELF, compilation de `basic`, comparaison des oracles. Les tests de comportement indépendants ont aussi été exécutés contre le code de référence, avant la modification de la représentation. Phase B : alternatives ci-dessous. Phase C : modification limitée au stockage privé ; phase D : mêmes mesures et comparaisons, mutations isolées et contrôles sur le SHA candidat.

## C06 — Budgets : conserver la réservation conservative

`Budget.total_polls` est une allowance cumulative de réservation, pas une promesse de nombre d'appels effectivement disponibles. Chaque `Session::limit` prend `min(remaining, stage_polls)` et soustrait cette réserve avant l'appel. `Guard::before` observe l'horloge, refuse à échéance ou budget épuisé, débite un appel **avant** l'opération adaptateur, puis l'observation postérieure détecte échéance/régression. Les appels à `now()` sont des observations de l'horloge et ne sont pas inclus dans le compteur des opérations. Le contrat suppose chaque appel borné, y compris `now()` ; il ne permet pas de préempter une HAL bloquée. Les délais absolus ne sont jamais renouvelés. Le nombre d'étapes par transaction est fini ; la somme des réservations est au plus le total, et chaque étape ne peut consommer plus que sa réserve.

### Cartographie et mesures

Adapter logiciel indépendant : trace de chaque `arm_rx`, `try_write`, `try_tx_complete`, `try_echo`, `try_read`, `try_transcript`, `try_idle`, `try_finish_rx`, `try_cancel`, `try_drain`. CRC du modèle indépendant du crate. Réponse et progression immédiates sauf erreur injectée ; **ce sont des nombres d'appels, pas des latences UART mesurées à 230400 bauds**.

- Absent : ARM, WRITE, TX, ECHO (réservation même sans appel d'écho), huit stages de lecture d'un octet si réponse, IDLE, FINISH. 14 stages/13 appels nominaux en lecture ; 6/5 en écriture. Present : mêmes stages, une lecture d'écho par octet plus End (18 appels pour une lecture ; 14 pour un write). Transcript (profil `basic`) : ARM, WRITE, TX, TRANSCRIPT, soit 4 stages et 4 appels nominaux par échange.
- La lecture GSTAT = 1 échange ; GCONF = 3 lectures (checks reset). VACTUAL = 4 lectures de contrôle et une écriture. Diagnostics = 10 lectures. Initialisation de deux nœuds avec reset initial dans ce modèle = 22 échanges. Récupération explicite = CANCEL, IDLE, DRAIN et nouvelle limite fournie par le caller, sans emprunt ni replay. Une écriture incertaine invalide les preuves et interdit de nouvelles transactions ordinaires avant récupération et initialisation.

`stage_polls=20`, réserve avec `total_polls` suffisamment grand ; minimum mesuré = plus petit total qui réussit dans ce modèle (dernier stage peut recevoir 1). Valeurs strictement identiques avant/après, 53 lignes de traces triées identiques (fichiers [avant](tmc-24/baseline-polls.txt) et [après](tmc-24/candidate-polls.txt)).

| Scénario | Stages traversés | Réservé avant/après | Appels avant/après | Minimum succès | Réserve inutilisée (ample) |
|---|---:|---:|---:|---:|---:|
| Absent GSTAT | 14 | 280 / 280 | 13 / 13 | 261 | 267 |
| Present GSTAT | 14 | 280 / 280 | 18 / 18 | 261 | 262 |
| Absent GCONF | 42 | 840 / 840 | 39 / 39 | 821 | 801 |
| Absent VACTUAL | 62 | 1240 / 1240 | 57 / 57 | 1221 | 1183 |
| Absent diagnostics | 140 | 2800 / 2800 | 130 / 130 | 2781 | 2670 |
| Transcript GSTAT | 4 | 80 / 80 | 4 / 4 | 61 | 76 |
| Transcript GCONF | 12 | 240 / 240 | 12 / 12 | 221 | 228 |
| Transcript VACTUAL | 20 | 400 / 400 | 20 / 20 | 381 | 380 |
| Transcript diagnostics | 40 | 800 / 800 | 40 / 40 | 781 | 760 |
| Transcript init 2 nœuds | 88 | 1760 / 1760 | 88 / 88 | 1741 | 1672 |
| Absent VACTUAL confirmation perdue | 39 | 780 / 780 | 54 / 54 | erreur | 726 |
| Transcript VACTUAL confirmation perdue | 16 | 320 / 320 | 16 / 16 | erreur | 304 |
| Récupération nominale | 3 | 60 / 60 | 3 / 3 | 41 | 57 |

Le modèle expose le surcoût **logique de réservation** : jusqu'à 95 % inutilisés, mais pas de poll exécuté pour ces unités ; aucune charge CPU associée aux unités réservées non consommées. Limites serrées : refus un poll avant le minimum, succès exactement au minimum, y compris init/diagnostics/composé. Récupération au-dessous du seuil -> Faulted. Stage=1 et Present -> arrêt après le premier poll d'écho, même avec total ample ; Transcript total=3/stage=1 échoue, total=4 réussit. Erreur après émission -> `UncertainWrite`, exactement une trame cible, aucun rejeu pendant récupération. `stage_polls=0` -> aucune opération. Les chemins échéance, horloge stagnante/régressive, annulation et TX incertain du socle historique sont conservés.

### Alternatives

| Alternative | Bénéfice | Coût / risque / API | Décision |
|---|---|---|---|
| Réservation anticipée actuelle | Borne simple, abandon d'un stage sans remboursement, prévisibilité des échecs | Sous-utilisation importante dans un modèle immédiat ; un petit total peut refuser un échange pourtant peu coûteux | **Retenue**, pas de changement de contrat |
| Comptage réel | Dans le modèle, total nominal 4 au lieu de 61 pour GSTAT Transcript et 40 au lieu de 781 pour diagnostics | Faire partager le compteur entre tous les chemins `Guard`/`Session` ou restituer les consommations sur toutes les sorties ; revoir erreurs avant/après émission, monotonicité et total ; seuils historiques changeraient | Non retenu : gain en budget logique, aucun gain CPU démontré |
| Hybride (réserve stricte, restitution après succès ; stages bornés statiques) | Réduction du gaspillage sans relâcher le cap par étape | Ajoute un contrat de restitution, comportement en erreur différent et preuve spécifique ; stages à consommation fixe (ARM, écho absent) pourraient être spécialisés mais les seuils deviendraient différents | Non retenu avant publication |

Exemple `basic` : `stage_polls=200000`, `total_polls=300000000`, soit 1500 réservations pleines ; diagnostics Transcript nécessite 40 stages (8 M d'unités), initialisation modèle 88 (17,6 M). Les budgets d'exemples restent dimensionnés très au-dessus des réservations nominales ; échéances absolues et caps de stage restent les vrais garde-fous du polling. Le coût peut devenir significatif pour un utilisateur imposant un total serré, cas documenté et désormais testé. Pas d'affirmation de marge sur un autre matériel ou une HAL différente. Le transport UART et `Session` sont **strictement inchangés**. Une évolution de comptabilisation pourra être étudiée si un cas concret démontre ce besoin et en qualifie les effets ; ne pas la prendre comme optimisation automatique.

## C15 — Compactage des miroirs : retenu

`Bus` contient quatre tableaux de 24 slots indépendants (adresses physiques 0…3), quel que soit le nombre de pilotes configurés. `Shadow`: intent `Option<u32>` = 8 octets + accepté/observé `Option<Sample>` = 32 chacun ; `Sample` 24 octets (20 utiles + 4 de padding), `Shadow` 72. Tous les samples encore valides appartiennent à **une seule époque** : `initialize` incrémente `epoch` avec contrôle d'overflow, réinitialise intégralement les miroirs avant tout enregistrement ; `recover` ne crée pas de nouveaux samples. L'époque dans chaque sample stocké est donc reconstructible, mais les deux séquences, trois valeurs brutes et trois états de validité ne le sont pas. Aucune compression destructive, aucune sentinelle par valeur/séquence.

`StoredShadow` privé : deux séquences u64, trois valeurs u32, trois bits de validité dans un u8, 3 octets de padding (29 utiles, alignement 8 -> 32 octets). Restitution de `Shadow` public à la lecture, époque `Bus.epoch`. Les règles :
- L'intention demandée survit aux erreurs jusqu'à nouvelle initialisation ; aucun accepted/observed valide après échec global. Une écriture invalide uniquement les observations du nœud ciblé, pas ses preuves d'acceptation ni celles des autres nœuds.
- Annulation/écriture incertaine/reset : le bit correspondant est effacé, les anciennes données privées ne sont jamais exposées. `initialize` remet tous les slots à EMPTY, y compris les intentions, afin de ne jamais réétiqueter une ancienne preuve avec une nouvelle époque.
- `Bus::shadow`, `Shadow`, `Sample`, champs et signatures publics inchangés ; `Shadow::EMPTY` était crate-private et est remplacé par `StoredShadow::EMPTY`. Les séquences `0`, `u64::MAX`, valeurs `0`, `u32::MAX` restent valides, chacune indépendante. Tests d'intégration publics avec valeurs/époques/séquences attendues littérales, test interne des 8 combinaisons de validité, invalider/écraser/recréer ; tests historiques de readback, reset, erreur, autres nœuds. Pas de nouvel `unsafe`, allocation, dépendance, HAL ou modification STEP/DIR/VACTUAL.

Alternatives : conserver `Option<Sample>` = simplicité maximale mais 3840 octets évitables. Réordonner seul les champs = peu de gain car `Option<Sample>` porte le coût d'alignement et d'époque redondante. Bitmaps par tableau/structure-of-arrays = quelques centaines d'octets additionnels potentiels, mais davantage d'indexation et de cohérence entre tableaux ; rejeté. Réduire la capacité via const generics/indexation dynamique = gain possible pour un seul nœud, mais complexifie le type public et les mappages d'adresses ; rejeté. Réduire la séquence à 32 bits, fusionner accepted/observed ou inférer la validité depuis les valeurs = perte de provenance / couverture d'overflow ; rejeté.

### Comparatif (tailles en octets)

Mesures compiler `size_of` et `align_of` exportées sous forme de tailles de symboles ELF, y compris RISC-V et Xtensa (pas de déduction selon l'architecture). `Bus<()>` isole le coût intrinsèque, `Transport<()>` inclut l'état d'horloge sans adapter ; `Bus<EspUart<'static>>` mesure le type réellement utilisé par `basic`. Alignement 8 pour les types de la table, les layouts Rust ne sont pas une ABI garantie pour d'autres toolchains. Preuves [symboles](tmc-24/layout-symbols.txt).

| Indicateur | Hôte avant → après | RISC-V avant → après | Xtensa avant → après | Gain |
|---|---:|---:|---:|---:|
| `Bus<()>` | 6984 → 3144 | 6984 → 3144 | 6984 → 3144 | 3840 (55,0 %) |
| Tableau de 96 miroirs | 6912 → 3072 | 6912 → 3072 | 6912 → 3072 | 3840 (55,6 %) |
| Slot privé | 72 → 32 | 72 → 32 | 72 → 32 | 40 |
| `Transport<()>` | 16 → 16 | 16 → 16 | 16 → 16 | 0 |
| `Sample` public | 24 → 24 | 24 → 24 | 24 → 24 | 0 |
| `Shadow` public | 72 → 72 | 72 → 72 | 72 → 72 | 0 |
| `EspUart` | — | — | 272 → 272 | 0 |
| `Transport<EspUart>` | — | — | 288 → 288 | 0 |
| `Bus<EspUart>` | — | — | 7256 → 3416 | 3840 (52,9 %) |

Nombre de pilotes utilisés : 1, 2, 3 ou 4 -> allocation fixe de 96 slots dans tous les cas (ancien 6912, nouveau 3072). Nœud configuré = 24 slots (1728 → 768 octets de capacité attribuée au nœud). La capacité restante est fixe, non dynamique. Le chiffre RISC-V de l'audit (~6968) n'est pas réutilisé : la référence courante intégrant TMC-21…23 mesure 6984 avec le même `Bus<()>`.

### `basic` Xtensa, release (ELF, debug=2)

| Mesure | Avant | Après | Gain |
|---|---:|---:|---:|
| Octets ELF complets | 7320828 | 7317328 | 3500 (0,05 %) |
| GNU size text | 127631 | 127115 | 516 (0,40 %) |
| `.text` | 96317 | 95797 | 520 |
| `.data` | 7600 | 7600 | 0 |
| `.bss` | 32 | 32 | 0 |
| Cadre de pile statique de `main` | 15456 (`entry a1, 0x3c60`) | 7776 (`entry a1, 0x1e60`) | 7680 (49,7 %) |

ELF compilés avec les mêmes options et versions, mais chemins des deux copies distincts ; partie debug sensible aux chemins. Sections chargées et taille du cadre sont les indicateurs fonctionnels comparables. `.stack` (réserve linker 324868 octets) inchangé ; le cadre de `main` provient du désassemblage exact et n'est **pas** le high-water mark de pile ni la somme des appels imbriqués. Aucun relevé matériel de pile ou de timing. Voir [ELF et désassemblage](tmc-24/basic-size.txt). La taille plus faible de `Bus` est observable dans le binaire et le cadre de pile, sans augmentation des données statiques.

## C16 — Oracles et mutation

Audit de la suite historique : tests unitaires dans `src/bus.rs` (modèle utilisant `crc8` du crate, donc possible défaut commun), `tests/protocol.rs` contient déjà une division polynomiale distincte et un balayage CRC exhaustif sur 1/2 octets ; fragmentation et erreurs utiles. `tests/registers.rs` a des tables d'adresses/masques partielles littérales mais des paires setter/getter pourraient partager un décalage erroné ; `chopconf_combinations` répète partiellement la condition de validité. `tests/helpers.rs` utilise certaines valeurs calculées via les mêmes puissances de deux ou rapports de l'implémentation, avec quelques points nominaux indépendants. Tests d'intégration `tests/integration.rs` modèle public avec CRC distinct, cycle moteur complet et perte de confirmation mais sans trace indépendante de **chaque** poll ni vérification précise des deux séquences d'un miroir. `tests/transport.rs`, tests TMC-21/22 : invariants de récupération, délais et erreurs injectées utiles, mais le mutant « +1 par stage » survivait. Aucun test historique supprimé : redondances apparentes protègent des niveaux différents (unitaire vs contrat public vs modèle matériel), pas de réduction artificielle du nombre.

Nouveaux oracles : 4 scénarios d'intégration (`tmc24_budget_boundaries_and_actual_calls`, `tmc24_uncertain_write_and_recovery_budget`, `tmc24_public_mirror_provenance_across_epochs`, `tmc24_echo_modes_and_stage_caps`) avec trace de l'interface adaptateur, seuils et séquences littéraux ; 3 tests dans `tests/tmc24_datasheet.rs` (trames CRC littérales, masques 24 registres chap. 5 et champs one-hot, vecteurs physiques chapitre 9 calculés en Decimal 60 chiffres et seuils exacts chapitre 14 avec arrondi aux demi-unités/powerdown p.28) ; 1 test de stockage privé couvrant toutes les combinaisons de validité et valeurs/séquences limites. Le script [reference_vectors.py](tmc-24/reference_vectors.py) reproduit les vecteurs littéraux CRC et courant ([sortie](tmc-24/reference-vectors.txt)). Les résultats des 7 oracles publics passent aussi sur la référence, ce qui vérifie que le changement ne redéfinit pas les contrats existants. La réduction de taille, démontrée par les probes ELF, est le différentiel voulu, non un correctif fonctionnel d'un bug.

### Mutations isolées

[Runner reproductible](tmc-24/mutate.py), [CSV complet](tmc-24/mutations.csv), [extraits d'échecs](tmc-24/mutation-evidence.txt). Chaque mutation est appliquée une seule fois dans une copie temporaire, testée, puis restaurée en `finally`. Aucune mutation n'est intégrée au driver. Détection = échec d'assertion de test, jamais échec de compilation ou timeout. Même mutation logique sur les deux versions lorsque possible. Sur la base, suite des 172 tests historiques ; sur candidat, seul l'oracle TMC-24 nommé. Le taux de détection est limité aux fautes représentatives ci-dessous, pas une mesure de couverture exhaustive.

| Mutation | Historique | Nouvel oracle |
|---|---|---|
| M01 polynôme CRC | détectée | détectée |
| M02 masque GCONF | détectée | détectée |
| M03 décalage SHAFT | détectée | détectée |
| M04 arrondi demi-unité | détectée | détectée |
| M05 +1 poll par stage | **survit** | **détectée** (2 polls d'écho autorisés au lieu de 1) |
| M06 réservation décrémentée d'une unité de moins | détectée | détectée |
| M07 état après recovery inversé | détectée | détectée |
| M08 invalidation partielle (accepted reste valide) | détectée | détectée |
| M09 alias nœud 0 pour shadow | détectée | détectée |
| M10 époque réétiquetée | N/A | détectée |
| M11 mauvaise séquence d'observation | N/A | détectée |
| M12 mauvais indicateur de validité | N/A | détectée |

Communes : 8/9 → 9/9. Spécifiques nouveau stockage : 3/3. Suite nouvelle seule : 12/12, 0 erreur, 0 timeout. Ce résultat valide les tests contre un défaut de raisonnement partagé ; aucune conclusion extrapolée à des mutations non exécutées.

## Matrice de qualification (implémenteur, revue indépendante à suivre)

| ID | Résultat et preuve |
|---|---|
| A01 | PASS — nominal tous modes, traces et comptages |
| A02 | PASS — limites exactes, minimum mesuré par scénario |
| A03 | PASS — avant seuil, total/stage zéro, stage trop petit malgré total ample |
| A04 | PASS — read bracketé, write, diagnostics, init deux nœuds |
| A05 | PASS — recovery 0/1/40/41/60, aucun dépassement, Faulted si échec |
| A06 | PASS logiciel — trame cible unique, échec incertain et reprise explicite ; pas de nouvelle preuve instrumentale |
| B01 | PASS — tailles et alignements compilés sur trois cibles |
| B02 | PASS — isolation des nœuds, adresse non configurée, mutation alias |
| B03 | PASS — reset détecté, invalidation globale et epoch nouvelle |
| B04 | PASS — requested préservé, accepted/observed invalidés |
| B05 | PASS — validités indépendantes, 64 bits/valeurs extrêmes, aucune perte |
| C01 | PASS — vecteurs indépendants, 7 tests publics passent aussi avant |
| C02 | PASS — M01 CRC |
| C03 | PASS — M02 masque, M03 décalage |
| C04 | PASS — M05/M06, ajout poll historique non détecté -> détecté |
| C05 | PASS — M07 à M12 |
| C06 | PASS logiciel — tests historiques et nouveaux (180 par profil, doctest inclus) |

## Contrôles et reproductibilité

Voir [checks.sh](tmc-24/checks.sh) et journal complet [checks.txt](tmc-24/checks.txt) (SHA logiciel, versions, commandes et résultats). Contrôles exécutés sur le candidat committé : `git diff --check`, tree locked, fmt, strict Clippy all-targets, debug/release tests, RISC-V release check/build, rustdoc warnings-as-errors ; Xtensa strict Clippy core `esp32s3` et `uart-qualification`, fmt/metadata exemple, strict Clippy et release build de tous les bins par défaut, `basic` explicite, puis dix configurations UART (`uart-bench`, 57600, 115200, 230400, 460800, production, production-soak, production-recovery, production-motion, qualification). L'alias stable est remplacé dans le script par la version exacte 1.100.1. Linker historiques avertissements segments LOAD RWX présents avant/après, pas de correction packaging/linker dans TMC-24.

Pour reproduire les layouts sans modifier le candidat : faire deux worktrees temporaires aux SHA de base et candidat, puis copier le script `layout_probe.py` dans un emplacement externe ; exécuter sur **ces copies jetables**. Par copie, à la racine :

```sh
python3 /path/to/layout_probe.py /path/to/disposable-copy
cargo +1.100.1 rustc --locked --release --target x86_64-unknown-linux-gnu -- --emit=obj
cargo +1.100.1 rustc --locked --release --target riscv32imafc-unknown-none-elf -- --emit=obj
cargo +esp rustc --locked --release --target xtensa-esp32s3-none-elf -Z build-std=core -- --emit=obj
cargo +esp rustc --locked --release --target xtensa-esp32s3-none-elf -Z build-std=core --features esp32s3 -- --emit=obj
# Pour chaque .o rust_tmc2209-*.o nouvellement créé :
nm -S --size-sort --radix=d <object> | grep TMC24
```

La taille décimale du symbole `.SIZE`/`.ALIGN` est le `size_of`/`align_of` de la structure. Les `.o` sont sous `target/<target>/release` (dépendant de Cargo). Jeter ces copies ; aucun probe dans le candidat. Dans les deux copies propres (`examples/esp32-s3`), `cargo +esp build --release --locked --bin basic`, puis `stat -c %s`, `xtensa-esp-elf-size -A` et `xtensa-esp-elf-objdump -d --disassemble=main` sur le même binaire. Les sections et les cadres sont à comparer, l'ELF debug peut varier avec les chemins. Pour les polls de référence, appliquer seulement le changement `tests/integration.rs` et ajouter `tests/tmc24_datasheet.rs` depuis le candidat dans la copie de base ; exécuter `cargo +1.100.1 test --locked --test integration tmc24 -- --nocapture --test-threads=1` sur les deux, comparer les lignes `total=`/`Transcript uncertain`. Tests de mutation : `python3 qualification/tmc-24/mutate.py /path/to/clean-base /path/to/clean-candidate /path/to/evidence` ; aucun code mutant committé.

## Décision de clôture

C06 : **analysée, réservation conservée**, aucun changement temporel du transport ni du profil 230400. C15 : **optimisation retenue**, −3840 octets par `Bus` quelle que soit la topologie, API publique préservée. C16 : **traitée**, 172 → 180 tests, 8/9 → 9/9 mutations communes, 3/3 spécifiques. Qualification matérielle systématique non demandée ; aucune manipulation IDLab, aucun flash, aucun mouvement. Les réserves instrumentales antérieures restent applicables, et ces mesures de compilation ne constituent pas une requalification physique. Demander revue indépendante du SHA logiciel, notamment invariants d'époque et isolation, vérifier les résultats, puis autorisation explicite du mainteneur. **Ne pas fusionner ni engager TMC-25 à ce stade.**
