// uin: a virtual mouse and keyboard for tests.  uin move DX DY | uin chord KEY1 KEY2 (codes)
#include <fcntl.h>
#include <linux/uinput.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
static int fd;
static void emit(int t, int c, int v) { struct input_event e = {0}; e.type = t; e.code = c; e.value = v; write(fd, &e, sizeof e); }
int main(int argc, char **argv) {
	fd = open("/dev/uinput", O_WRONLY | O_NONBLOCK);
	if (fd < 0 || argc < 4) return 1;
	ioctl(fd, UI_SET_EVBIT, EV_KEY); ioctl(fd, UI_SET_EVBIT, EV_REL);
	ioctl(fd, UI_SET_RELBIT, REL_X); ioctl(fd, UI_SET_RELBIT, REL_Y);
	ioctl(fd, UI_SET_KEYBIT, BTN_LEFT);
	for (int k = 1; k < 256; k++) ioctl(fd, UI_SET_KEYBIT, k);
	struct uinput_setup us = {0}; us.id.bustype = BUS_VIRTUAL; strcpy(us.name, "carbonian-uin");
	ioctl(fd, UI_DEV_SETUP, &us); ioctl(fd, UI_DEV_CREATE); sleep(2);
	if (!strcmp(argv[1], "drag")) {   // drag DX DY: the left button held while moving
		int dx = atoi(argv[2]), dy = atoi(argv[3]);
		emit(EV_KEY, BTN_LEFT, 1); emit(EV_SYN, SYN_REPORT, 0); usleep(50000);
		for (int i = 0; i < 20; i++) { emit(EV_REL, REL_X, dx / 20); emit(EV_REL, REL_Y, dy / 20); emit(EV_SYN, SYN_REPORT, 0); usleep(20000); }
		emit(EV_KEY, BTN_LEFT, 0); emit(EV_SYN, SYN_REPORT, 0);
	} else if (!strcmp(argv[1], "move")) {
		int dx = atoi(argv[2]), dy = atoi(argv[3]);
		for (int i = 0; i < 20; i++) { emit(EV_REL, REL_X, dx / 20); emit(EV_REL, REL_Y, dy / 20); emit(EV_SYN, SYN_REPORT, 0); usleep(10000); }
	} else {   // chord K1 K2 [K3]: pressed in order, let go in reverse
		int k[3], n = 0;
		for (int i = 2; i < argc && n < 3; i++) k[n++] = atoi(argv[i]);
		for (int i = 0; i < n; i++) { emit(EV_KEY, k[i], 1); emit(EV_SYN, SYN_REPORT, 0); usleep(50000); }
		for (int i = n - 1; i >= 0; i--) { emit(EV_KEY, k[i], 0); emit(EV_SYN, SYN_REPORT, 0); usleep(30000); }
	}
	usleep(300000); ioctl(fd, UI_DEV_DESTROY); return 0;
}
