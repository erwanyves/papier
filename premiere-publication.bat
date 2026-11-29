@echo off
rem A lancer UNE SEULE FOIS : cree le depot GitHub erwanyves/papier, y envoie le code
rem et enregistre la cle de signature dans les secrets du depot.
setlocal
cd /d "%~dp0"
set REPO=erwanyves/papier
set CLE=%USERPROFILE%\.papier-cles\papier.key

where git >nul 2>&1 || (echo Git est introuvable : winget install Git.Git & goto echec)
where gh >nul 2>&1 || (echo GitHub CLI est introuvable : winget install GitHub.cli & goto echec)
if not exist "%CLE%" (echo Cle privee introuvable : %CLE% & goto echec)
gh auth status >nul 2>&1 || gh auth login || goto echec

rem Workflows deposes hors de .github par Claude : on les range.
if exist workflows-a-deplacer\release.yml (
  if not exist .github\workflows mkdir .github\workflows
  move /y workflows-a-deplacer\*.yml .github\workflows\ >nul
  rmdir workflows-a-deplacer
)

rem Identite Git : celle du compte GitHub si aucune n'est configuree.
git config --global user.name >nul 2>&1 && goto identite_ok
for /f "delims=" %%i in ('gh api user --jq .id') do set GHID=%%i
for /f "delims=" %%n in ('gh api user --jq .login') do set GHLOGIN=%%n
git config --global user.name "%GHLOGIN%"
git config --global user.email "%GHID%+%GHLOGIN%@users.noreply.github.com"
:identite_ok

if not exist .git git init -b main || goto echec
git add -A || goto echec
git commit -m "Papier : premiere version publique" || goto echec
gh repo create %REPO% --public --source . --remote origin --push --description "Classement local de documents numerises (Windows, macOS, Linux)" || goto echec

echo.
echo Envoi de la cle de signature dans les secrets du depot...
gh secret set CARGO_PACKAGER_SIGN_PRIVATE_KEY --repo %REPO% < "%CLE%" || goto echec
echo.
echo Tapez maintenant le MOT DE PASSE de la cle, puis Entree :
gh secret set CARGO_PACKAGER_SIGN_PRIVATE_KEY_PASSWORD --repo %REPO% || goto echec

echo.
echo *** Depot pret : https://github.com/%REPO% ***
echo Premiere version : publier.bat 0.1.0
goto fin
:echec
echo.
echo *** ECHEC : lisez le message ci-dessus. ***
:fin
pause
