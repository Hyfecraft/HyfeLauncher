; Instalador de HyfeLauncher: por usuario, sin permisos de administrador.
; makensis /DVERSION=0.2.0 /DEXE=ruta\HyfeLauncher.exe /DSALIDA=ruta\setup.exe instalador.nsi
Unicode true
ManifestDPIAware true
!include MUI2.nsh
!include WinVer.nsh
!include x64.nsh
Name "HyfeLauncher"
OutFile "${SALIDA}"
InstallDir "$LOCALAPPDATA\Programs\HyfeLauncher"
RequestExecutionLevel user
SetCompressor /SOLID lzma
!define CLAVE "Software\Microsoft\Windows\CurrentVersion\Uninstall\HyfeLauncher"
!define MUI_ICON "recursos\icon.ico"
!define MUI_UNICON "recursos\icon.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\HyfeLauncher.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Abrir HyfeLauncher"
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Spanish"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "HyfeLauncher"
VIAddVersionKey "FileDescription" "Instalador de HyfeLauncher"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "HyfeCraft"

Function .onInit
  ${IfNot} ${AtLeastWin10}
  ${OrIfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONINFORMATION "Este launcher necesita Windows 10 u 11 de 64 bits." /SD IDOK
    Abort
  ${EndIf}
FunctionEnd

; El launcher puede estar guardado junto al reloj: se le pide que se cierre (el juego sigue abierto)
!macro CERRAR
  FindWindow $0 "HyfeLauncher.Bandeja"
  ${If} $0 <> 0
    SendMessage $0 0x8003 0 0 /TIMEOUT=2000
    Sleep 2500
  ${EndIf}
!macroend

Section
  !insertmacro CERRAR
  SetOutPath "$INSTDIR"
  ClearErrors
  File "/oname=HyfeLauncher.exe" "${EXE}"
  File "/oname=HyfeLauncher.ico" "recursos\icon.ico"
  File "recursos\LICENCIAS.txt"
  IfErrors 0 +3
    MessageBox MB_OK|MB_ICONEXCLAMATION "Cierra HyfeLauncher y vuelve a intentarlo." /SD IDOK
    Abort
  WriteUninstaller "$INSTDIR\desinstalar.exe"
  ; Quita la version que se llamaba HyfeCraft (la sesion y el juego no estan ahi)
  Delete "$LOCALAPPDATA\Programs\HyfeCraft\HyfeCraft.exe"
  Delete "$LOCALAPPDATA\Programs\HyfeCraft\desinstalar.exe"
  Delete "$LOCALAPPDATA\Programs\HyfeCraft\HyfeLauncher.ico"
  RMDir "$LOCALAPPDATA\Programs\HyfeCraft"
  Delete "$SMPROGRAMS\HyfeCraft.lnk"
  Delete "$DESKTOP\HyfeCraft.lnk"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\HyfeCraft"
  CreateShortcut "$SMPROGRAMS\HyfeLauncher.lnk" "$INSTDIR\HyfeLauncher.exe" "" "$INSTDIR\HyfeLauncher.ico" 0
  CreateShortcut "$DESKTOP\HyfeLauncher.lnk" "$INSTDIR\HyfeLauncher.exe" "" "$INSTDIR\HyfeLauncher.ico" 0
  WriteRegStr HKCU "${CLAVE}" "DisplayName" "HyfeLauncher"
  WriteRegStr HKCU "${CLAVE}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${CLAVE}" "Publisher" "HyfeCraft"
  WriteRegStr HKCU "${CLAVE}" "DisplayIcon" "$INSTDIR\HyfeLauncher.exe"
  WriteRegStr HKCU "${CLAVE}" "UninstallString" '"$INSTDIR\desinstalar.exe"'
  WriteRegDWORD HKCU "${CLAVE}" "NoModify" 1
  WriteRegDWORD HKCU "${CLAVE}" "NoRepair" 1
SectionEnd

; Solo borra el launcher: el juego y sus ajustes se quedan.
Section "Uninstall"
  !insertmacro CERRAR
  Delete "$INSTDIR\HyfeLauncher.exe"
  Delete "$INSTDIR\desinstalar.exe"
  Delete "$INSTDIR\HyfeLauncher.ico"
  Delete "$INSTDIR\LICENCIAS.txt"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\HyfeLauncher.lnk"
  Delete "$DESKTOP\HyfeLauncher.lnk"
  DeleteRegKey HKCU "${CLAVE}"
SectionEnd
