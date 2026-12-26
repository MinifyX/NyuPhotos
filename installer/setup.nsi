; SPDX-License-Identifier: GPL-3.0-or-later
; Setup für einen Benutzer, ohne Administratorrechte. `/S` installiert ohne Fragen, `/D=C:\Ordner` (zuletzt) wählt den Ordner.
Unicode true
!ifndef FASSUNG
  !error "Es fehlt -DFASSUNG=1.2.3"
!endif
!define NAME "NyuPhotos"
!define DATEI "NyuPhotos.exe"
!define SCHLUESSEL "Software\Microsoft\Windows\CurrentVersion\Uninstall\${NAME}"
!include MUI2.nsh
!include LogicLib.nsh
!include WinVer.nsh
!include x64.nsh

Name "${NAME}"
; makensis arbeitet im Ordner dieser Datei.
!system 'mkdir "../ausgabe"'
OutFile "../ausgabe/${NAME}-Setup.exe"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\${NAME}"
InstallDirRegKey HKCU "${SCHLUESSEL}" "InstallLocation"
SetCompressor /SOLID lzma
ManifestDPIAware true
VIProductVersion "${FASSUNG}.0"
VIAddVersionKey /LANG=0 "ProductName" "${NAME}"
VIAddVersionKey /LANG=0 "FileDescription" "Setup von ${NAME}"
VIAddVersionKey /LANG=0 "FileVersion" "${FASSUNG}"
VIAddVersionKey /LANG=0 "ProductVersion" "${FASSUNG}"
VIAddVersionKey /LANG=0 "LegalCopyright" "GPL-3.0-or-later"

!define MUI_FINISHPAGE_RUN "$INSTDIR\${DATEI}"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "German"
LangString ALT ${LANG_ENGLISH} "${NAME} needs 64-bit Windows 10 or 11."
LangString ALT ${LANG_GERMAN} "${NAME} braucht Windows 10 oder 11 mit 64 Bit."
LangString OFFEN ${LANG_ENGLISH} "${NAME} is still running. Please close it, then try again."
LangString OFFEN ${LANG_GERMAN} "${NAME} läuft noch. Bitte schließen und noch einmal versuchen."

; Eine laufende Datei lässt sich nicht zum Schreiben öffnen. Beendet wird nichts, sonst ginge Ungespeichertes verloren.
!macro WARTEN WOHER
Function ${WOHER}Warten
  nochmal:
  ${IfNot} ${FileExists} "$INSTDIR\${DATEI}"
    Return
  ${EndIf}
  ClearErrors
  FileOpen $0 "$INSTDIR\${DATEI}" a
  ${If} ${Errors}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(OFFEN)" /SD IDCANCEL IDRETRY nochmal
    SetErrorLevel 2
    Abort
  ${EndIf}
  FileClose $0
FunctionEnd
!macroend
!insertmacro WARTEN ""
!insertmacro WARTEN "un."

Function .onInit
  ${IfNot} ${AtLeastWin10}
  ${OrIfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "$(ALT)" /SD IDOK
    SetErrorLevel 3
    Abort
  ${EndIf}
FunctionEnd

Section
  Call Warten
  SetOutPath "$INSTDIR"
  File "/oname=${DATEI}" "..\target\x86_64-pc-windows-msvc\release\fotos.exe"
  File "/oname=Lizenz.txt" "..\LICENSE"
  File "OFL-*.txt"
  ; Lizenztexte von fremdem Quelltext, den die App enthält
  File /nonfatal "MIT-*.txt"
  WriteUninstaller "$INSTDIR\Entfernen.exe"
  CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\${DATEI}"
  WriteRegStr HKCU "${SCHLUESSEL}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${SCHLUESSEL}" "DisplayVersion" "${FASSUNG}"
  WriteRegStr HKCU "${SCHLUESSEL}" "DisplayIcon" "$INSTDIR\${DATEI}"
  WriteRegStr HKCU "${SCHLUESSEL}" "Publisher" "MinifyX"
  WriteRegStr HKCU "${SCHLUESSEL}" "URLInfoAbout" "https://github.com/MinifyX/${NAME}"
  WriteRegStr HKCU "${SCHLUESSEL}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${SCHLUESSEL}" "UninstallString" '"$INSTDIR\Entfernen.exe"'
  WriteRegStr HKCU "${SCHLUESSEL}" "QuietUninstallString" '"$INSTDIR\Entfernen.exe" /S'
  WriteRegDWORD HKCU "${SCHLUESSEL}" "NoModify" 1
  WriteRegDWORD HKCU "${SCHLUESSEL}" "NoRepair" 1
  SectionGetSize 0 $0
  WriteRegDWORD HKCU "${SCHLUESSEL}" "EstimatedSize" $0
SectionEnd

; Entfernt nur, was das Setup angelegt hat, nie den ganzen Ordner: Er kann selbst gewählt sein und anderes enthalten.
Section "Uninstall"
  Call un.Warten
  Delete "$INSTDIR\${DATEI}"
  Delete "$INSTDIR\Lizenz.txt"
  Delete "$INSTDIR\OFL-*.txt"
  Delete "$INSTDIR\MIT-*.txt"
  Delete "$INSTDIR\Entfernen.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${NAME}.lnk"
  DeleteRegKey HKCU "${SCHLUESSEL}"
SectionEnd
