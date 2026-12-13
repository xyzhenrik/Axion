# Runs once inside the guest at the first logon (from the unattend drive).
# Prepares the machine as a quiet, always-on test box and installs the host agent.
param([string]$Root)
$ErrorActionPreference = 'Continue'
New-Item -ItemType Directory -Force C:\axion-agent, C:\axion-test | Out-Null
Start-Transcript -Path C:\axion-agent\setup.log -Force | Out-Null

Copy-Item "$($Root)agent.ps1" C:\axion-agent\agent.ps1 -Force
Copy-Item "$($Root)token.txt" C:\axion-agent\token.txt -Force

# Never lock, sleep or blank the screen.
powercfg /change monitor-timeout-ac 0
powercfg /change monitor-timeout-dc 0
powercfg /change standby-timeout-ac 0
powercfg /change standby-timeout-dc 0
powercfg /hibernate off
New-Item -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Personalization' -Force | Out-Null
Set-ItemProperty 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Personalization' NoLockScreen 1 -Type DWord
New-Item -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\System' -Force | Out-Null
Set-ItemProperty 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\System' DisableLockWorkstation 1 -Type DWord
New-Item -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System' -Force | Out-Null
Set-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System' InactivityTimeoutSecs 0 -Type DWord
Set-ItemProperty 'HKCU:\Control Panel\Desktop' ScreenSaveActive 0

# No Windows Update (the guest is offline anyway; keep it from nagging or rebooting).
New-Item -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU' -Force | Out-Null
Set-ItemProperty 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU' NoAutoUpdate 1 -Type DWord
foreach ($s in 'wuauserv', 'UsoSvc') {
    Stop-Service $s -Force -ErrorAction SilentlyContinue
    Set-Service $s -StartupType Disabled -ErrorAction SilentlyContinue
}

# Defender stays on, but the test directory is excluded.
Add-MpPreference -ExclusionPath 'C:\axion-test' -ErrorAction SilentlyContinue

# Host agent: reachable only through the QEMU hostfwd (127.0.0.1:AGENT_PORT on the host).
New-NetFirewallRule -DisplayName 'AxionAgent' -Direction Inbound -Protocol TCP -LocalPort 8765 -Action Allow -Profile Any -ErrorAction SilentlyContinue | Out-Null
$user = $env:USERNAME
$action = New-ScheduledTaskAction -Execute 'powershell.exe' -Argument '-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File C:\axion-agent\agent.ps1'
$trigger = New-ScheduledTaskTrigger -AtLogOn -User $user
$principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Highest
$settings = New-ScheduledTaskSettingsSet -ExecutionTimeLimit (New-TimeSpan -Seconds 0) -RestartCount 99 -RestartInterval (New-TimeSpan -Minutes 1) -StartWhenAvailable -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries
Register-ScheduledTask -TaskName 'AxionAgent' -Action $action -Trigger $trigger -Principal $principal -Settings $settings -Force | Out-Null
Start-ScheduledTask -TaskName 'AxionAgent'
Stop-Transcript | Out-Null
