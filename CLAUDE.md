# Papier : règles pour les modifications

Application Rust (eframe/egui 0.32, SQLite). Yves compile avec `compiler.bat` (résultat dans `compilation.log`) et publie avec `publier.bat <version> "<notes>"`. Les commentaires du code sont en français ; le README est en anglais.

## Interface en 5 langues (obligatoire pour toute mise à jour)

L'anglais est la langue de référence. Langues : en, fr, de, es, it. La langue suit le système (anglais si elle n'est pas reconnue), ou le choix des Préférences, ou la variable `PAPIER_LANG`.

1. Tout texte affiché à l'utilisateur s'écrit en anglais avec `t!` :
   - texte fixe : `t!("Export native format")` → `&'static str` ;
   - avec des valeurs : `t!("{count} page(s) deleted", count = n)` → `String` (noms entre accolades, jamais `{}` ou `{0}`).
   - Dans la bibliothèque : `crate::t!(…)`. Dans `main.rs` : `use papier::t;`. Dans `ui.rs`, `t` est déjà importé.
   - Le texte doit être un littéral directement dans `t!(…)` (pas de `concat!`, pas de variable) : c'est ce que le test lit.
2. Ajouter un bloc dans `src/i18n/translations.txt`, sous le commentaire `# src/<fichier>.rs` concerné, lignes dans cet ordre, blocs séparés par une ligne vide :
   ```
   en: {count} page(s) deleted
   fr: {count} page(s) supprimée(s)
   de: {count} Seite(n) gelöscht
   es: {count} página(s) eliminada(s)
   it: {count} pagina/e eliminata/e
   ```
   `\n` pour un retour à la ligne. Les mêmes `{noms}` dans les 5 langues. Supprimer le bloc d'un texte retiré du code.
3. Lancer `cargo test i18n` : il échoue si un `t!` n'a pas de traduction, si une langue manque, si les `{noms}` diffèrent ou si une entrée ne sert plus.
4. Dates : `model::long_date`, `model::short_date`, `model::month_name` (déjà traduits). Nombre de pages : `page_count(n)` dans `ui.rs`.

Ne pas traduire : les messages de diagnostic (`eprintln!`, `--self-test`, `--scan-test`, `paperwork_worker`, `import-paperwork.log`), les noms de dossiers sur le disque (`_corbeille`, `_conflits`, `_avant-recuperation`, `Papier référence`) et l'identifiant interne `Tesseract (choisi)` (affiché via `engine_origin()`).

Les tests unitaires tournent toujours en français (langue par défaut sous `cfg(test)`), car beaucoup vérifient des textes français.

## Journal des erreurs et rapport (`src/report.rs`)

Le rapport peut devenir une issue GitHub publique : aucune donnée d'un document (titre, nom de fichier, texte) ne doit entrer dans `errors.log`.

- Erreur affichée : `app.notify(…, true)` la note déjà.
- Erreur d'arrière-plan : `report::background("quoi, en anglais", &error)`, pas `eprintln!`.
- Étape du scanner : `report::scan_step("texte technique en anglais")`.
- Dans un `t!`, une valeur qui vient de l'utilisateur ne s'appelle jamais `{error}`, `{details}`, `{detail}`, `{log}`, `{reason}`, `{message}`, `{step}`, `{code}` ni `{version}` : ces noms-là sont gardés, tous les autres sont masqués.

## Historique des versions (fenêtre « ? »)

`historique.txt`, une ligne par version, la plus récente en tête, champs séparés par des tabulations :

```
0.9.0<TAB>en: …<TAB>fr: …<TAB>de: …<TAB>es: …<TAB>it: …
```

Avant de proposer une publication, ajouter la ligne traduite de la nouvelle version en tête. `publier.bat` et « Publier Papier.exe » gardent une ligne déjà traduite pour la même version ; sinon ils écrivent les notes saisies telles quelles (affichées dans toutes les langues).

Les deux outils régénèrent aussi `CHANGELOG.md` (libellés anglais, lien vers la Release, date du tag) : ne pas le modifier à la main. Le texte des Releases GitHub vient du même libellé anglais (`scripts/notes_releases.py`, workflows `release.yml` et `release-notes.yml`). Toujours fournir le champ `en:`.

## Vérifier sans Windows

`cargo check` sous Linux, et `cargo check --release --target x86_64-pc-windows-gnu` (avec `gcc-mingw-w64-x86-64`) pour le code `#[cfg(windows)]`.

## Nettoyage à chaque nouvelle version (demande d'Yves)

Après avoir copié une nouvelle version, supprimer de ce dossier ce qui ne sert plus :

- les fichiers de travail déposés par Claude (archives `.tgz`, `_*.txt`, copies de fichiers, essais). Ne pas en laisser : les effacer dès qu'ils ont servi ;
- `target/debug`, et dans `target/release/deps` les anciens `papier-*` et `libpapier-*` (sauf les plus récents), quand aucune compilation ni publication n'est en cours ;
- les anciens installeurs de `dist` (garder le dernier).

Ne jamais supprimer sans demander : `_sauvegardes`, `tools`, les fichiers de Craft Anything (`craft.json`, `transcript.json`, `investigation.cany`…), ni un fichier dont l'origine n'est pas claire. Garder `target/release/papier.exe`. Dire à Yves ce qui a été supprimé.
