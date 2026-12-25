; Photon NSIS Post-Install Hook
; Checks whether Sunshine, Moonlight, and ViGEmBus (Host virtual gamepad driver)
; are installed and prompts the user to install any missing component via winget.

!macro NSIS_HOOK_POSTINSTALL
  Var /GLOBAL NeedSunshine
  Var /GLOBAL NeedMoonlight
  Var /GLOBAL NeedGamepad
  StrCpy $NeedSunshine "1"
  StrCpy $NeedMoonlight "1"
  StrCpy $NeedGamepad "1"

  IfFileExists "$PROGRAMFILES64\Sunshine\sunshine.exe" 0 +2
    StrCpy $NeedSunshine "0"
  IfFileExists "$PROGRAMFILES\Sunshine\sunshine.exe" 0 +2
    StrCpy $NeedSunshine "0"

  IfFileExists "$PROGRAMFILES64\Moonlight Game Streaming\Moonlight.exe" 0 +2
    StrCpy $NeedMoonlight "0"
  IfFileExists "$PROGRAMFILES\Moonlight Game Streaming\Moonlight.exe" 0 +2
    StrCpy $NeedMoonlight "0"

  IfFileExists "$SYSDIR\drivers\ViGEmBus.sys" 0 +2
    StrCpy $NeedGamepad "0"
  IfFileExists "$PROGRAMFILES64\Nefarius Software Solutions\ViGEmBus\*.*" 0 +2
    StrCpy $NeedGamepad "0"
  IfFileExists "$PROGRAMFILES64\Nefarius Software Solutions\ViGEm Bus Driver\*.*" 0 +2
    StrCpy $NeedGamepad "0"

  StrCmp "$NeedSunshine$NeedMoonlight$NeedGamepad" "000" photon_deps_done

  MessageBox MB_YESNO|MB_ICONQUESTION \
    "Photon uses Sunshine (Host), Moonlight (Client), and ViGEmBus (Host virtual gamepad driver).$\r$\n$\r$\nOne or more were not detected. Install the missing components automatically via winget now?" \
    IDNO photon_deps_done

  StrCmp $NeedSunshine "1" 0 +2
    ExecWait 'powershell -NoProfile -Command "winget install -e --id LizardByte.Sunshine --accept-source-agreements --accept-package-agreements"'

  StrCmp $NeedMoonlight "1" 0 +2
    ExecWait 'powershell -NoProfile -Command "winget install -e --id MoonlightGameStreamingProject.Moonlight --accept-source-agreements --accept-package-agreements"'

  StrCmp $NeedGamepad "1" 0 +2
    ExecWait 'powershell -NoProfile -Command "winget install -e --id ViGEm.ViGEmBus --accept-source-agreements --accept-package-agreements"'

  photon_deps_done:
!macroend
