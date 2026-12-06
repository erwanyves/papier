@echo off
rem Lance Papier comme sur un PC sans Tesseract (seul un executable choisi dans les Preferences compte).
rem Fermez d abord toute fenetre Papier deja ouverte.
set PAPIER_SANS_TESSERACT=1
start "" "%~dp0target\release\papier.exe" --sans-tesseract
