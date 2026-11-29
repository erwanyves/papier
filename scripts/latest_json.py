"""Génère latest.json, lu par Papier pour proposer les mises à jour.

Usage : python scripts/latest_json.py <dossier des installeurs> <owner/depot> <tag> [notes]
Chaque installeur de mise à jour doit avoir sa signature .sig à côté de lui.
"""
import json
import pathlib
import sys
from datetime import datetime, timezone

folder, repo, tag = pathlib.Path(sys.argv[1]), sys.argv[2], sys.argv[3]
notes = sys.argv[4] if len(sys.argv) > 4 else ""

# plateforme de l'updater -> (motif du fichier, format)
TARGETS = {
    "windows-x86_64": ("*-setup.exe", "nsis"),
    "macos-aarch64": ("*.app.tar.gz", "app"),
    "linux-x86_64": ("*.AppImage", "appimage"),
}

platforms = {}
for target, (pattern, fmt) in TARGETS.items():
    files = sorted(folder.glob(pattern))
    if not files:
        print(f"attention : aucun fichier {pattern} pour {target}", file=sys.stderr)
        continue
    package = files[0]
    signature = package.with_name(package.name + ".sig")
    if not signature.is_file():
        sys.exit(f"signature manquante : {signature.name}")
    platforms[target] = {
        "url": f"https://github.com/{repo}/releases/download/{tag}/{package.name}",
        "signature": signature.read_text(encoding="utf-8").strip(),
        "format": fmt,
    }

if not platforms:
    sys.exit("aucun installeur de mise à jour trouvé")

manifest = {
    "version": tag.lstrip("v"),
    "notes": notes,
    "pub_date": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
    "platforms": platforms,
}
(folder / "latest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
print(json.dumps(manifest, indent=2))
