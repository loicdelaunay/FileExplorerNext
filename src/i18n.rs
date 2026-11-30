//! Minimal runtime translation layer.
//!
//! Strings are written in English in the source code and looked up in a
//! static table when the UI language is French. Unknown strings fall back to
//! English, so a missing translation never breaks the UI.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Lang {
    En,
    Fr,
}

static LANG: AtomicU8 = AtomicU8::new(0);

pub fn set_lang(lang: Lang) {
    LANG.store(lang as u8, Ordering::Relaxed);
}

pub fn lang() -> Lang {
    match LANG.load(Ordering::Relaxed) {
        1 => Lang::Fr,
        _ => Lang::En,
    }
}

/// Detects the language of the operating system UI.
pub fn detect_system_lang() -> Lang {
    let tag = crate::platform::system_locale().to_ascii_lowercase();
    if tag.starts_with("fr") {
        Lang::Fr
    } else {
        Lang::En
    }
}

fn table() -> &'static HashMap<&'static str, &'static str> {
    static TABLE: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    TABLE.get_or_init(|| FR.iter().copied().collect())
}

/// Translates an English UI string into the current language.
pub fn t(s: &'static str) -> &'static str {
    match lang() {
        Lang::En => s,
        Lang::Fr => table().get(s).copied().unwrap_or(s),
    }
}

const FR: &[(&str, &str)] = &[
    // Navigation / locations
    ("Home", "Accueil"),
    ("Gallery", "Galerie"),
    ("This PC", "Ce PC"),
    ("Recycle Bin", "Corbeille"),
    ("Network", "Réseau"),
    ("Desktop", "Bureau"),
    ("Downloads", "Téléchargements"),
    ("Documents", "Documents"),
    ("Pictures", "Images"),
    ("Music", "Musique"),
    ("Videos", "Vidéos"),
    ("Quick access", "Accès rapide"),
    ("Recent", "Récent"),
    ("Recent files", "Fichiers récents"),
    ("Folders", "Dossiers"),
    ("Devices and drives", "Périphériques et lecteurs"),
    ("Local Disk", "Disque local"),
    ("USB Drive", "Lecteur USB"),
    ("CD Drive", "Lecteur de CD"),
    ("Network Drive", "Lecteur réseau"),
    ("RAM Disk", "Disque RAM"),
    ("Search Results in", "Résultats de la recherche dans"),
    ("Search", "Rechercher"),
    ("Search in", "Rechercher dans"),
    ("New tab", "Nouvel onglet"),
    // Commands
    ("New", "Nouveau"),
    ("Folder", "Dossier"),
    ("Text Document", "Document texte"),
    ("Cut", "Couper"),
    ("Copy", "Copier"),
    ("Paste", "Coller"),
    ("Rename", "Renommer"),
    ("Share", "Partager"),
    ("Delete", "Supprimer"),
    ("Delete permanently", "Supprimer définitivement"),
    ("Sort", "Trier"),
    ("View", "Afficher"),
    ("Details", "Détails"),
    ("Preview", "Aperçu"),
    ("Open", "Ouvrir"),
    ("Open with...", "Ouvrir avec..."),
    ("Open in new tab", "Ouvrir dans un nouvel onglet"),
    ("Open in new window", "Ouvrir dans une nouvelle fenêtre"),
    ("Open file location", "Ouvrir l'emplacement du fichier"),
    ("Open in Terminal", "Ouvrir dans le Terminal"),
    ("Run as administrator", "Exécuter en tant qu'administrateur"),
    ("Copy as path", "Copier en tant que chemin d'accès"),
    ("Properties", "Propriétés"),
    ("Pin to Quick access", "Épingler dans Accès rapide"),
    ("Unpin from Quick access", "Désépingler d'Accès rapide"),
    ("Select all", "Sélectionner tout"),
    ("Select none", "Ne rien sélectionner"),
    ("Invert selection", "Inverser la sélection"),
    ("Options", "Options"),
    ("Undo", "Annuler"),
    ("Refresh", "Actualiser"),
    ("Back", "Précédent"),
    ("Forward", "Suivant"),
    ("Up", "Monter"),
    ("Restore", "Restaurer"),
    ("Restore all items", "Restaurer tous les éléments"),
    ("Restore the selected items", "Restaurer les éléments sélectionnés"),
    ("Empty Recycle Bin", "Vider la Corbeille"),
    ("Close tab", "Fermer l'onglet"),
    ("Close other tabs", "Fermer les autres onglets"),
    ("Duplicate tab", "Dupliquer l'onglet"),
    ("Minimize", "Réduire"),
    ("Maximize", "Agrandir"),
    ("Close", "Fermer"),
    ("Cancel", "Annuler"),
    ("OK", "OK"),
    ("Apply", "Appliquer"),
    ("Yes", "Oui"),
    ("No", "Non"),
    ("Skip", "Ignorer"),
    ("Replace", "Remplacer"),
    ("Keep both", "Conserver les deux"),
    ("Do this for all conflicts", "Faire de même pour tous les conflits"),
    // Columns
    ("Name", "Nom"),
    ("Date modified", "Modifié le"),
    ("Date created", "Date de création"),
    ("Type", "Type"),
    ("Size", "Taille"),
    ("Original location", "Emplacement d'origine"),
    ("Date deleted", "Date de suppression"),
    ("Location", "Emplacement"),
    ("Folder path", "Chemin du dossier"),
    ("Ascending", "Croissant"),
    ("Descending", "Décroissant"),
    // Views
    ("Extra large icons", "Très grandes icônes"),
    ("Large icons", "Grandes icônes"),
    ("Medium icons", "Icônes moyennes"),
    ("Small icons", "Petites icônes"),
    ("List", "Liste"),
    ("Tiles", "Mosaïques"),
    ("Content", "Contenu"),
    ("Compact view", "Affichage compact"),
    ("Show", "Afficher"),
    ("Navigation pane", "Volet de navigation"),
    ("Details pane", "Volet Détails"),
    ("Preview pane", "Volet de visualisation"),
    ("Item check boxes", "Cases à cocher des éléments"),
    ("File name extensions", "Extensions de noms de fichiers"),
    ("Hidden items", "Éléments masqués"),
    // Status
    ("items", "éléments"),
    ("item", "élément"),
    ("selected", "sélectionné(s)"),
    ("items selected", "éléments sélectionnés"),
    ("item selected", "élément sélectionné"),
    ("Working on it...", "Traitement en cours..."),
    ("This folder is empty.", "Ce dossier est vide."),
    ("No items match your search.", "Aucun élément ne correspond à votre recherche."),
    ("Searching...", "Recherche en cours..."),
    ("from index", "depuis l'index"),
    ("Recycle Bin is empty.", "La Corbeille est vide."),
    ("free of", "libres sur"),
    ("Indexing", "Indexation"),
    ("Index ready", "Index prêt"),
    ("files indexed", "fichiers indexés"),
    // Types
    ("File folder", "Dossier de fichiers"),
    ("File", "Fichier"),
    ("Application", "Application"),
    ("Shortcut", "Raccourci"),
    ("Drive", "Lecteur"),
    ("System Folder", "Dossier système"),
    // Preview / details pane
    ("Select a file to preview.", "Sélectionnez un fichier à afficher en aperçu."),
    ("No preview available.", "Aucun aperçu disponible."),
    ("Select a single file to get more information and share your cloud content.", "Sélectionnez un seul fichier pour obtenir plus d'informations."),
    ("Dimensions", "Dimensions"),
    ("Modified", "Modifié"),
    ("Created", "Créé"),
    ("Accessed", "Dernier accès"),
    ("Contains", "Contient"),
    ("Attributes", "Attributs"),
    ("Read-only", "Lecture seule"),
    ("Hidden", "Caché"),
    ("System", "Système"),
    ("Files", "Fichiers"),
    ("Calculating...", "Calcul en cours..."),
    ("General", "Général"),
    ("Size on disk", "Taille sur le disque"),
    ("Opens with", "S'ouvre avec"),
    // Dialogs
    ("Are you sure you want to permanently delete this item?", "Voulez-vous vraiment supprimer définitivement cet élément ?"),
    ("Are you sure you want to permanently delete these items?", "Voulez-vous vraiment supprimer définitivement ces éléments ?"),
    ("Are you sure you want to permanently delete all items in the Recycle Bin?", "Voulez-vous vraiment supprimer définitivement tous les éléments de la Corbeille ?"),
    ("Replace or Skip Files", "Remplacer ou ignorer les fichiers"),
    ("The destination already has a file named", "La destination contient déjà un fichier nommé"),
    ("Copying", "Copie de"),
    ("Moving", "Déplacement de"),
    ("Deleting", "Suppression de"),
    ("Restoring", "Restauration de"),
    ("Emptying Recycle Bin", "Vidage de la Corbeille"),
    ("Preparing...", "Préparation..."),
    ("remaining", "restant"),
    ("Folder Options", "Options des dossiers"),
    ("Appearance", "Apparence"),
    ("Theme", "Thème"),
    ("System default", "Paramètre système"),
    ("Light", "Clair"),
    ("Dark", "Sombre"),
    ("Accent color", "Couleur d'accentuation"),
    ("Language", "Langue"),
    ("Automatic", "Automatique"),
    ("Behavior", "Comportement"),
    ("Single-click to open an item", "Ouvrir les éléments d'un simple clic"),
    ("Display delete confirmation dialog", "Afficher la boîte de dialogue de confirmation de suppression"),
    ("Show folders before files", "Afficher les dossiers avant les fichiers"),
    ("Show thumbnails instead of icons", "Afficher des miniatures au lieu d'icônes"),
    ("Use system file icons", "Utiliser les icônes système des fichiers"),
    ("Search index", "Index de recherche"),
    ("Indexed locations", "Emplacements indexés"),
    ("Add current folder", "Ajouter le dossier actuel"),
    ("Remove", "Supprimer"),
    ("Rebuild index", "Reconstruire l'index"),
    ("Cache", "Cache"),
    ("Clear thumbnail cache", "Vider le cache des miniatures"),
    ("Database", "Base de données"),
    ("UI scale", "Échelle de l'interface"),
    ("Error", "Erreur"),
    ("Location is not available", "L'emplacement n'est pas disponible"),
    ("Could not find", "Impossible de trouver"),
    ("A file name can't contain any of the following characters:", "Un nom de fichier ne peut pas contenir les caractères suivants :"),
    ("New folder", "Nouveau dossier"),
    ("New Text Document", "Nouveau document texte"),
    ("Copied", "Copié"),
    ("Path copied to clipboard", "Chemin copié dans le Presse-papiers"),
    ("Show more options", "Afficher plus d'options"),
    ("Pinned", "Épinglé"),
    ("Navigate", "Naviguer"),
    ("Expand", "Développer"),
    ("Collapse", "Réduire"),
    ("Group by", "Regrouper par"),
    ("None", "(Aucun)"),
    ("Today", "Aujourd'hui"),
    ("Yesterday", "Hier"),
    ("Earlier this week", "Plus tôt dans la semaine"),
    ("Last week", "La semaine dernière"),
    ("Earlier this month", "Plus tôt ce mois-ci"),
    ("Last month", "Le mois dernier"),
    ("Earlier this year", "Plus tôt cette année"),
    ("A long time ago", "Il y a longtemps"),
    ("Pictures folder", "Dossier Images"),
    ("Your photos will show up here.", "Vos photos s'afficheront ici."),
    ("Files you've opened recently will show up here.", "Les fichiers que vous avez ouverts récemment s'afficheront ici."),
    ("Folders you pin will show up here.", "Les dossiers que vous épinglez s'afficheront ici."),
    ("Open folder", "Ouvrir le dossier"),
    ("Clear recent files", "Effacer les fichiers récents"),
    ("Remove from Recent", "Supprimer de la liste Récent"),
    ("Image", "Image"),
    ("Video", "Vidéo"),
    ("Audio", "Audio"),
    ("Archive", "Archive"),
    ("Document", "Document"),
    ("Code", "Code"),
    ("Kind", "Genre"),
    ("Paste shortcut", "Coller le raccourci"),
    ("Thumbnails", "Miniatures"),
    ("thumbnails cached", "miniatures en cache"),
    ("Keyboard shortcuts", "Raccourcis clavier"),
    ("About", "À propos"),
];
