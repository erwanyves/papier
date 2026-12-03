"""Choisit les systèmes à construire d'après publication.json (cases de « Publier Papier »).

Usage : python scripts/matrice.py publication.json   -> écrit « matrice=[...] » pour $GITHUB_OUTPUT
"""
import json
import pathlib
import sys

# système -> machine GitHub et formats cargo-packager
SYSTEMES = {
    "windows": {"os": "windows-latest", "formats": "nsis"},
    # Apple Silicon ; « app » sert aux mises à jour. GitHub manque parfois de ces machines
    # (« job was not acquired ») : décocher macOS pour publier sans lui.
    "macos": {"os": "macos-latest", "formats": "dmg,app"},
    # glibc ancienne = compatible avec plus de distributions
    "linux": {"os": "ubuntu-22.04", "formats": "deb,appimage"},
}

fichier = pathlib.Path(sys.argv[1])
choix = json.loads(fichier.read_text(encoding="utf-8")) if fichier.is_file() else {}
inconnus = set(choix) - set(SYSTEMES)
if inconnus:
    sys.exit(f"système inconnu dans {fichier.name} : {', '.join(sorted(inconnus))}")
# Sans fichier : Windows et Linux.
matrice = [m for nom, m in SYSTEMES.items() if choix.get(nom, nom != "macos")]
if not matrice:
    sys.exit(f"aucun système coché dans {fichier.name}")
print(f"matrice={json.dumps(matrice)}")
print("systèmes : " + ", ".join(m["os"] for m in matrice), file=sys.stderr)
