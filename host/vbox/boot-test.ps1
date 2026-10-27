# Acceptance test of the Carbonian layer on x86, in VirtualBox (VM carbonian-boot, D:\VirtualBox VMs):
# back to the "debian-clean" snapshot (Debian 13 amd64, standard kernel, test user obtest),
# add the carbonian-x86 source, apt install --no-install-recommends carbonian-desktop, reboot; then check the login screen,
# log in as obtest and run glgears. Screenshots and a summary go to -Out.
#   powershell -File boot-test.ps1 [-Out <dir>] [-Headless]   (a window by default: it is good to watch)
param(
    [string]$Out = "$PSScriptRoot\results",
    [switch]$Headless
)
# Continue: Windows PowerShell 5 turns any stderr line of ssh (the VM still booting) into an
# exception under Stop; failures are checked by hand
$ErrorActionPreference = 'Continue'
$vb = "C:\Program Files\Oracle\VirtualBox\VBoxManage.exe"
$vm = 'carbonian-boot'
$key = "$env:USERPROFILE\.ssh\carbonian-vm"
$ssh = @('-i', $key, '-p', '2229', '-o', 'StrictHostKeyChecking=no', '-o', 'UserKnownHostsFile=NUL', '-o', 'LogLevel=ERROR', '-o', 'ConnectTimeout=5')
$repo = if ($env:CARBONIAN_ARCHIVE) { $env:CARBONIAN_ARCHIVE } else { 'https://deb.carbonian.org' }
New-Item -ItemType Directory -Force $Out | Out-Null
$t0 = Get-Date

function Step($msg) { "{0,6:N1}s  {1}" -f ((Get-Date) - $t0).TotalSeconds, $msg }
function Remote([string]$script) {
    ($script -replace "`r", '') | ssh @ssh dev@127.0.0.1 'bash -s'
}
function WaitSsh {
    for ($i = 0; $i -lt 90; $i++) {
        $r = ssh @ssh -o BatchMode=yes dev@127.0.0.1 'echo up' 2>$null
        if ($r -eq 'up') { return }
        Start-Sleep 2
    }
    throw 'no ssh'
}
function State { (& $vb showvminfo $vm --machinereadable | Select-String '^VMState=').Line }

if ((State) -notmatch 'poweroff|saved|aborted') { & $vb controlvm $vm poweroff | Out-Null; Start-Sleep 3 }
& $vb snapshot $vm restore debian-clean | Out-Null
Step 'snapshot debian-clean restored'
& $vb startvm $vm --type $(if ($Headless) { 'headless' } else { 'gui' }) | Out-Null
WaitSsh; Step 'Debian up'

Remote @"
set -e
curl -fsSL $repo/carbonian.gpg | sudo tee /usr/share/keyrings/carbonian-archive-keyring.gpg >/dev/null
printf 'Types: deb\nURIs: $repo\nSuites: carbonian-x86\nComponents: main\nSigned-By: /usr/share/keyrings/carbonian-archive-keyring.gpg\n' | sudo tee /etc/apt/sources.list.d/carbonian.sources >/dev/null
sudo apt-get update -qq
sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends carbonian-desktop wtype grim > /tmp/install.log 2>&1
echo "installed: `$(grep -c '^Setting up' /tmp/install.log) packages; carbonian-shell `$(dpkg-query -W -f='`${Version}' carbonian-shell)"
"@
Step 'carbonian-desktop installed'
& $vb controlvm $vm acpipowerbutton | Out-Null
for ($i = 0; $i -lt 60 -and (State) -notmatch 'poweroff'; $i++) { Start-Sleep 2 }
& $vb startvm $vm --type $(if ($Headless) { 'headless' } else { 'gui' }) | Out-Null
WaitSsh; Start-Sleep 8
Step 'rebooted'
& $vb controlvm $vm screenshotpng "$Out\1-login.png"

Remote @'
pgrep -a carbonian-shell | sed 's/^/login screen: /'
G="env XDG_RUNTIME_DIR=/run/user/$(id -u _greetd) WAYLAND_DISPLAY=wayland-0"
sudo $G wtype obtest; sudo $G wtype -k Return; sudo sh -c "$G wtype \"\$(cat /root/obtest.pass)\""; sudo $G wtype -k Return
sleep 8
echo "session: $(loginctl list-sessions --no-legend | grep obtest | grep -c tty1) on tty1, foot $(pgrep -u obtest -c foot)"
U="env XDG_RUNTIME_DIR=/run/user/$(id -u obtest) WAYLAND_DISPLAY=wayland-0"
sudo -u obtest $U setsid glgears >/tmp/gg.out 2>&1 &
sleep 12
grep -m1 GL_RENDERER /tmp/gg.out; grep FPS /tmp/gg.out | tail -1; grep -i error /tmp/gg.out | head -2
'@
& $vb controlvm $vm screenshotpng "$Out\2-session-glgears.png"
Step "done; screenshots in $Out"
