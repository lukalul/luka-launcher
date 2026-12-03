; Installer hooks for Tauri's NSIS installer (tauri.conf.json > bundle > windows > nsis > installerHooks).
; Plain NSIS, no extra plugins. Only one job: when the Java launcher moves a player to this launcher, the player's
; existing "luka" shortcuts (Start menu, desktop) open the new launcher, and uninstalling gives them back.
;
; The Java launcher (NextLauncher.java) runs this installer as:  <setup>.exe /S /MIGRATE
;   /MIGRATE   the move from the Java launcher: repoint the old "luka" shortcuts, and write the install folder to
;              luka-launcher-installed.txt beside the installer so the Java launcher can start the new one
;   /NOLINKS   with /MIGRATE: leave every shortcut alone (test runs on a developer's PC; add /NS as well)
; The Java launcher's installer keeps its folder in HKCU\Software\luka "InstallDir" and makes luka.lnk -> <dir>\Luka.exe.

!macro LUKA_REPOINT_LINK folder from to
  ${If} ${FileExists} "${folder}\luka.lnk"
    !insertmacro IsShortcutTarget "${folder}\luka.lnk" "${from}"
    Pop $R1
    ${If} $R1 = 1
      !insertmacro SetShortcutTarget "${folder}\luka.lnk" "${to}"
      !insertmacro SetLnkAppUserModelId "${folder}\luka.lnk"
      ; the installer's own "${PRODUCTNAME}" shortcut would be a second icon for the same program
      !insertmacro IsShortcutTarget "${folder}\${PRODUCTNAME}.lnk" "${to}"
      Pop $R1
      ${If} $R1 = 1
        Delete "${folder}\${PRODUCTNAME}.lnk"
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend

!macro LUKA_GIVE_BACK_LINK folder ours java
  !insertmacro IsShortcutTarget "${folder}\luka.lnk" "${ours}"
  Pop $R1
  ${If} $R1 = 1
    ${If} ${FileExists} "${java}"
      !insertmacro SetShortcutTarget "${folder}\luka.lnk" "${java}"
    ${Else}
      Delete "${folder}\luka.lnk"
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ClearErrors
  ${GetOptions} $CMDLINE "/MIGRATE" $R2
  ${IfNot} ${Errors}
    ClearErrors
    ${GetOptions} $CMDLINE "/NOLINKS" $R2
    ${If} ${Errors}
      ReadRegStr $R0 HKCU "Software\luka" "InstallDir"
      ${If} $R0 != ""
        !insertmacro LUKA_REPOINT_LINK "$SMPROGRAMS" "$R0\Luka.exe" "$INSTDIR\${MAINBINARYNAME}.exe"
        !insertmacro LUKA_REPOINT_LINK "$DESKTOP" "$R0\Luka.exe" "$INSTDIR\${MAINBINARYNAME}.exe"
      ${EndIf}
    ${EndIf}
    ; where the launcher went (UTF-16 with BOM: any user folder name survives)
    ClearErrors
    FileOpen $R3 "$EXEDIR\luka-launcher-installed.txt" w
    ${IfNot} ${Errors}
      FileWriteWord $R3 0xFEFF
      FileWriteUTF16LE $R3 "$INSTDIR\${MAINBINARYNAME}.exe"
      FileClose $R3
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    ReadRegStr $R0 HKCU "Software\luka" "InstallDir"
    !insertmacro LUKA_GIVE_BACK_LINK "$SMPROGRAMS" "$INSTDIR\${MAINBINARYNAME}.exe" "$R0\Luka.exe"
    !insertmacro LUKA_GIVE_BACK_LINK "$DESKTOP" "$INSTDIR\${MAINBINARYNAME}.exe" "$R0\Luka.exe"
  ${EndIf}
!macroend
