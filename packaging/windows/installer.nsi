; Per-user installer for DrawerDeck (no administrator rights).
; Built by scripts/build-desktop.sh inside a Debian 12 container with the nsis package:
;   makensis -DVERSION=0.2.1 -DSTAGE_EXE=/out/DrawerDeck.exe -DOUT_FILE=/out/DrawerDeck-Setup.exe \
;            -DICON_FILE=/pkg/brand/open-deck.ico installer.nsi
; Silent install with defaults: DrawerDeck-Setup.exe /S
; The user's data directory (%LOCALAPPDATA%\deck) is never removed by the uninstaller.

Unicode true

!ifndef VERSION
  !define VERSION "0.2.1"
!endif
!ifndef STAGE_EXE
  !error "STAGE_EXE must name the built DrawerDeck.exe"
!endif
!ifndef OUT_FILE
  !error "OUT_FILE must name the installer output path"
!endif
!ifndef ICON_FILE
  !error "ICON_FILE must name open-deck.ico"
!endif

!define APP_NAME "DrawerDeck"
!define APP_EXE "DrawerDeck.exe"
; The uninstall key, the install folder and the sign-in value keep the names of
; the first releases, so that an update replaces the same entries.
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\DeckHost"
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define RUN_VALUE "Deck Host"
!define START_MENU_DIR "$SMPROGRAMS\DrawerDeck"
; What earlier versions left behind. Each file and folder is removed by its exact
; name; a folder is removed only when it is empty.
!define OLD_PROGRAM_EXE "DeckHost.exe"
!define OLD_START_MENU_DIR "$SMPROGRAMS\Open Deck"
!define OLD_START_MENU_LNK "Open Deck.lnk"
!define LEGACY_START_MENU_DIR "$SMPROGRAMS\Deck Host"
!define LEGACY_OPEN_DECK_HOST_DIR "$SMPROGRAMS\Open Deck Host"

!include "MUI2.nsh"

Name "${APP_NAME}"
OutFile "${OUT_FILE}"
InstallDir "$LOCALAPPDATA\Programs\Deck Host"
RequestExecutionLevel user
SetCompressor /SOLID lzma

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "DrawerDeck"
VIAddVersionKey "FileDescription" "DrawerDeck installer"
VIAddVersionKey "FileVersion" "${VERSION}.0"

!define MUI_ICON "${ICON_FILE}"
!define MUI_UNICON "${ICON_FILE}"
!define MUI_ABORTWARNING

!define MUI_WELCOMEPAGE_TITLE "Install DrawerDeck"
!define MUI_WELCOMEPAGE_TEXT "This installs DrawerDeck for your Windows account only. Administrator rights are not needed.$\r$\n$\r$\nClick Next to continue."
!define MUI_FINISHPAGE_TITLE "DrawerDeck is installed"
!define MUI_FINISHPAGE_TEXT "DrawerDeck is in your Start Menu. Your pairing data and settings stay in your user profile, in the deck folder, when you uninstall."
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "Run DrawerDeck"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"


Function un.onInit
    SetShellVarContext current
FunctionEnd

Section "DrawerDeck" SecMain
    SectionIn RO
    SetOutPath "$INSTDIR"
    SetOverwrite on
    File "/oname=${APP_EXE}" "${STAGE_EXE}"
    File "/oname=LICENSE-MIT.txt" "/licences/LICENSE-MIT"
    File "/oname=LICENSE-APACHE.txt" "/licences/LICENSE-APACHE"
    File "/oname=THIRD_PARTY_LICENSES.md" "/licences/THIRD_PARTY_LICENSES.md"
    WriteUninstaller "$INSTDIR\Uninstall.exe"

    ; Earlier versions ran as DeckHost.exe and had their own Start Menu folders. Those are removed.
    Delete "$INSTDIR\${OLD_PROGRAM_EXE}"
    Delete "${OLD_START_MENU_DIR}\${OLD_START_MENU_LNK}"
    RMDir "${OLD_START_MENU_DIR}"
    Delete "${LEGACY_START_MENU_DIR}\Deck Host.lnk"
    RMDir "${LEGACY_START_MENU_DIR}"
    Delete "${LEGACY_OPEN_DECK_HOST_DIR}\Open Deck Host.lnk"
    RMDir "${LEGACY_OPEN_DECK_HOST_DIR}"

    CreateDirectory "${START_MENU_DIR}"
    CreateShortCut "${START_MENU_DIR}\DrawerDeck.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_EXE}" 0

    ; Start-at-login is decided on every install: reinstalling without the box clears it.
    DeleteRegValue HKCU "${RUN_KEY}" "${RUN_VALUE}"

    WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${APP_NAME}"
    WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "DrawerDeck"
    WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\${APP_EXE}"
    WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
    WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
SectionEnd

Section /o "Start DrawerDeck when I sign in" SecStartAtLogin
    WriteRegStr HKCU "${RUN_KEY}" "${RUN_VALUE}" '"$INSTDIR\${APP_EXE}" --minimized'
SectionEnd

Var StartAtLoginWas
!ifndef SF_SELECTED
  !define SF_SELECTED 1
!endif

Function .onInit
    SetShellVarContext current
    ; The sign-in box is ticked when the person had it on before, so an update keeps the choice.
    ReadRegStr $StartAtLoginWas HKCU "${RUN_KEY}" "${RUN_VALUE}"
    StrCmp $StartAtLoginWas "" +3 0
    SectionGetFlags ${SecStartAtLogin} $0
    IntOp $0 $0 | ${SF_SELECTED}
    SectionSetFlags ${SecStartAtLogin} $0
FunctionEnd

LangString DESC_SecMain ${LANG_ENGLISH} "The DrawerDeck program, a Start Menu shortcut and an uninstaller."
LangString DESC_SecStartAtLogin ${LANG_ENGLISH} "Starts DrawerDeck in the background when you sign in to Windows. Ticked when it was on before this install."

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
    !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} $(DESC_SecMain)
    !insertmacro MUI_DESCRIPTION_TEXT ${SecStartAtLogin} $(DESC_SecStartAtLogin)
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Section "Uninstall"
    SetShellVarContext current

    Delete "$INSTDIR\${APP_EXE}"
    Delete "$INSTDIR\${OLD_PROGRAM_EXE}"
    Delete "$INSTDIR\LICENSE-MIT.txt"
    Delete "$INSTDIR\LICENSE-APACHE.txt"
    Delete "$INSTDIR\THIRD_PARTY_LICENSES.md"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"

    Delete "${START_MENU_DIR}\DrawerDeck.lnk"
    RMDir "${START_MENU_DIR}"
    Delete "${OLD_START_MENU_DIR}\${OLD_START_MENU_LNK}"
    RMDir "${OLD_START_MENU_DIR}"
    Delete "${LEGACY_START_MENU_DIR}\Deck Host.lnk"
    RMDir "${LEGACY_START_MENU_DIR}"
    Delete "${LEGACY_OPEN_DECK_HOST_DIR}\Open Deck Host.lnk"
    RMDir "${LEGACY_OPEN_DECK_HOST_DIR}"

    DeleteRegValue HKCU "${RUN_KEY}" "${RUN_VALUE}"
    DeleteRegKey HKCU "${UNINST_KEY}"

    ; %LOCALAPPDATA%\deck (identity, devices, config, cache) is kept on purpose.
SectionEnd
