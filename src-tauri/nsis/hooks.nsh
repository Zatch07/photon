; Photon NSIS Post-Install Hook (Windows)
; - Checks if any previous standalone Sunshine is installed (Program Files + Registry).
; - Prompts the user with the exact choice to install the forked (patched) Sunshine
;   for per-app audio muting (WASAPI Process Loopback), uninstalling any older copy first.
; - Always checks Moonlight and ViGEmBus (Host virtual gamepad driver) for missing installs.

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

  ; Ask about forked (patched) Sunshine for Windows per-app audio muting.
  StrCmp $NeedSunshine "0" 0 photon_ask_fork_missing
  MessageBox MB_YESNO|MB_ICONQUESTION \
    "A previous version of Sunshine is already installed on this PC.$\r$\n$\r$\nIf you want specific app mute toggle to work in Photon, click Yes — the older Sunshine will be uninstalled and the forked version of Sunshine will be installed.$\r$\n$\r$\nIf you click No, Photon will continue the setup process normally." \
    IDYES photon_do_fork_install IDNO photon_check_other_deps

  photon_ask_fork_missing:
  MessageBox MB_YESNO|MB_ICONQUESTION \
    "If you want specific app mute toggle to work in Photon, click Yes to install the forked version of Sunshine.$\r$\n$\r$\nIf you click No, Photon will continue the setup process normally." \
    IDYES photon_do_fork_install IDNO photon_check_other_deps

  photon_do_fork_install:
  StrCpy $NeedSunshine "0"
  FileOpen $R0 "$TEMP\photon-install-forked-sunshine.ps1" w
  FileWrite $R0 '$$ErrorActionPreference = "Continue"$\r$\n'
  FileWrite $R0 'Write-Host "Stopping any running Sunshine service..." -ForegroundColor Cyan$\r$\n'
  FileWrite $R0 'Stop-Service SunshineService -Force -ErrorAction SilentlyContinue$\r$\n'
  FileWrite $R0 'sc.exe stop SunshineService | Out-Null$\r$\n'
  FileWrite $R0 'taskkill /F /IM sunshine.exe 2>$$null | Out-Null$\r$\n'
  FileWrite $R0 '$$roots = @("HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*", "HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*", "HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*")$\r$\n'
  FileWrite $R0 '$$found = Get-ItemProperty $$roots -ErrorAction SilentlyContinue | Where-Object { $$_.DisplayName -match "^Sunshine" }$\r$\n'
  FileWrite $R0 'foreach ($$app in $$found) {$\r$\n'
  FileWrite $R0 '  Write-Host ("Uninstalling existing " + $$app.DisplayName + "...") -ForegroundColor Yellow$\r$\n'
  FileWrite $R0 '  $$u = $$app.UninstallString$\r$\n'
  FileWrite $R0 '  if ($$u -match "\{[0-9A-Fa-f-]+\}") {$\r$\n'
  FileWrite $R0 '    Start-Process msiexec.exe -ArgumentList ("/x " + $$matches[0] + " /qn /norestart") -Wait$\r$\n'
  FileWrite $R0 '  } elseif ($$u) {$\r$\n'
  FileWrite $R0 '    $$exe = $$u.Trim([char]34)$\r$\n'
  FileWrite $R0 '    if ($$exe -match "unins.*\.exe") {$\r$\n'
  FileWrite $R0 '      Start-Process $$exe -ArgumentList "/VERYSILENT /NORESTART" -Wait$\r$\n'
  FileWrite $R0 '    } else {$\r$\n'
  FileWrite $R0 '      Start-Process cmd.exe -ArgumentList ("/c " + $$u) -Wait$\r$\n'
  FileWrite $R0 '    }$\r$\n'
  FileWrite $R0 '  }$\r$\n'
  FileWrite $R0 '}$\r$\n'
  FileWrite $R0 '$$url = "https://github.com/Zatch07/patched-Sunshine-for-windows/releases/download/photon-win-latest/Sunshine-Windows-installer.exe"$\r$\n'
  FileWrite $R0 '$$out = Join-Path $$env:TEMP "Sunshine-Windows-installer.exe"$\r$\n'
  FileWrite $R0 'Write-Host "Downloading forked Sunshine (WASAPI Process Loopback)..." -ForegroundColor Cyan$\r$\n'
  FileWrite $R0 'try {$\r$\n'
  FileWrite $R0 '  Invoke-WebRequest -Uri $$url -OutFile $$out -UseBasicParsing$\r$\n'
  FileWrite $R0 '  Write-Host "Launching forked Sunshine installer..." -ForegroundColor Green$\r$\n'
  FileWrite $R0 '  Start-Process $$out -Wait$\r$\n'
  FileWrite $R0 '} catch {$\r$\n'
  FileWrite $R0 '  Write-Host ("Could not download forked Sunshine: " + $$_.Exception.Message) -ForegroundColor Red$\r$\n'
  FileWrite $R0 '  Pause$\r$\n'
  FileWrite $R0 '}$\r$\n'
  FileClose $R0
  ExecWait 'powershell -NoProfile -ExecutionPolicy Bypass -File "$TEMP\photon-install-forked-sunshine.ps1"'
  Delete "$TEMP\photon-install-forked-sunshine.ps1"

  photon_check_other_deps:
  StrCmp "$NeedSunshine$NeedMoonlight$NeedGamepad" "000" photon_deps_done

  MessageBox MB_YESNO|MB_ICONQUESTION \
    "Photon uses Sunshine (Host), Moonlight (Client), and ViGEmBus (Host virtual gamepad driver).$\r$\n$\r$\nOne or more missing components were detected. Install them automatically via winget now?" \
    IDNO photon_deps_done

  StrCmp $NeedSunshine "1" 0 +2
    ExecWait 'powershell -NoProfile -Command "winget install -e --id LizardByte.Sunshine --accept-source-agreements --accept-package-agreements"'

  StrCmp $NeedMoonlight "1" 0 +2
    ExecWait 'powershell -NoProfile -Command "winget install -e --id MoonlightGameStreamingProject.Moonlight --accept-source-agreements --accept-package-agreements"'

  StrCmp $NeedGamepad "1" 0 +2
    ExecWait 'powershell -NoProfile -Command "winget install -e --id ViGEm.ViGEmBus --accept-source-agreements --accept-package-agreements"'

  photon_deps_done:
!macroend
