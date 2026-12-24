; Photon NSIS Post-Install Hook
; Checks whether Sunshine and Moonlight are already installed and prompts
; the user to install any missing streaming engine automatically via winget.

!macro NSIS_HOOK_POSTINSTALL
  Var /GLOBAL NeedSunshine
  Var /GLOBAL NeedMoonlight
  StrCpy $NeedSunshine "1"
  StrCpy $NeedMoonlight "1"

  IfFileExists "$PROGRAMFILES64\Sunshine\sunshine.exe" 0 +2
    StrCpy $NeedSunshine "0"
  IfFileExists "$PROGRAMFILES\Sunshine\sunshine.exe" 0 +2
    StrCpy $NeedSunshine "0"

  IfFileExists "$PROGRAMFILES64\Moonlight Game Streaming\Moonlight.exe" 0 +2
    StrCpy $NeedMoonlight "0"
  IfFileExists "$PROGRAMFILES\Moonlight Game Streaming\Moonlight.exe" 0 +2
    StrCpy $NeedMoonlight "0"

  StrCmp "$NeedSunshine$NeedMoonlight" "00" photon_deps_done

  MessageBox MB_YESNO|MB_ICONQUESTION \
    "Photon requires Sunshine (Host) and Moonlight (Client) for game streaming.$\r$\n$\r$\nOne or both were not detected. Would you like to install them automatically via winget now?" \
    IDNO photon_deps_done

  StrCmp $NeedSunshine "1" 0 +2
    ExecWait 'powershell -NoProfile -Command "winget install -e --id LizardByte.Sunshine --accept-source-agreements --accept-package-agreements"'

  StrCmp $NeedMoonlight "1" 0 +2
    ExecWait 'powershell -NoProfile -Command "winget install -e --id MoonlightGameStreamingProject.Moonlight --accept-source-agreements --accept-package-agreements"'

  photon_deps_done:
!macroend
