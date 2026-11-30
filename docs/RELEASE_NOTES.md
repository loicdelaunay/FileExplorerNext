Première version de **File Explorer Next** : un clone de l'Explorateur de fichiers de Windows 11 en Rust, avec une interface Material Design 3.

## Installation

1. Téléchargez `FileExplorerNext.exe` ci-dessous (Windows 10/11 x64).
2. Placez-le où vous voulez et lancez-le. Aucune installation, aucune DLL ni runtime Visual C++ requis.
3. La base `FileExplorerNext.db` (réglages, cache des miniatures et des dossiers, index de recherche) est créée à côté de l'exe, ou dans `%LOCALAPPDATA%\FileExplorerNext` si le dossier n'est pas accessible en écriture.

L'exe n'est pas signé : au premier lancement, Windows SmartScreen peut afficher « Windows a protégé votre ordinateur » → *Informations complémentaires* → *Exécuter quand même*.

Vérification de l'intégrité : `FileExplorerNext.exe.sha256` (`Get-FileHash FileExplorerNext.exe -Algorithm SHA256`).

## Contenu

- Onglets, barre d'adresse en fil d'Ariane, recherche instantanée (index en mémoire persisté dans SQLite), volet de navigation, Accueil, Galerie, Ce PC, Corbeille
- 8 modes d'affichage virtualisés (testé avec 200 000 fichiers dans un dossier), miniatures multithread mises en cache
- Copier / couper / coller compatibles avec l'Explorateur Windows, glisser-déposer, Ctrl+Z, gestion des conflits
- Boîte Propriétés native, « Ouvrir avec », « Afficher plus d'options » (vrai menu contextuel Windows)
- Thème clair / sombre, couleur d'accent, français / anglais

Détails et raccourcis : voir le [README](https://github.com/loicdelaunay/FileExplorerNext#readme).

## Statut

Version préliminaire : l'application a été testée sous Linux et l'exe est compilé et testé par la CI Windows, mais les fonctions propres à Windows (Propriétés, menu contextuel natif, presse-papiers de fichiers, miniatures système, coins arrondis de la fenêtre) n'ont pas encore été essayées sur une vraie machine Windows. Les retours sont les bienvenus via les *Issues*.
