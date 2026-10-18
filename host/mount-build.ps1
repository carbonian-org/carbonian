# Attach H:\wsl\build.vhdx to WSL and mount it at /srv/build (Debian).
# Runs elevated at logon via the "WSL build disk" scheduled task.
$log = 'H:\wsl\mount-build.log'
$vhd = 'H:\wsl\build.vhdx'
"$(Get-Date -Format s) start" | Out-File $log -Append
$out = wsl.exe --mount --vhd $vhd --bare 2>&1 | Out-String
"wsl --mount: $($out.Trim() -replace "`0", '')" | Out-File $log -Append
$m = wsl.exe -d Debian -u root -- sh -c 'mount /srv/build 2>&1; findmnt -n /srv/build' 2>&1 | Out-String
"mount: $($m.Trim())" | Out-File $log -Append
