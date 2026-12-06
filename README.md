# Papier

Application de bureau pour classer des documents numérisés (Windows, macOS, Linux). Rust, eframe/egui et SQLite : les documents, les images et le texte reconnu restent sur l'ordinateur.

## Installer

Téléchargez l'installeur de votre système dans la page **Releases** du dépôt :

| Système | Fichier | Remarque |
|---|---|---|
| Windows | `-setup.exe` | Application non signée : SmartScreen demande « Informations complémentaires → Exécuter quand même ». |
| macOS (Apple Silicon) | `.dmg` | Application non signée : au premier lancement, clic droit → Ouvrir, ou Réglages → Confidentialité et sécurité → Ouvrir quand même. |
| Linux | `.deb` (Debian, Ubuntu…) ou `.AppImage` | AppImage : `chmod +x Papier*.AppImage` puis lancer. |

### Selon le système

- **Windows** : numérisation directe (WinRT/WIA), bouton « Ouvrir l'appli Scanneur » et OCR Windows intégré.
- **macOS / Linux** : numérisez avec l'outil du système (Capture d'image, Simple Scan…) dans le dossier surveillé (`Images/Scans`) : Papier importe les fichiers automatiquement. L'OCR demande Tesseract (`brew install tesseract tesseract-lang` ou `sudo apt install tesseract-ocr tesseract-ocr-fra`).
- **LibreOffice** est facultatif partout : il améliore l'import des documents bureautiques, un repli intégré existe sans lui.

## Publier une version

Une seule fois : `premiere-publication.bat` (crée le dépôt GitHub et y enregistre la clé de signature).

Ensuite, pour chaque version :

```cmd
publier.bat 0.2.0 "Ce qui change"
```

Le script met la version dans `Cargo.toml`, lance les tests, puis envoie le code et le tag. GitHub Actions construit les installeurs signés des trois systèmes et publie la Release avec `latest.json`.

## Mises à jour

Au démarrage, Papier lit `latest.json` dans la dernière Release et propose la nouvelle version (Installer · Plus tard · Ignorer cette version). Chaque installeur est signé avec la clé privée du projet ; Papier vérifie la signature avec la clé publique `assets/papier.key.pub` avant d'installer. Sous Windows l'installeur se lance et Papier se ferme ; sur macOS et en AppImage l'application est remplacée puis relancée par l'utilisateur ; un paquet `.deb` ouvre la page de téléchargement. Le contrôle peut être désactivé dans les Préférences.

## Lancer

```cmd
cargo run --release
```

## Tests et capture

```cmd
cargo test
cargo run --release -- --self-test
cargo run --release -- --screenshot .\shots\final.png
cargo test --test scan_ui
cargo run --release -- --scan-test
```

`cargo test --test scan_ui` ouvre automatiquement la fenêtre du scanner, détecte les périphériques Windows et vérifie qu'aucune panique n'intervient, sans lancer de numérisation et sans toucher à vos documents. `--scan-test` tente une vraie acquisition sur le premier scanner, puis crée le document avec OCR.

Le test utilise uniquement un dossier temporaire. Il vérifie la reconnaissance Windows sur une image de démonstration, la détection des scanners WinRT et WIA et l'import/export/réouverture d'un PDF de deux pages.

## Fonctions

### Importer et numériser

- Import automatique des nouveaux PDF/PNG/JPG/JPEG/BMP/TIF du dossier `Images\Scans` : contrôle toutes les 3 secondes, taille et date stables pendant 2 secondes, mémoire SQLite des imports et fichiers sources toujours conservés.
- Bouton « Ouvrir l'appli Scanneur » : Microsoft Scanneur peut enregistrer dans le dossier surveillé pendant que Papier importe en arrière-plan.
- Importer plusieurs PDF ou images ; chaque fichier devient un document. Une barre de progression suit les imports en cours.
- Ajouter des pages au document ouvert depuis le menu « Actions ».
- Scanner en plateau ou chargeur avec l'API WinRT `Windows.Devices.Scanners`, WIA Automation restant disponible en secours.
- Reconnaissance OCR française, anglaise ou bilingue : Tesseract lorsqu'il est installé, sinon OCR Windows.
- Relecture OCR Windows des documents Paperwork ou du document affiché : progression page par page, annulation sans perte, et remplacement seulement si le nouveau texte contient davantage de caractères alphanumériques.
- Les images trop grandes pour `OcrEngine.MaxImageDimension` sont réduites dans une copie temporaire ; les pages enregistrées et les originaux Paperwork restent intacts.

### Conserver les originaux

- Chaque fichier importé est copié à l'identique dans le dossier du document (`pages\<id>\originaux`) : les fichiers sources peuvent ensuite être effacés.
- « Exporter format natif » (barre du haut et menu « Actions ») restitue les fichiers d'origine ; sans original (document scanné), il exporte les images des pages. Le bouton est grisé quand les originaux sont tous des PDF.

### Classer

- Étiquettes colorées, groupement par mois, vignettes et navigation entre pages.
- Collections : onglet « Collections » du panneau gauche, clic droit sur un document pour l'ajouter ou le retirer, bandeau « Limité à : … » pour ne voir qu'une collection. Un import fait pendant qu'une collection est active y est ajouté.
- Sélection multiple des documents (Ctrl+clic, Maj+clic, Échap pour annuler) pour ajouter des étiquettes ou une collection, supprimer, ou fusionner.
- Fusion de documents : clic droit sur une sélection → « Fusionner les N documents… ». L'ordre se règle par glisser dans la fenêtre de confirmation ; le premier document garde son titre et sa date, reçoit les pages des autres, leurs originaux, et l'union des étiquettes et collections.
- Info-bulle au survol d'un document : titre complet et étiquettes.

### Rechercher

- Recherche multi-mots dans les titres, étiquettes et textes reconnus. Dans la barre : mots en ET, `OU`, `"expression exacte"`, `#étiquette`, `@collection`, `-exclure` et parenthèses.
- Les mots trouvés sont surlignés dans la page et les vignettes.
- « Recherche avancée… » ouvre une fenêtre flottante (étiquettes toutes ou au moins une, mots-clés en ET ou OU, mots à exclure) ; la liste des documents garde toute sa hauteur.
- Coche « Filtre » au-dessus des vignettes de page : n'affiche que les pages trouvées par la recherche.

### Pages et export

- Rotation, rognage non destructif, suppression de pages (aussi par clic droit) et modification du titre.
- Déplacement des pages par glisser vertical dans la colonne des pages.
- Glisser une page ou un document hors de Papier (vers l'Explorateur, un courriel…) le dépose en PDF.
- Export PDF, avec texte OCR invisible sélectionnable dans les PDF produits.

### Clavier

- Flèches haut/bas pour passer d'un document à l'autre, flèches gauche/droite et Page préc./suiv. pour les pages, Tab pour passer de la colonne des documents à celle des pages.

### Lieu de référence (NAS, disque externe)

- Une copie maîtresse de la base peut être placée sur un NAS ou un disque externe (Préférences). Papier travaille toujours sur la base locale et synchronise dès que la référence est joignable ; la progression indique les fichiers à copier et ceux mis à la corbeille de la référence (`_corbeille`), que l'on peut vider depuis les Préférences.
- Deux PC peuvent partager la même référence, un seul à la fois : un témoin signale le poste qui a Papier ouvert. À l'ouverture sur un autre poste, Papier propose « Ouvrir en lecture seule », « Ouvrir quand même » ou « Quitter » ; un bandeau permet ensuite de « Rouvrir normalement ».
- Si la référence est plus récente, Papier la récupère à l'ouverture (la base locale précédente est conservée à part). À la fermeture, les derniers changements sont envoyés, avec un bouton « Fermer sans attendre ».

### Divers

- Préférences locales, aide et exemples initiaux remplaçables.

## Stockage

Le dossier de données (`%LOCALAPPDATA%\Papier` sous Windows, `~/Library/Application Support/Papier` sous macOS, `~/.local/share/Papier` sous Linux) contient `papier.db`, `pages\` (images des pages et originaux importés), `preferences.json` et `crash.log` si une panique se produit. Le premier lancement crée trois documents d'exemple s'il n'existe aucun document.

## Limites connues

- L'acquisition utilise prioritairement WinRT ; les scanners exclusivement TWAIN ne sont pas pris en charge. Seuls les formats, la couleur et la résolution déclarés compatibles sont configurés ; aucune zone, luminosité ou propriété facultative n'est envoyée.
- Sur l'EPSON Perfection V200, WinRT détecte le plateau et accepte une configuration bitmap couleur à 300 dpi. L'acquisition utilise le pont PowerShell `AsTask`, comme l'OCR, et PowerShell reste masqué (`CREATE_NO_WINDOW`). Après un arrêt de test, le service Windows conserve actuellement `0x80210006` (« périphérique occupé ») dès `FromIdAsync`, avant la création d'une image. Le redémarrage du service et l'arrêt de son processus sont refusés sans droits administrateur : une page réelle et son document ne sont donc pas encore validés. Il faut libérer le scanner (redémarrage du service Windows d'acquisition d'images ou de Windows), puis relancer `--scan-test`.
- La qualité de l'OCR Windows dépend de la page et des modules linguistiques installés ; les erreurs de reconnaissance restent possibles.
- Le rognage se règle avec des pourcentages de marge dans cette première version.
- Aucun original visuel n'a été fourni : l'interface est une création originale inspirée fonctionnellement de Paperwork/OpenPaper.
