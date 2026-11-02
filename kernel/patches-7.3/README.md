# Pi 2 kernel patches rebased for rpi-7.3.y (02/11)

Tried on raspberrypi/linux rpi-7.3.y at 1d8febf28 (7.3.0) with config-v7-carbonian-kms + olddefconfig: it builds
(zImage, modules, the Pi 2 dtbs and overlays); not booted on the Pi yet. Of ../patches/, 0001, 0003 and 0004 apply
as they are; 0002 is here: in 7.3 fbcon_init's quiet test also checks the new fullscreen_logo. olddefconfig: IPV6
m -> y (a tristate made bool), NETFILTER_NETLINK m -> y; the y/m options that go are symbols 7.x removed.
Next (the Linux kernel session's review): the logo through CONFIG_LOGO_LINUX_CLUT224_FILE (7.3) instead of 0001/0003;
see whether fbcon's fullscreen_logo= helps carbonian-splash; the RPi fork follows kernel.org's stable a little behind.
