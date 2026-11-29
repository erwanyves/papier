@echo off
rem Construit linstalleur Windows de Papier (dist\*.exe) et enregistre le resultat dans installeur.log
chcp 65001 > nul
cd /d "%~dp0"
echo Construction de linstalleur Papier, patientez (5 a 10 minutes la premiere fois)...
echo ===== %date% %time% ===== > installeur.log
where cargo-packager > nul 2>&1
if errorlevel 1 (
  echo Installation de cargo-packager...
  echo --- cargo install cargo-packager >> installeur.log
  cargo install cargo-packager --locked >> installeur.log 2>&1
  if errorlevel 1 goto echec
)
echo --- cargo packager >> installeur.log
cargo packager --release --formats nsis >> installeur.log 2>&1
if errorlevel 1 goto echec
echo SUCCES >> installeur.log
dir /b dist\*.exe >> installeur.log
echo.
echo *** Installeur cree dans le dossier dist ***
explorer dist
goto fin
:echec
echo ECHEC >> installeur.log
echo.
echo *** La construction a echoue. Claude lira installeur.log. ***
:fin
pause
