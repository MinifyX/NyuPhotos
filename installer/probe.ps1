# SPDX-License-Identifier: GPL-3.0-or-later
# Prüft das Setup auf echtem Windows: installieren, starten, Bild machen, drüber installieren, entfernen.
param([string]$Setup, [string]$Bild)
$ErrorActionPreference = 'Stop'
$name = 'NyuPhotos'
$folder = "$env:LOCALAPPDATA\Programs\$name"
$program = "$folder\$name.exe"
$key = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$name"
$link = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\$name.lnk"
function Check($good, $what) { if (-not $good) { throw "Falsch: $what" }; "Gut: $what" }

$run = Start-Process $Setup '/S' -Wait -PassThru
Check ($run.ExitCode -eq 0) 'Setup endet ohne Fehler'
Check ((Test-Path $program) -and (Test-Path $link) -and (Test-Path $key)) 'Programm, Startmenü und Eintrag sind da'

$app = Start-Process $program -PassThru
foreach ($i in 1..30) { Start-Sleep 1; $app.Refresh(); if ($app.HasExited -or $app.MainWindowHandle -ne 0) { break } }
Check (-not $app.HasExited) "Programm läuft (Ende: $(if ($app.HasExited) { '0x{0:X8}' -f $app.ExitCode }))"
Check ($app.MainWindowHandle -ne 0) "Fenster ist offen: $($app.MainWindowTitle)"
Start-Sleep 5
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
$area = [Windows.Forms.Screen]::PrimaryScreen.Bounds
$picture = [Drawing.Bitmap]::new($area.Width, $area.Height)
[Drawing.Graphics]::FromImage($picture).CopyFromScreen(0, 0, 0, 0, $picture.Size)
$picture.Save($Bild)

# Läuft es noch, darf ein Setup ohne Fragen nichts anfassen.
$run = Start-Process $Setup '/S' -Wait -PassThru
Check ($run.ExitCode -ne 0) 'Setup lässt ein laufendes Programm in Ruhe'
$null = $app.CloseMainWindow()
Check ($app.WaitForExit(10000)) 'Programm schließt sich'
$run = Start-Process $Setup '/S' -Wait -PassThru
Check ($run.ExitCode -eq 0) 'Erneutes Installieren geht'

$own = "$folder\eigenes.txt"
Set-Content $own 'bleibt'
# `_?=` lässt das Entfernen warten, statt sich in einen anderen Ordner zu kopieren.
Start-Process "$folder\Entfernen.exe" "/S _?=$folder" -Wait
Check (-not (Test-Path $program) -and -not (Test-Path $link) -and -not (Test-Path $key)) 'Programm, Startmenü und Eintrag sind weg'
Check (Test-Path $own) 'Fremde Datei im Ordner bleibt'
