# The factory's Windows scheduled tasks, as they are on the PC (25/10/2026). factory/rebuild.sh
# prints this file and compares the live tasks' actions with the here-strings below; it never
# registers anything. To register on a new PC: an elevated PowerShell, then
#   powershell -ExecutionPolicy Bypass -File host\scheduled-tasks.ps1
# and copy host\mount-build.ps1 to H:\wsl\mount-build.ps1 first.
# The sync action keeps a no-op "if (...) {}" that the live task has, so --check compares equal.

$User = "$env:USERDOMAIN\$env:USERNAME"

# 1. Attach H:\wsl\build.vhdx and mount /srv/build, at logon (+30 s), elevated (wsl --mount needs it).
$DiskArgs = @'
-NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -File H:\wsl\mount-build.ps1
'@
# 2. The factory sync, every 10 minutes (as the user, not elevated).
$SyncArgs = @'
-NoProfile -WindowStyle Hidden -Command "if (-not (Get-ScheduledTask 'WSL build disk' | Get-ScheduledTaskInfo).LastRunTime) {}; Start-ScheduledTask 'WSL build disk'; Start-Sleep -Seconds 5; wsl -d Debian -- bash -lc '/srv/build/sync.sh'"
'@
# 3. The x86 kernel follows Debian's, daily at 04:30.
$KernelArgs = @'
-NoProfile -WindowStyle Hidden -Command "Start-ScheduledTask 'WSL build disk'; Start-Sleep -Seconds 20; wsl -d Debian -- bash -lc '~/src/carbonian/factory/x86/kernel/follow.sh'"
'@

$set = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -StartWhenAvailable

$t = New-ScheduledTaskTrigger -AtLogOn -User $User; $t.Delay = 'PT30S'
Register-ScheduledTask -TaskName 'WSL build disk' -Trigger $t -Settings $set `
	-Action (New-ScheduledTaskAction -Execute 'powershell.exe' -Argument $DiskArgs.Trim()) `
	-Principal (New-ScheduledTaskPrincipal -UserId $User -LogonType Interactive -RunLevel Highest)

$t = New-ScheduledTaskTrigger -Once -At (Get-Date) -RepetitionInterval (New-TimeSpan -Minutes 10)
Register-ScheduledTask -TaskName 'Carbonian factory sync' -Trigger $t -Settings $set `
	-Action (New-ScheduledTaskAction -Execute 'powershell.exe' -Argument $SyncArgs.Trim()) `
	-Principal (New-ScheduledTaskPrincipal -UserId $User -LogonType Interactive -RunLevel Limited)

$t = New-ScheduledTaskTrigger -Daily -At '04:30'
Register-ScheduledTask -TaskName 'Carbonian kernel follow' -Trigger $t -Settings $set `
	-Action (New-ScheduledTaskAction -Execute 'powershell.exe' -Argument $KernelArgs.Trim()) `
	-Principal (New-ScheduledTaskPrincipal -UserId $User -LogonType Interactive -RunLevel Limited)
