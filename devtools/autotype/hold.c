// hold a key on a virtual keyboard: hold KEYCODE SECONDS (a test tool)
#include <fcntl.h>
#include <linux/uinput.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
static int fd;
static void emit(int t, int c, int v) { struct input_event e = {0}; e.type = t; e.code = c; e.value = v; write(fd, &e, sizeof e); }
int main(int argc, char **argv) {
	int key = argc > 1 ? atoi(argv[1]) : KEY_LEFTMETA;
	double secs = argc > 2 ? atof(argv[2]) : 1.5;
	fd = open("/dev/uinput", O_WRONLY | O_NONBLOCK);
	if (fd < 0) return 1;
	ioctl(fd, UI_SET_EVBIT, EV_KEY);
	for (int k = 1; k < 256; k++) ioctl(fd, UI_SET_KEYBIT, k);
	struct uinput_setup us = {0};
	us.id.bustype = BUS_VIRTUAL;
	strcpy(us.name, "carbonian-hold");
	ioctl(fd, UI_DEV_SETUP, &us);
	ioctl(fd, UI_DEV_CREATE);
	sleep(2);
	emit(EV_KEY, key, 1); emit(EV_SYN, SYN_REPORT, 0);
	usleep((useconds_t)(secs * 1e6));
	emit(EV_KEY, key, 0); emit(EV_SYN, SYN_REPORT, 0);
	usleep(200000);
	ioctl(fd, UI_DEV_DESTROY);
	return 0;
}
