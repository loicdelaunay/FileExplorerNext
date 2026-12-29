**File Explorer Next 0.13.1** — clone de l'Explorateur de fichiers de Windows 11 en Rust, interface Material Design 3, pour **Windows, macOS et Linux**.

| Système | Fichier à télécharger |
|---|---|
| Windows 10/11 | `FileExplorerNext.exe` |
| macOS 12+ sur **puce M** (Apple Silicon) | `FileExplorerNext-macos-apple-silicon.dmg` |
| macOS 12+ sur Intel | `FileExplorerNext-macos-universal.dmg` |
| Linux x86_64 | `FileExplorerNext-linux-x86_64.deb` ou `.tar.gz` |

Les versions déjà installées se mettent à jour toutes seules : l'application propose cette version au démarrage (*Installer et redémarrer*).

**Premier lancement sur Mac** : l'application n'a pas de signature de développeur Apple, macOS la bloque la première fois. Après avoir essayé de l'ouvrir, aller dans *Réglages Système → Confidentialité et sécurité → Ouvrir quand même*. Pour la Corbeille et les dossiers protégés, l'autoriser aussi dans *Accès complet au disque*.

## Nouveautés de la 0.13.1

- **Version dédiée aux Mac à puce M** (M1 et suivantes) : sans la partie Intel, donc environ deux fois plus légère. La version universelle était déjà native sur ces Mac : la vitesse est la même. La mise à jour automatique choisit la bonne.

## Nouveautés de la 0.13.0

- **Disponible sur macOS et Linux**, avec la même interface et les mêmes fonctions : raccourcis avec ⌘, barre de menus, Corbeille du Finder, applications affichées avec leur icône, miniatures du système, lancement à l'ouverture de session. Copie instantanée sur un même disque quand il le permet (APFS, Btrfs…).
- **Nouveau moteur d'affichage** : toute l'interface est réécrite avec GPUI, dessinée par la carte graphique et seulement quand quelque chose change. L'aspect, les réglages, les onglets et les favoris sont conservés.
- **Mise à jour automatique sur les trois systèmes** : la nouvelle version est essayée avant de remplacer l'ancienne sous macOS et Linux.
- **Améliorations** :
  - favoris réorganisables par glisser-déposer ;
  - adresse : choix d'une suggestion avec les flèches ;
  - dialogues utilisables au clavier (Tab, Entrée, Échap), et *Enregistrer les modifications ?* ne perd plus le texte si on clique à côté ou si une erreur s'affiche en même temps ;
  - recherche dans un dossier caché ou un lien d'un emplacement indexé : elle ne trouvait rien.
- **Ce qui change** : la carte graphique se choisit entre *Automatique*, *Économie d'énergie* et *Hautes performances* (plus par son nom), sous Windows seulement ; le rendu du texte a trois choix au lieu de cinq. Un ancien réglage qui n'existe plus revient à sa valeur par défaut, les autres sont gardés.

## Nouveautés de la 0.12.0

Version de fiabilité : relecture complète du logiciel, mise à jour conseillée.

- **Copies et déplacements plus sûrs** :
  - un fichier en cours de copie porte un nom provisoire (`.fen-part`) et ne prend son nom définitif qu'une fois complet : plus de fichier tronqué après une annulation, et avec *Remplacer* l'ancien fichier reste intact tant que le nouveau n'est pas prêt (même si la source est verrouillée ou le disque plein) ;
  - un déplacement vers un autre disque ne supprime que les fichiers réellement copiés : un fichier *Ignoré*, en échec, ajouté ou modifié entre-temps reste à sa place ;
  - la reprise d'un transfert interrompu ne touche plus aux fichiers déjà déplacés ni aux autres fichiers de la destination (elle redemande en cas de conflit) ;
  - *Conserver les deux* en copie multithread ne peut plus faire arriver deux fichiers sous le même nom ; un même fichier atteint par deux chemins (jonction, lecteur `subst`…) n'est plus remplacé par lui-même ;
  - deux transferts qui posent une question en même temps : les questions s'affichent l'une après l'autre.
- **Ctrl+Z** : annuler une copie fusionnée dans un dossier existant ne retire que les éléments ajoutés ; annuler un renommage ou un déplacement n'écrase plus un fichier créé depuis. L'annulation s'exécute en arrière-plan.
- **Archives** : une archive piégée (`C:…`, noms réservés) ne peut plus écrire hors du dossier d'extraction.
- **Plus de gel de la fenêtre** avec un partage réseau déconnecté ou un disque en veille : favoris, barre d'adresse, menus du fil d'Ariane, Ctrl+K, ouverture de fichiers, surveillance et restauration des onglets interrogent le disque en arrière-plan. Un dossier qui ne répond pas ne bloque plus les autres.
- **Plus fluide** avec beaucoup d'éléments : sélection de centaines de milliers de fichiers, fichiers coupés, filtre Ctrl+F (sans nouveau tri), arborescence avec des milliers de sous-dossiers ; un dossier où un programme écrit en continu est relu moins souvent.
- **Journal des erreurs** (Options → Avancé) : une erreur interne est enregistrée, et signalée au démarrage suivant si elle a fermé l'application. Un fichier corrompu n'arrête plus les miniatures ou l'aperçu.
- **Éditeur de texte** : le texte n'est plus perdu si le disque est plein pendant l'enregistrement ; les fins de ligne mélangées sont conservées.
- **Afficher plus d'options** : les sous-menus de Windows (*Envoyer vers*, *Ouvrir avec*…) se remplissent, et répondre *Non* à une question n'affiche plus d'erreur.

## Nouveautés de la 0.11.0

- **Choix de la carte graphique** (Options → Avancé → *Carte graphique*) :
  - *Automatique* (par défaut) : la carte choisie par le système — sous Windows, celle réglée dans Paramètres → Système → Écran → Graphiques pour l'application (sur un portable, en général la carte intégrée, plus économe) ;
  - *Économie d'énergie* (carte intégrée en priorité) ou *Hautes performances* (carte dédiée en priorité) ;
  - ou une carte précise parmi celles détectées (nom, type intégrée / dédiée / logicielle, API Vulkan, DirectX 12, OpenGL).
  
  La carte réellement utilisée est affichée. Le changement s'applique au redémarrage : bouton *Redémarrer maintenant* (désactivé pendant un transfert). Si la carte choisie n'est plus disponible, le choix automatique est utilisé, l'application démarre toujours.
- Avant, l'application demandait toujours la carte la plus performante ; *Automatique* suit maintenant le choix du système.
- Après une mise à jour ou un redémarrage, la nouvelle fenêtre reprend le rôle d'instance résidente (ouverture instantanée), comme au démarrage normal.

## Nouveautés de la 0.10.0

- **Moteur de suppression intégré** (Options → Copie → Suppression, activé par défaut), plus rapide que celui de Windows :
  - **Corbeille** : l'élément est déplacé directement dans la Corbeille de son disque (`$Recycle.Bin`, avec la fiche que Windows y range), un simple renommage : instantané même pour un dossier de centaines de milliers de fichiers, là où Windows parcourt d'abord tout le contenu. Les éléments restent visibles et restaurables dans la Corbeille de Windows comme dans l'application, Ctrl+Z fonctionne.
  - **Suppression définitive** (Maj+Suppr) et **vidage de la Corbeille** : plusieurs threads suppriment les fichiers pendant le parcours des dossiers, sans les compter avant ; la carte affiche le nombre d'éléments supprimés en direct. Les fichiers en lecture seule sont supprimés aussi ; les liens (raccourcis de dossier, jonctions) sont supprimés sans toucher à leur cible.
  - Lecteurs réseau ou amovibles et Corbeille désactivée : la suppression passe par Windows comme avant. Option désactivée : comportement d'avant.
- **Fichier bloqué** : quand un fichier ou un dossier ne peut pas être supprimé parce qu'il est ouvert, l'erreur indique quel programme ou service le garde ouvert, par exemple *Utilisé par : Microsoft Word (WINWORD.EXE, PID 4312)*.
- Correction : certaines fenêtres de confirmation (par exemple *Supprimer définitivement* dans la Corbeille) prenaient toute la hauteur de la fenêtre avec un grand vide.

## Nouveautés de la 0.9.0

- **Menu « … » sur la carte de copie** : forcer à tout moment *Copier en ZIP* ou *Copier en multithread* pour cette copie (avec confirmation), sans attendre que la carte le propose. Quand la copie est déjà multithread, le menu indique le nombre de fichiers copiés en même temps.
- **Analyse longue → « Copier en ZIP »** : l'étape *Préparation…* (analyse des fichiers avant la copie) affiche maintenant le nombre d'éléments trouvés et leur taille ; si elle dure plus de 30 secondes, la carte propose *Copier en ZIP* (rien n'est encore copié, tout est écrit dans un seul ZIP à la destination).
- **Correction du glisser-déposer vers Chrome / Google Drive** : glisser un fichier (un ZIP par exemple) vers Google Drive dans Chrome affichait le curseur interdit. Le glissement fournit maintenant l'objet de données de l'Explorateur avec la liste de fichiers classique (`CF_HDROP`) que Chrome attend.
- **Marge à gauche des fichiers et dossiers** (vue Détails, Liste, icônes) : un clic droit dans cette marge ouvre le menu du dossier (*Coller*, *Nouveau*…) pour coller dans le dossier affiché plutôt que dans un élément ; elle sert aussi à commencer une sélection au lasso.

## Nouveautés de la 0.8.1

- **Réorganiser les dossiers épinglés par glisser-déposer** : dans le volet de navigation comme dans les cartes *Accès rapide* de l'Accueil, faire glisser un dossier épinglé ; une ligne indique où il va se placer. L'ordre est enregistré. Déposer des fichiers sur un dossier épinglé les y copie / déplace toujours comme avant.

## Nouveautés de la 0.8.0

- **Modifier les fichiers texte dans le volet de visualisation** (Alt+P) : bouton *Modifier* sur l'aperçu des fichiers texte et code (txt, md, json, xml, ini, log, csv, sources…, jusqu'à 4 Mo), *Enregistrer* ou Ctrl+S. L'encodage (UTF-8 avec ou sans BOM, UTF-16, ANSI) et les fins de ligne Windows (CRLF) ou Unix (LF) sont conservés ; le fichier est réécrit sur place (attributs et date de création inchangés). Modifications non enregistrées : confirmation en sélectionnant un autre fichier ou en quittant (*Enregistrer*, *Ne pas enregistrer*, *Annuler*) ; si un autre programme a modifié le fichier entre-temps, l'application demande avant de le remplacer.
- **Zoom dans l'aperçu des PDF** : boutons zoom avant / arrière / *Ajuster au volet*, Ctrl + molette autour du pointeur, double-clic (ajusté ↔ 200 %), jusqu'à 800 % ; la page zoomée se déplace en la faisant glisser et est **recalculée nette** à chaque niveau de zoom.
- **Qualité de l'aperçu des PDF** (Options → Affichage) : Rapide, Normal (par défaut), Haute, Maximum — résolution du rendu des pages (plus net, plus de mémoire).
- **Trier fichiers et dossiers ensemble** (Options → Affichage) : les dossiers ne sont plus regroupés en premier, tout est trié par nom, date, taille ou type côte à côte.
- **Copie lente → « Multithread »** : quand une copie a encore plus de 3 minutes à faire, la carte propose de copier les fichiers restants plusieurs à la fois, pour cette copie uniquement (confirmation avec le nombre de fichiers simultanés), sans redémarrer la copie.
- **Correction du glisser-déposer** : déposer une sélection sur un dossier de la liste (par exemple tout sélectionner, désélectionner un dossier puis glisser le reste dedans) ne faisait rien ; le dossier sous le pointeur reçoit maintenant les éléments.
- L'aperçu des fichiers texte affiche correctement les fichiers ANSI et UTF-16.

## Nouveautés de la 0.7.0

- **Copie parallèle** (Options → Copie, désactivée par défaut) : plusieurs fichiers d'une même copie sont copiés en même temps, avec le nombre choisi (2 à 64, curseur). Les dossiers et les conflits sont traités d'abord, puis les fichiers sont répartis entre les threads, les plus gros en premier. Pause, ignorer, vérification CRC32, reprise après redémarrage et fichiers en échec fonctionnent comme en copie classique. Plus rapide avec beaucoup de petits fichiers, les SSD et les lecteurs réseau ; sur un seul disque dur (HDD), un fichier à la fois reste souvent plus rapide. Les déplacements restent séquentiels.
- **Compression** : le nombre de cœurs utilisés se règle aussi dans Options → Copie (*Utiliser tous les cœurs du processeur*, par défaut, ou un nombre choisi). La compression était déjà parallèle : le ZIP compresse les fichiers d'une archive en même temps (un par thread), le 7z découpe les données en blocs LZMA2 compressés en parallèle.
- **Confirmation avant « Copier en ZIP »** : la fenêtre rappelle que la copie s'arrête, que les éléments déjà copiés sont supprimés et que tout sera écrit dans un seul ZIP (avec le dossier de destination) ; *Continuer la copie* ne change rien.

## Nouveautés de la 0.6.0

- **Ouverture instantanée** : fermer la fenêtre laisse File Explorer Next tourner en arrière-plan (caches, index et miniatures restent chargés). Relancer l'exe, ouvrir un dossier, Win+E ou « Afficher dans le dossier » réaffiche la fenêtre en quelques millisecondes, avec le dossier demandé (et le fichier sélectionné). Option *Rester en arrière-plan après la fermeture* dans Options → Général ; menu *…* → *Quitter* pour le fermer complètement.
- **Lancer au démarrage de Windows** (Options → Général) : démarre en arrière-plan à l'ouverture de session, prêt instantanément.

## Nouveautés de la 0.5.0

- **Aperçu des PDF** : le volet de visualisation affiche les pages des PDF (*Page 1 / 12* avec boutons précédente / suivante) et les grandes icônes montrent la première page — moteur intégré, sans lecteur PDF ni DLL. Un PDF abîmé n'affecte que son propre aperçu.
- **Explorateur par défaut, pour mon compte ou pour tous** : la petite flèche à droite de *Utiliser File Explorer Next par défaut* permet de choisir *pour mon compte* (sans droits administrateur) ou *pour tous les utilisateurs* (administrateur, invite Windows).
- **« Afficher dans le dossier » de Chrome** (et des autres applications) s'ouvre dans File Explorer Next, avec le fichier sélectionné quand il est transmis. Les dossiers spéciaux (Panneau de configuration…) restent ouverts par l'Explorateur. *Rétablir l'Explorateur Windows* remet exactement les valeurs d'origine.

## Nouveautés de la 0.4.x

- **Remplacer l'Explorateur Windows** (Options → Général → *Explorateur par défaut*) : les dossiers, les lecteurs et Win+E s'ouvrent dans File Explorer Next.
- **Icônes système nettes** : chaque icône est demandée à la taille exacte de l'affichage (16 px en Détails à 100 %…) et dessinée pixel pour pixel, comme dans l'Explorateur.

## Nouveautés de la 0.3.0

- **Copier en ZIP** : pendant une longue copie (plus de 1000 éléments, plus de 2 minutes) vers une clé ou un disque USB, une carte SD ou un chemin réseau, un bouton arrête la copie et écrit tout dans un seul ZIP sur la destination, beaucoup plus rapide pour des milliers de petits fichiers.
- **Copie annulée** : proposition de supprimer de la destination les éléments déjà copiés, ou de les conserver.
- **Glisser-déposer vers les autres applications** : les fichiers glissés hors de la fenêtre se déposent dans Chrome (Google Drive…), la messagerie, l'Explorateur, comme depuis l'Explorateur Windows.
- **Rendu du texte** (Options → Apparence) : *Système* par défaut (suit le réglage ClearType de Windows et son contraste), ClearType, Lissé, Net (pixel perfect), Sans hinting, avec aperçu.
- **Onglets** cliquables jusqu'au bord haut de l'écran quand la fenêtre est agrandie.

## Depuis la 0.1.0

- Compression depuis le clic droit (*Compresser vers* : ZIP, 7z, options avancées) : ZIP Deflate / Zstandard, 7z LZMA2, niveaux, multithread, mot de passe AES-256.
- Recherche approfondie (tous les sous-dossiers, contenu des fichiers, tout le PC) avec progression ; Ctrl+K continue la recherche sur tout le PC en arrière-plan.
- Emplacements indexés et taille maximale de l'index en Mo.
- Aperçu des images dans les icônes des dossiers.
- Options en onglets (Général, Affichage, Navigation, Recherche, Copie, Apparence, Avancé) avec les options des dossiers de l'Explorateur Windows, *Valeurs par défaut* et *Rétablir*.
- Moteur de copie à la TeraCopy : pause, reprise après redémarrage, vérification CRC32, nouvel essai des fichiers en échec.
- Mise à jour automatique depuis les releases GitHub (SHA-256 vérifié).

## Installation

1. Téléchargez `FileExplorerNext.exe` ci-dessous (Windows 10/11 x64).
2. Placez-le où vous voulez et lancez-le. Aucune installation, aucune DLL ni runtime Visual C++ requis.
3. La base `FileExplorerNext.db` (réglages, cache des miniatures et des dossiers, index de recherche) est créée à côté de l'exe, ou dans `%LOCALAPPDATA%\FileExplorerNext` si le dossier n'est pas accessible en écriture.

L'exe n'est pas signé : au premier lancement, Windows SmartScreen peut afficher « Windows a protégé votre ordinateur » → *Informations complémentaires* → *Exécuter quand même*.

Vérification de l'intégrité : `FileExplorerNext.exe.sha256` (`Get-FileHash FileExplorerNext.exe -Algorithm SHA256`).
