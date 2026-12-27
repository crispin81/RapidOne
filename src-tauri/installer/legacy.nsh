; setup.exe's processor check, and RapidOne Legacy (tauri.release.windows.conf.json, installerHooks).
;
; The first page asks the processor whether it can run the standard RapidOne (cpucheck.rs). Only a clear "no"
; installs RapidOne Legacy, the same app with an ONNX Runtime that runs without AVX2; anything else, a check
; that failed included, installs the standard one exactly as before (Chris, 23 Dec: nobody gets Legacy who
; doesn't need it).
;
; Legacy keeps the file name RapidOne.exe, so everything Tauri's installer does by that name (running-app
; check, updates, uninstall) still works; its shortcuts and its line in Windows' app list say RapidOne Legacy.

!define LEGACY_NAME "RapidOne Legacy"
!define STANDARD_NAME "RapidOne" ; PRODUCTNAME isn't set yet where this file is read
!define LEGACY_FILES "${__FILEDIR__}\..\windows-legacy"
!if ! /FileExists "${LEGACY_FILES}\cpucheck.dll"
  !error "windows-legacy\cpucheck.dll is missing: run scripts/build-cpucheck.sh"
!endif
!if ! /FileExists "${LEGACY_FILES}\RapidOne-Legacy.exe"
  !error "windows-legacy\RapidOne-Legacy.exe is missing: run scripts/build-legacy.sh"
!endif

Var CpuVerdict ; "" not asked yet, 0 unknown, 1 standard, 2 legacy
Var CpuName
Var CpuFont
Var InstalledName ; which one the last page says it installed
!define MUI_FINISHPAGE_TITLE "$InstalledName is installed"
!define MUI_FINISHPAGE_TEXT "$InstalledName has been installed on your computer.$\r$\n$\r$\nClick Finish to close Setup."
!define MUI_FINISHPAGE_RUN_TEXT "Run $InstalledName"

Function CheckProcessor
  ${If} $CpuVerdict != ""
    Return
  ${EndIf}
  Push $0
  Push $1
  InitPluginsDir
  File "/oname=$PLUGINSDIR\cpucheck.dll" "${LEGACY_FILES}\cpucheck.dll"
  System::Call '$PLUGINSDIR\cpucheck.dll::CpuCheck(w .r1, i ${NSIS_MAX_STRLEN}) i .r0'
  ${If} $0 == 1
  ${OrIf} $0 == 2
    StrCpy $CpuVerdict $0
    StrCpy $CpuName $1
  ${Else}
    StrCpy $CpuVerdict 0
    StrCpy $CpuName ""
  ${EndIf}
  StrCpy $InstalledName "${STANDARD_NAME}"
  ${If} $CpuVerdict == 2
    StrCpy $InstalledName "${LEGACY_NAME}"
  ${EndIf}
  Pop $1
  Pop $0
FunctionEnd

Page custom ProcessorPage

Function ProcessorPage
  ${GetOptions} $CMDLINE "/P" $0
  ${IfNot} ${Errors}
    Abort ; passive install: no pages (the check still runs, below)
  ${EndIf}
  Call CheckProcessor
  !insertmacro MUI_HEADER_TEXT "Processor check" "Finding the right version of RapidOne for this PC"
  nsDialogs::Create 1018
  Pop $0
  ${If} $0 == error
    Abort
  ${EndIf}
  CreateFont $CpuFont "$(^Font)" "11" "700"

  ${If} $CpuName == ""
    StrCpy $1 "Processor: name not available"
  ${Else}
    StrCpy $1 "Processor: $CpuName"
  ${EndIf}
  ${NSD_CreateLabel} 0 4u 100% 20u "$1"
  Pop $0

  ${If} $CpuVerdict == 2
    StrCpy $1 "RapidOne Legacy will be installed"
    StrCpy $2 "This processor doesn't have the features (AVX2) that the standard version of RapidOne needs, so it couldn't open on this PC.$\r$\n$\r$\nRapidOne Legacy is the same app, made for older processors. The AI tools may be slower."
  ${ElseIf} $CpuVerdict == 1
    StrCpy $1 "RapidOne will be installed"
    StrCpy $2 "This processor has everything RapidOne needs."
  ${Else}
    StrCpy $1 "RapidOne will be installed"
    StrCpy $2 "The processor couldn't be checked, so the standard version will be installed. It needs a processor with AVX2 (most PCs from about 2013 on)."
  ${EndIf}
  ${NSD_CreateLabel} 0 30u 100% 14u "$1"
  Pop $0
  SendMessage $0 ${WM_SETFONT} $CpuFont 1
  ${NSD_CreateLabel} 0 50u 100% 70u "$2"
  Pop $0
  nsDialogs::Show
FunctionEnd

; The shortcut Tauri's installer just made ("RapidOne"), under Legacy's name.
!macro LegacyShortcut FOLDER
  ${If} ${FileExists} "${FOLDER}\${STANDARD_NAME}.lnk"
    Delete "${FOLDER}\${LEGACY_NAME}.lnk"
    Rename "${FOLDER}\${STANDARD_NAME}.lnk" "${FOLDER}\${LEGACY_NAME}.lnk"
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  Call CheckProcessor ; silent and passive installs haven't shown the page
  ${If} $CpuVerdict == 2
    DetailPrint "Processor check: no AVX2, installing ${LEGACY_NAME} ($CpuName)"
    SetOutPath $INSTDIR
    File "/oname=${MAINBINARYNAME}.exe" "${LEGACY_FILES}\RapidOne-Legacy.exe"
    WriteRegStr SHCTX "${UNINSTKEY}" "DisplayName" "${LEGACY_NAME}"
    !insertmacro LegacyShortcut "$SMPROGRAMS"
    !insertmacro LegacyShortcut "$DESKTOP"
  ${Else}
    DetailPrint "Processor check: standard ${PRODUCTNAME} installed ($CpuName)"
    ; Legacy was here before (a newer processor since): its shortcuts go.
    Delete "$SMPROGRAMS\${LEGACY_NAME}.lnk"
    Delete "$DESKTOP\${LEGACY_NAME}.lnk"
  ${EndIf}
!macroend

; The last page makes the desktop shortcut after the hook above has run.
Function .onGUIEnd
  ${If} $CpuVerdict == 2
    !insertmacro LegacyShortcut "$DESKTOP"
  ${EndIf}
FunctionEnd

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    Delete "$SMPROGRAMS\${LEGACY_NAME}.lnk"
    Delete "$DESKTOP\${LEGACY_NAME}.lnk"
  ${EndIf}
!macroend
