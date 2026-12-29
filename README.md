# File Explorer Next

Un clone de l'**Explorateur de fichiers de Windows 11** pour **Windows, macOS et Linux**, écrit en
**Rust** avec une interface **Material Design 3** dessinée par la carte graphique
([GPUI](https://github.com/longbridge/gpui-kit)). Pensé pour être **instantané** : un seul programme, une base
**SQLite** pour le cache et l'index, et tout le travail lourd fait en multithread.

| Clair — vue Détails + volet Détails | Sombre — Grandes icônes (miniatures) + volet de visualisation |
|---|---|
| ![Thème clair](docs/screenshots/light-details.png) | ![Thème sombre](docs/screenshots/dark-icons.png) |
| ![Grandes icônes](docs/screenshots/light-icons.png) | ![Accueil](docs/screenshots/dark-home.png) |

## Téléchargement

Dernière version : **[Releases](https://github.com/loicdelaunay/FileExplorerNext/releases)**.

| Système | Fichier | Installation |
|---|---|---|
| **Windows** 10/11 x64 | `FileExplorerNext.exe` | Aucune : copier l'exe où vous voulez et le lancer. `FileExplorerNext.db` est créé à côté. |
| **macOS** 12 ou plus récent, **puce M** (Apple Silicon) | `FileExplorerNext-macos-apple-silicon.dmg` | Ouvrir l'image et glisser l'application dans *Applications*, puis voir ci-dessous. |
| **macOS** 12 ou plus récent, Intel (ou les deux) | `FileExplorerNext-macos-universal.dmg` | Pareil. Native aussi sur puce M, mais deux fois plus lourde. |
| **Linux** x86_64 (Ubuntu 24.04, Debian 13 ou équivalent ; X11 ou Wayland) | `FileExplorerNext-linux-x86_64.deb` ou `.tar.gz` | `sudo apt install ./FileExplorerNext-linux-x86_64.deb`, ou décompresser et lancer `./install.sh` (dans `~/.local`, sans root). |

Un fichier `.sha256` accompagne chaque fichier.

**Premier lancement sur Mac** : l'application n'a pas de signature de développeur Apple (compte payant), macOS la bloque
donc la première fois. Après avoir essayé de l'ouvrir : *Réglages Système → Confidentialité et sécurité → Ouvrir quand même*.
Pour voir la Corbeille et tous les dossiers, l'ajouter aussi dans *Confidentialité et sécurité → Accès complet au disque*
(macOS peut le redemander après une mise à jour).

### Mise à jour automatique

À partir de la version 0.2.0, l'application vérifie les [Releases GitHub](https://github.com/loicdelaunay/FileExplorerNext/releases)
au démarrage (au plus toutes les 6 heures, en arrière-plan) et propose la nouvelle version avec ses
notes : **Installer et redémarrer**, *Plus tard*, *Ignorer cette version* ou *Voir sur GitHub*.
L'installation télécharge le fichier du système à côté du programme actuel, **vérifie son SHA-256** avec le fichier
`.sha256` de la release, remplace le programme (l'exe sous Windows, l'application entière sous macOS, le binaire sous
Linux ; retour arrière en cas d'échec) et relance l'application ; les onglets sont restaurés. Installée par le `.deb`,
elle propose le nouveau paquet au lieu de se remplacer.
Options → Avancé → *Mises à jour* : vérification automatique, préversions incluses ou non, bouton
*Rechercher les mises à jour* (aussi dans Ctrl+K → `>`). HTTPS via le magasin de certificats du
système et la variable `HTTPS_PROXY` si elle est définie.

**Publier une version** : augmenter `version` dans `Cargo.toml` (la version doit être supérieure à celle des exe installés), mettre à jour `docs/RELEASE_NOTES.md`, pousser. Quand les jobs Windows, Linux et macOS passent tous les trois sur la branche par défaut ou une branche `ccr-*`, le job *Release* publie automatiquement `vX.Y.Z` avec les fichiers des trois systèmes et leurs sommes de contrôle ; rien n'est fait si cette version est déjà publiée. Pousser un tag `v*` ou publier une release à la main fonctionne toujours. `FEN_UPDATE_FROM=0.0.1` fait croire à l'application qu'elle est plus ancienne, pour essayer la mise à jour.

## Points forts

| | |
|---|---|
| **Un seul exécutable** | Un seul fichier (SQLite compilé dedans, polices d'icônes Material Symbols intégrées, icône + manifeste Windows embarqués). La base `FileExplorerNext.db` est créée **à côté de l'exe** (repli sur `%LOCALAPPDATA%\FileExplorerNext` si le dossier n'est pas accessible en écriture ; dans `~/Library/Application Support` sous macOS). |
| **Affichage instantané** | Le contenu d'un dossier déjà visité s'affiche immédiatement depuis le cache (mémoire LRU, puis SQLite) pendant que le vrai listing tourne en arrière-plan ; les gros dossiers s'affichent par lots dès les premières millisecondes. Vues **virtualisées** : seuls les éléments visibles sont dessinés (testé avec 50 000 fichiers dans un dossier). |
| **Multithread** | Pool de threads pour le listing, pool pour les miniatures (1 par cœur), indexeur parallèle, thread d'écriture SQLite dédié (WAL), recherche parallèle (rayon + recherche SIMD), opérations de fichiers en arrière-plan. L'interface ne bloque jamais. |
| **Aperçu d'images rapide** | Les JPEG sont décodés directement à taille réduite (mise à l'échelle dans le domaine DCT : 1/2, 1/4, 1/8), avec respect de l'orientation EXIF. Les miniatures sont mises en cache dans SQLite (format QOI) et rechargées sans décodage. File d'attente **LIFO** : ce qui est à l'écran passe en premier. Sous Windows, les vidéos, PDF, RAW, HEIC… passent par le fournisseur de miniatures du système (`IShellItemImageFactory`, le même que l'Explorateur), et les `.exe`/`.lnk` affichent leur vraie icône. |
| **Recherche instantanée** | Index « à la Everything » : arbre compact en mémoire, persisté dans SQLite, rafraîchi en arrière-plan. La recherche dans un dossier indexé prend quelques millisecondes ; ailleurs, parcours parallèle en direct avec résultats en continu. Syntaxe : mots (tous requis), jokers `*.jpg`, `ext:pdf`, `kind:image` / `type:video` / `genre:musique`… |

## Mesures (build optimisé, VM Linux 4 cœurs)

| Scénario | Temps |
|---|---|
| Premier rendu de la fenêtre | ~10-30 ms |
| Dossier de 200 000 fichiers : listing complet + tri naturel | ~0,6 s (premiers éléments visibles après quelques ms) |
| Même dossier, réouverture (cache SQLite) | affiché en ~0,11 s |
| Miniature d'une photo JPEG 12 Mpx (génération) | 20-40 ms (3 threads en parallèle) |
| Miniature déjà en cache SQLite | < 1 ms |
| Exe Windows release (tout compris) | ~18 Mo |

## Fonctionnalités de l'Explorateur reproduites

- **Onglets** dans la barre de titre (Ctrl+T, Ctrl+W, Ctrl+Tab, clic milieu pour fermer, menu contextuel), boutons fenêtre, déplacement / redimensionnement / double-clic pour agrandir.
- **Barre d'adresse** en fil d'Ariane : segments cliquables, chevrons ouvrant la liste des sous-dossiers, mode saisie (clic, Ctrl+L, Alt+D, F4) avec auto-complétion (Tab), variables `%USERPROFILE%`, `~`.
- **Ctrl+F — rechercher dans la page** : barre flottante en haut à droite de la vue, qui filtre instantanément les éléments affichés (testé sur 50 000 fichiers) ; Entrée / Maj+Entrée passent d'un résultat à l'autre, Échap ferme.
- **Ctrl+K — recherche rapide partout, à la VS Code** (aussi Ctrl+P, ou l'icône loupe) : palette flottante qui cherche en même temps dans l'index (tous les emplacements indexés, résultats classés), les emplacements, favoris et lecteurs, le dossier courant et les fichiers récents ; propose aussi la recherche récursive dans le dossier courant et l'accès direct à un chemin tapé. Les résultats de l'index arrivent instantanément, puis la recherche **continue en arrière-plan sur tout le PC** (tous les lecteurs, sauf les emplacements déjà indexés) : section *Partout sur le PC*, progression en direct en bas de la palette, arrêt dès que la saisie change ou que la palette se ferme (threads à basse priorité). Préfixe `>` (ou Ctrl+Maj+P) pour les **commandes** (thème, volets, vues, nouvel onglet…). ↑↓ pour naviguer, Entrée pour ouvrir, Ctrl+Entrée pour ouvrir l'emplacement.
- **Recherche approfondie** : quand Ctrl+F ou une recherche ne trouve rien, le bouton **Approfondir la recherche** parcourt tous les sous-dossiers et fichiers (sans l'index), avec l'interrupteur **Chercher aussi dans le contenu** (fichiers texte et code, UTF-8 et UTF-16, documents Word / Excel / PowerPoint / OpenDocument ; fichiers binaires détectés et ignorés). Barre de progression, statistiques en direct (dossiers explorés, fichiers, octets lus, résultats) et affichage des dossiers / fichiers en cours d'exploration par chaque thread ; bouton Arrêter. Moteur largement multithread : 2 threads de parcours par cœur + 1 thread de lecture par cœur reliés par un canal borné, recherche SIMD (memchr), lecture par blocs de 1 Mo (8 Ko seulement pour écarter un binaire). Exemple : `/usr` entier (9 500 dossiers, 99 000 fichiers, 84 000 fichiers lus) en 3,2 s.
- **Aperçu des images dans les icônes des dossiers**, comme l'Explorateur Windows : dans les grandes vues, un dossier montre les premières photos qu'il contient (recherche en arrière-plan, priorité à ce qui est visible, miniatures depuis le cache). Désactivable (Options → Affichage).
- **Emplacements indexés** (Options → Recherche) : chemin tapé (`D:\Projets`, `~/Documents`, `%USERPROFILE%`…), bouton **Parcourir…** (sélecteur de dossier Windows), lecteurs entiers en un clic, dossier actuel, ou clic droit sur un dossier → **Indexer ce dossier**. Un dossier déjà couvert est refusé ; un dossier parent remplace ceux qu'il contient.
- **Taille maximale de l'index tapée en Mo** (8 Mo à 1 To, ou illimitée) avec l'estimation du nombre d'éléments et la mémoire réellement utilisée ; un emplacement indexé en partie n'est jamais utilisé pour une recherche (elle parcourt alors le disque).
- **Recherche approfondie sur tout le PC** : interrupteur *Tout le PC* à côté de *Chercher aussi dans le contenu* (tous les lecteurs locaux au lieu du dossier courant).
- **Favoris** tout en haut du volet de navigation, au même style que les éléments épinglés : clic droit sur un fichier ou un dossier → *Ajouter aux favoris*. Chaque favori se personnalise (clic droit → *Personnaliser…*) : nom, **couleur** (12 teintes) et **icône** (42 icônes). Dossiers dépliables, réordonnables (Monter / Descendre), dépôt de fichiers sur un favori dossier, masquables (Afficher → Afficher → Favoris).
- **Import des éléments épinglés de l'Explorateur Windows** (Options → Accès rapide) : les dossiers épinglés rejoignent l'Accès rapide, les fichiers épinglés les Favoris, sans doublons.
- **Compresser** (clic droit → *Compresser vers* → *Fichier ZIP*, *Fichier 7z* ou *Options avancées…*) : nom de l'archive, format **ZIP · Deflate** (s'ouvre partout), **ZIP · Zstandard** (très rapide) ou **7z · LZMA2** (meilleur taux), niveau (Stocker → Ultra), **nombre de threads** (multithread par défaut), archive solide (7z), **mot de passe AES-256** (ZIP et 7z, noms de fichiers chiffrés en option pour le 7z). Progression et annulation dans la carte des opérations (l'archive partielle est supprimée). ZIP multithread : chaque thread écrit une archive partielle, fusionnées sans recompression ; 7z : LZMA2 multithread par blocs. Mesure sur `/usr/include` (52 Mo, 4 cœurs) : ZIP Deflate 40 Mo/s avec 1 thread → 208 Mo/s avec 4 ; 7z 2 → 7 Mo/s (taux 13 %). Les réglages choisis sont mémorisés pour les entrées rapides ; le nombre de cœurs par défaut se règle aussi dans Options → Copie.
- **Archives ouvertes comme des dossiers** : `.zip` (et `.jar`, `.cbz`, `.epub`, `.apk`), `.7z`, `.tar`, `.tar.gz` / `.tgz`. Double-clic pour entrer dedans, navigation dans les sous-dossiers (table des matières mise en cache), ouverture d'un fichier (extrait à la volée dans un dossier temporaire), copier / glisser-déposer vers un dossier pour extraire, **Extraire tout** (bouton de la barre de commandes ou clic droit sur l'archive), avec progression. Lecture seule : pas de suppression ni de renommage à l'intérieur.
- **Barre de commandes** : Nouveau (dossier, document texte), Couper, Copier, Coller, Renommer, Copier en tant que chemin, Supprimer, Trier, Afficher, « … » (Annuler, Épingler, Sélectionner tout / rien / inverser, Ouvrir dans le Terminal, Propriétés, Options).
- **Volet de navigation** : Accueil, Galerie, Accès rapide (épinglés, **réorganisables par glisser-déposer** ici comme sur l'Accueil), arborescence de Ce PC et des lecteurs (chargée de façon asynchrone), Corbeille.
- **8 modes d'affichage** : Très grandes / Grandes / Moyennes / Petites icônes, Liste, Détails, Mosaïques, Contenu (Ctrl+Maj+1…8, Ctrl+molette). Vue mémorisée **par dossier**.
- **Vue Détails** : en-tête fixe, tri par colonne (dossiers en premier comme l'Explorateur, ou fichiers et dossiers triés ensemble : Options → Affichage), colonnes redimensionnables (double-clic = ajustement), colonnes optionnelles (clic droit sur l'en-tête), marge vide à gauche des lignes (et à droite) pour faire un clic droit sur le dossier lui-même (*Coller*, *Nouveau*…) ou commencer une sélection au lasso sans toucher un élément.
- **Sélection** à la Windows : clic, Ctrl+clic, Maj+clic, rectangle de sélection, flèches / Origine / Fin / Page, recherche par frappe (taper le début d'un nom), cases à cocher optionnelles.
- **Renommage en place** (F2) avec sélection du nom sans l'extension, **Nouveau dossier** (Ctrl+Maj+N) directement en mode renommage.
- **Glisser-déposer** interne (déplacer sur le même volume, copier sinon, Ctrl = copier, Maj = déplacer) vers les dossiers, le volet de navigation, le fil d'Ariane, les cartes ; dépôt de fichiers venant d'autres applications.
- **Moteur de copie intégré inspiré de TeraCopy** (par défaut) : **pause / reprise**, **ignorer le fichier en cours**, annulation, barre globale + barre du fichier en cours, vitesse et temps restant, liste détaillée des fichiers avec leur état (copié, vérifié, ignoré, en échec). Les fichiers en échec n'interrompent pas le transfert : ils sont listés à la fin avec le message d'erreur et un bouton **Réessayer**. Options : **vérification CRC32** après copie, file d'attente (un transfert à la fois), conservation des dates, taille du tampon (1 à 64 Mo), **Multithread** proposé sur une copie lente (plus de 3 minutes restantes : les fichiers restants de cette copie seulement sont copiés plusieurs à la fois, avec confirmation), **copie parallèle** (désactivée par défaut : plusieurs fichiers d'une même copie en même temps, nombre réglable de 2 à 64 ; dossiers et conflits traités d'abord, puis fichiers répartis entre les threads, les plus gros en premier ; plus rapide pour beaucoup de petits fichiers, les SSD et le réseau ; les déplacements restent séquentiels). **Reprise après redémarrage** : chaque transfert est enregistré dans SQLite ; s'il est interrompu (fermeture, plantage, coupure), l'application propose au démarrage de le reprendre — les fichiers terminés sont sautés et les fichiers partiellement copiés **continuent là où ils s'étaient arrêtés**.
- **Copies sûres** : un fichier en cours de copie a un nom provisoire (`.fen-part`), son nom définitif désigne toujours un fichier complet ; *Remplacer* ne touche à l'ancien fichier qu'une fois le nouveau prêt ; un déplacement ne supprime que ce qui a été réellement copié.
- **Copier en ZIP** : pendant une copie vers un appareil externe (clé ou disque USB, carte SD, lecteur réseau ou chemin `\\serveur\partage`) de plus de 1000 éléments avec plus de 2 minutes restantes, la carte propose *Copier en ZIP* (avec une confirmation) : la copie s'arrête, ce qu'elle avait déjà copié est supprimé et tout est écrit dans un seul fichier ZIP sur la destination (compression multithread en local, l'appareil lent n'est écrit qu'une fois) — beaucoup plus rapide pour des milliers de petits fichiers. *Copier en ZIP* est aussi proposé quand l'analyse des fichiers (*Préparation…*, avec le nombre d'éléments trouvés et leur taille) dure plus de 30 secondes, quelle que soit la destination ; rien n'a encore été copié à ce stade. Le menu **…** de la carte de copie permet de forcer à tout moment *Copier en ZIP* ou *Copier en multithread* pour cette copie.
- **Copie annulée** : propose de supprimer de la destination les éléments déjà copiés, ou de les conserver (jamais pour un déplacement).
- **Glisser-déposer vers les autres applications** (Windows) : un glissement de fichiers qui sort de la fenêtre devient un glisser-déposer Windows natif (comme l'Explorateur), accepté par Chrome / Google Drive, Outlook, les autres fenêtres de l'Explorateur… (objet de données du Shell avec la liste de fichiers classique `CF_HDROP` exigée par Chrome).
- **Moteur de copie Windows** en option (Options → Copie) : copies et déplacements confiés à `IFileOperation`, avec les fenêtres de progression et de conflit de l'Explorateur.
- **Opérations de fichiers** en arrière-plan avec carte de progression (vitesse, temps restant, annulation), conflits « Remplacer / Ignorer / Conserver les deux » (avec « pour tous »), « - Copie » lors d'un collage dans le même dossier, **Ctrl+Z** (renommage, déplacement, copie, création, suppression vers la Corbeille).
- **Presse-papiers compatible avec l'Explorateur Windows** (format `CF_HDROP` + « Preferred DropEffect ») : copier dans l'un, coller dans l'autre.
- **Corbeille** : liste (emplacement d'origine, date de suppression), restaurer la sélection / tout, vider, suppression définitive.
- **Moteur de suppression intégré** (Options → Copie → Suppression, activé par défaut), plus rapide que celui de Windows : la mise à la Corbeille déplace directement l'élément dans `X:\$Recycle.Bin\<SID>` avec sa fiche `$I` (un simple renommage, instantané même pour un dossier énorme — Windows parcourt d'abord tout le contenu ; la taille des dossiers est calculée ensuite en arrière-plan) ; la suppression définitive (Maj+Suppr) et le vidage de la Corbeille suppriment les fichiers avec plusieurs threads au fur et à mesure du parcours, sans comptage préalable, avec le nombre d'éléments supprimés en direct. Lecteurs réseau ou amovibles et Corbeille désactivée : passage par Windows. **Fichier bloqué** : l'erreur indique le programme ou le service qui le garde ouvert (Gestionnaire de redémarrage de Windows), par exemple *Utilisé par : Microsoft Word (WINWORD.EXE, PID 4312)*.
- **Accueil** : Accès rapide (cartes réorganisables par glisser-déposer) + fichiers récents. **Ce PC** : dossiers et lecteurs avec jauge d'espace libre.
- **Volet de visualisation** (Alt+P : image, texte — **modifiable sur place** avec *Modifier* / *Enregistrer* (Ctrl+S), encodage UTF-8 / UTF-16 / ANSI et fins de ligne conservés, confirmation des modifications non enregistrées, détection d'une modification par un autre programme —, **PDF page par page** avec *Page 1 / N*, boutons précédente / suivante et **zoom** jusqu'à 800 % (Ctrl + molette, double-clic, glisser pour se déplacer, rendu recalculé net ; qualité réglable dans Options → Affichage) ; miniatures de la première page dans les grandes icônes ; rendu PDF intégré en Rust pur via `hayro`, sans lecteur PDF ni DLL, isolé : un PDF abîmé n'affecte que son aperçu) et **volet Détails** (Alt+Maj+P : propriétés, dimensions…).
- **Propriétés** : boîte native de Windows (taille du contenu calculée en arrière-plan dans la boîte intégrée pour la sélection multiple / hors Windows), « Ouvrir avec », « Exécuter en tant qu'administrateur », « Ouvrir dans le Terminal », « Ouvrir dans une nouvelle fenêtre » (Ctrl+N).
- **« Afficher plus d'options »** (Maj+F10) : le vrai menu contextuel du Shell Windows (7-Zip, Envoyer vers, extensions tierces…).
- Fichiers OneDrive « à la demande » : jamais téléchargés pour une miniature ou un aperçu (cache de miniatures du système).
- Onglets réordonnables par glisser-déposer, cliquables jusqu'au bord haut de l'écran quand la fenêtre est agrandie, infobulles d'éléments (type, taille, date).
- Actualisation automatique des dossiers affichés (surveillance `ReadDirectoryChangesW`).
- **Ouverture instantanée, en arrière-plan** : fermer la fenêtre la cache sans quitter (option *Rester en arrière-plan après la fermeture*, activée par défaut) : caches, index et miniatures restent chargés. Une seule instance : un nouveau lancement (exe, dossier ouvert depuis Windows, Win+E, « Afficher dans le dossier ») transmet sa ligne de commande à l'instance résidente via une socket locale (`127.0.0.1`, jeton aléatoire dans un fichier réservé à l'utilisateur) et se termine en quelques millisecondes ; la fenêtre réapparaît avec le dossier demandé. *Nouvelle fenêtre* (Ctrl+N) et l'option « un dossier par fenêtre » gardent un processus séparé (`--new-process`). Menu *…* → *Quitter* pour arrêter complètement. **Lancer au démarrage** (Options → Général) : clé `Run` de l'utilisateur (ou `~/.config/autostart` sous Linux) avec `--background`.
- **Remplacer l'Explorateur Windows par défaut** (Options → Général → *Explorateur par défaut*) : les dossiers, les lecteurs, Win+E (« Ce PC ») et le verbe générique *Folder* (« Afficher dans le dossier » de Chrome, Edge, Teams…) s'ouvrent dans File Explorer Next ; un fichier transmis (`/select,fichier` ou chemin de fichier) est sélectionné. Bouton partagé avec une flèche : *pour mon compte* (`HKCU`, sans droits administrateur) ou *pour tous les utilisateurs* (`HKLM`, instance élevée via l'invite UAC). Chaque valeur modifiée est sauvegardée avec son type et *Rétablir l'Explorateur Windows* la remet à l'identique. Les dossiers virtuels (`::{CLSID}`, `shell:`) sont renvoyés à l'Explorateur ; l'enregistrement par utilisateur suit l'exe s'il est déplacé.
- **Options en onglets** (Général, Affichage, Navigation, Recherche, Copie, Apparence, Avancé), appliquées en direct, avec **Valeurs par défaut** (réinitialise l'onglet courant) et **Rétablir** (annule toutes les modifications depuis l'ouverture de la fenêtre). On y retrouve les **options des dossiers de l'Explorateur Windows** :
  - *Général* : ouvrir l'Explorateur dans Accueil ou Ce PC, ouvrir chaque dossier dans la même fenêtre ou dans une nouvelle, **ouvrir les éléments par simple clic ou par double-clic**, afficher les fichiers récents, effacer l'historique, restaurer les onglets, confirmation de suppression, import des épinglés Windows ;
  - *Affichage* : vue par défaut, fichiers cachés, fichiers protégés du système, extensions, cases à cocher, affichage compact, toujours des icônes, icône du type sur les miniatures, chemin complet dans la barre de titre, lettres de lecteurs, lecteurs vides, infobulles, gestionnaires d'aperçu, barre d'état, fichiers NTFS compressés (bleu) / chiffrés (vert) en couleur, frappe dans la vue (sélectionner l'élément ou taper dans la recherche) ;
  - *Navigation* : volet de navigation, favoris, développer jusqu'au dossier ouvert ;
  - *Recherche* : utilisation de l'index, inclusion des répertoires système, emplacements indexés ;
  - *Apparence* : thème clair / sombre / système, couleur d'accent (dont celle de Windows), langue (français / anglais, détection automatique), échelle, **rendu du texte** : *Système* (par défaut), *ClearType* ou *Lissé* (sous macOS, le système décide) ;
  - *Avancé* : mises à jour, **carte graphique** utilisée pour l'affichage (Windows ; *Automatique* par défaut, *Économie d'énergie* ou *Hautes performances* : le même réglage que Paramètres → Système → Écran → Graphiques, appliqué au redémarrage), base de données, vidage du cache de miniatures, **journal des erreurs** internes.

Raccourcis complets : menu « … » → *Raccourcis clavier* (⌘ à la place de Ctrl sur Mac).

**Propre à Windows** : remplacer l'Explorateur par défaut, « Afficher plus d'options », moteur de copie de Windows, choix de
la carte graphique. **Sur Mac**, les applications s'affichent et s'ouvrent comme un seul élément, avec leur icône, et la
Corbeille est celle du Finder.

> Les dossiers réseau ne sont pas encore gérés en détail (les chemins UNC tapés dans la barre d'adresse fonctionnent, mais il n'y a pas de section Réseau).

## Compilation

Prérequis : Rust stable (1.100+).

```bash
# Windows (sur Windows, toolchain MSVC)
cargo build --release
# -> target/release/FileExplorerNext.exe  (copier l'exe où vous voulez, la base sera créée à côté)

# Compilation croisée depuis Linux
rustup target add x86_64-pc-windows-gnu
sudo apt install gcc-mingw-w64-x86-64
cargo build --release --target x86_64-pc-windows-gnu
```

```bash
# Linux (Debian, Ubuntu)
sudo apt install libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev libx11-xcb-dev libwayland-dev libfontconfig1-dev
cargo build --release

# macOS (Xcode installé) : une application universelle, avec le .zip et le .dmg
export MACOSX_DEPLOYMENT_TARGET=12.0
rustup target add x86_64-apple-darwin aarch64-apple-darwin
cargo build --release --target x86_64-apple-darwin --target aarch64-apple-darwin
packaging/macos/package.sh dist FileExplorerNext-macos-universal target/{x86_64,aarch64}-apple-darwin/release/FileExplorerNext
```

La CI GitHub Actions (`.github/workflows/build.yml`) compile, teste et démarre l'application sur les trois systèmes à
chaque push (captures d'écran dans les artefacts) et vérifie que l'exe Windows ne dépend d'aucune DLL du runtime C
(lien statique, cf. `.cargo/config.toml`).

Rendu : GPUI (DirectX 11 sous Windows, Metal sous macOS, Vulkan ou OpenGL sous Linux).

## Architecture

```
src/
├── main.rs            point d'entrée, fenêtre, icône
├── app.rs             état global, navigation, commandes, raccourcis
├── tab.rs             onglet : historique, entrées, vue triée, sélection
├── model.rs           FileEntry, Location, modes d'affichage, tri
├── db.rs              SQLite : thread d'écriture (WAL, transactions groupées) + lecteurs par thread
├── events.rs          bus d'événements workers → UI (réveil immédiat de l'UI)
├── fs/
│   ├── listing.rs     listing multithread, cache mémoire LRU + SQLite, lots progressifs
│   ├── walk.rs        parcours récursif parallèle (sans suivre les jonctions)
│   ├── ops.rs         copier / déplacer / supprimer / corbeille, conflits, annulation,
│   │                  moteur à la TeraCopy (pause, ignorer, CRC32, reprise, nouvel essai)
│   ├── watcher.rs     surveillance des dossiers affichés
│   ├── drives.rs      lecteurs (thread dédié : un lecteur réseau peut bloquer)
│   └── known.rs       dossiers connus (Bureau, Téléchargements…)
├── archive.rs         archives (zip, 7z, tar, tar.gz) : table des matières en cache, extraction
├── compress.rs        création d'archives ZIP (Deflate/Zstd) et 7z (LZMA2) multithread, AES-256
├── index.rs           index de recherche en mémoire, persisté dans SQLite
├── search.rs          analyse des requêtes, recherche indexée ou en direct
├── deepsearch.rs      recherche approfondie multithread (noms + contenu), progression
├── folderthumbs.rs    aperçus des images dans les icônes des dossiers
├── instance.rs        instance unique, arrière-plan (socket locale, --background, --new-process)
├── updater.rs         mise à jour automatique depuis les Releases GitHub (SHA-256, remplacement de l'exe)
├── thumbs.rs          service de miniatures (LIFO, générations, LRU GPU, cache SQLite)
├── imaging.rs         décodage rapide (JPEG réduit en DCT, EXIF, QOI)
├── preview.rs         chargement du volet de visualisation
├── textedit.rs        modification des fichiers texte dans le volet (encodages, CRLF)
├── pdf.rs             rendu des pages PDF (aperçu, miniatures)
├── trashbin.rs        corbeille des trois systèmes
├── platform/          Windows (Shell API, presse-papiers, miniatures, lecteurs), macOS, Linux
└── ui/                thème Material 3 (palette tonale générée depuis l'accent), widgets,
                       barre de titre, barres d'outils, volet de navigation, vues, pages, dialogues
packaging/             paquets macOS et Linux, icône, essai de démarrage
```

Base de données (`FileExplorerNext.db`) : tables `settings`, `thumbs` (miniatures QOI indexées par
chemin + date + taille, élaguées automatiquement), `dircache` (listings binaires compacts),
`index_snapshots`, `pins`, `recent`, `jobs` (transferts en cours, pour la reprise).

Variables d'environnement utiles : `FEN_DB` (chemin de la base), `FEN_STARTUP_TIMING=1`
(affiche le temps du premier rendu, des listings et des miniatures). Profil de compilation rapide
pour mesurer : `cargo build --profile bench-fast`.

## Licence

MIT
