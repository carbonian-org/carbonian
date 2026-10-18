"""Write D:\\VirtualBox VMs\\iso\\carbonian_preseed.cfg from VirtualBox's Debian template.

- Software: standard system utilities + SSH server, always (the template only sets it inside
  its "minimal installation" condition; otherwise Debian's default brings a desktop).
- No popularity-contest (it reports to Debian).
- Brazilian keyboard (ABNT2), as on the Pi.
- The dev VMs' ssh key for user dev, sudo without a password (automation)."""
import pathlib, re

src = pathlib.Path('/mnt/c/Program Files/Oracle/VirtualBox/UnattendedTemplates/debian_preseed.cfg').read_text()
key = pathlib.Path('/srv/x86/ssh/id_ed25519.pub').read_text().strip()
s = src

# drop the template's conditional software block, whatever it holds
s = re.sub(r'@@VBOX_COND_IS_NOT_MINIMAL_INSTALLATION@@.*?@@VBOX_COND_END@@', '', s, flags=re.S)
s = re.sub(r'@@VBOX_COND_IS_MINIMAL_INSTALLATION@@.*?@@VBOX_COND_END@@', '', s, flags=re.S)
s, n = re.subn(r'(?m)^d-i keyboard-configuration/xkb-keymap select .*$',
               'd-i keyboard-configuration/xkb-keymap select br', s)
s += '''
# Carbonian: the base, standard system utilities and the SSH server; nothing graphical
tasksel tasksel/first multiselect standard, ssh-server
d-i pkgsel/include string openssh-server
d-i pkgsel/upgrade select none
popularity-contest popularity-contest/participate boolean false
'''
if n == 0:
    s += 'd-i keyboard-configuration/xkb-keymap select br\n'

cont = ' \\\n && '   # a preseed line continuation
extra = cont.join([
    '',
    'mkdir -p /target/home/dev/.ssh',
    "echo '" + key + "' > /target/home/dev/.ssh/authorized_keys",
    'chmod 700 /target/home/dev/.ssh',
    'chmod 600 /target/home/dev/.ssh/authorized_keys',
    'in-target chown -R dev:dev /home/dev/.ssh',
    "echo 'dev ALL=(ALL) NOPASSWD:ALL' > /target/etc/sudoers.d/dev",
    'chmod 440 /target/etc/sudoers.d/dev',
])
anchor = '--need-target-bash --preseed-late-command'
assert s.count(anchor) == 1
s = s.replace(anchor, anchor + extra)
out = pathlib.Path('/mnt/d/VirtualBox VMs/iso/carbonian_preseed.cfg')
out.write_text(s)
for line in s.splitlines():
    if re.search(r'tasksel|pkgsel|popularity|xkb-keymap|desktop', line):
        print(line)
