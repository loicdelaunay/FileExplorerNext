**File Explorer Next 0.4.0** — clone de l'Explorateur de fichiers de Windows 11 en Rust, interface Material Design 3.

Les versions 0.2.0 et suivantes se mettent à jour toutes seules : l'application propose cette version au démarrage (*Installer et redémarrer*).

## Nouveautés de la 0.4.0

- **Remplacer l'Explorateur Windows** (Options → Général → *Explorateur par défaut*) : les dossiers, les lecteurs et Win+E s'ouvrent dans File Explorer Next. Pour votre compte uniquement, sans droits administrateur ; le bouton *Rétablir l'Explorateur Windows* annule tout. Si l'exe est déplacé, l'enregistrement suit au lancement suivant.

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
