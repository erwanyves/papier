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

- Import automatique des nouveaux PDF/PNG/JPG/JPEG/BMP/TIF du dossier `Images\Scans` : contrôle toutes les 3 secondes, taille et date stables pendant 2 secondes, mémoire SQLite des imports et fichiers sources toujours conservés.
- Bouton « Ouvrir l'appli Scanneur » : Microsoft Scanneur peut enregistrer dans le dossier surveillé pendant que Papier importe en arrière-plan.
- Relecture OCR Windows des documents Paperwork ou du document affiché : progression page par page, annulation sans perte, et remplacement seulement si le nouveau texte contient davantage de caractères alphanumériques.
- Les images trop grandes pour `OcrEngine.MaxImageDimension` sont réduites dans une copie temporaire ; les pages enregistrées et les originaux Paperwork restent intacts.
- Importer plusieurs PDF ou images ; chaque fichier devient un document.
- Ajouter des pages au document ouvert depuis le menu « Actions ».
- Scanner en plateau ou chargeur avec l'API WinRT `Windows.Devices.Scanners`, WIA Automation restant disponible en secours.
- Reconnaissance OCR française, anglaise ou bilingue : Tesseract lorsqu'il est installé, sinon OCR Windows.
- Recherche multi-mots dans les titres, étiquettes et textes reconnus.
- Étiquettes colorées, groupement par mois, vignettes et navigation entre pages.
- Rotation, rognage non destructif, suppression de pages et modification du titre.
- Export PDF, avec texte OCR invisible sélectionnable dans les PDF produits.
- Préférences locales, aide et exemples initiaux remplaçables.

## Stockage

Le dossier de données (`%LOCALAPPDATA%\Papier` sous Windows, `~/Library/Application Support/Papier` sous macOS, `~/.local/share/Papier` sous Linux) contient `papier.db`, `pages\`, `preferences.json` et `crash.log` si une panique se produit. Le premier lancement crée trois documents d'exemple s'il n'existe aucun document.

## Limites connues

- L'acquisition utilise prioritairement WinRT ; les scanners exclusivement TWAIN ne sont pas pris en charge. Seuls les formats, la couleur et la résolution déclarés compatibles sont configurés ; aucune zone, luminosité ou propriété facultative n'est envoyée.
- Sur l'EPSON Perfection V200, WinRT détecte le plateau et accepte une configuration bitmap couleur à 300 dpi. L'acquisition utilise le pont PowerShell `AsTask`, comme l'OCR, et PowerShell reste masqué (`CREATE_NO_WINDOW`). Après un arrêt de test, le service Windows conserve actuellement `0x80210006` (« périphérique occupé ») dès `FromIdAsync`, avant la création d'une image. Le redémarrage du service et l'arrêt de son processus sont refusés sans droits administrateur : une page réelle et son document ne sont donc pas encore validés. Il faut libérer le scanner (redémarrage du service Windows d'acquisition d'images ou de Windows), puis relancer `--scan-test`.
- La qualité de l'OCR Windows dépend de la page et des modules linguistiques installés ; les erreurs de reconnaissance restent possibles.
- Le rognage se règle avec des pourcentages de marge dans cette première version.
- Aucun original visuel n'a été fourni : l'interface est une création originale inspirée fonctionnellement de Paperwork/OpenPaper.
