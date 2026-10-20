// upen: a virtual pen for tests. Comes near, draws a short line with pressure, lifts, goes away.
#include <fcntl.h>
#include <linux/uinput.h>
#include <string.h>
#include <unistd.h>
static int fd;
static void emit(int t, int c, int v) { struct input_event e = {0}; e.type = t; e.code = c; e.value = v; write(fd, &e, sizeof e); }
static void syn(void) { emit(EV_SYN, SYN_REPORT, 0); }
static void absinfo(int code, int max) {
	struct uinput_abs_setup a = {0};
	a.code = code; a.absinfo.minimum = 0; a.absinfo.maximum = max; a.absinfo.resolution = 100;
	ioctl(fd, UI_ABS_SETUP, &a);
}
int main(void) {
	fd = open("/dev/uinput", O_WRONLY | O_NONBLOCK);
	if (fd < 0) return 1;
	ioctl(fd, UI_SET_EVBIT, EV_KEY); ioctl(fd, UI_SET_EVBIT, EV_ABS);
	ioctl(fd, UI_SET_KEYBIT, BTN_TOOL_PEN); ioctl(fd, UI_SET_KEYBIT, BTN_TOUCH);
	ioctl(fd, UI_SET_KEYBIT, BTN_STYLUS);
	ioctl(fd, UI_SET_ABSBIT, ABS_X); ioctl(fd, UI_SET_ABSBIT, ABS_Y); ioctl(fd, UI_SET_ABSBIT, ABS_PRESSURE);
	ioctl(fd, UI_SET_PROPBIT, INPUT_PROP_POINTER);
	absinfo(ABS_X, 30000); absinfo(ABS_Y, 20000); absinfo(ABS_PRESSURE, 2047);
	struct uinput_setup us = {0}; us.id.bustype = BUS_USB; us.id.vendor = 0x56a; us.id.product = 0x1234;
	strcpy(us.name, "carbonian-upen Pen");
	ioctl(fd, UI_DEV_SETUP, &us); ioctl(fd, UI_DEV_CREATE); sleep(2);
	emit(EV_KEY, BTN_TOOL_PEN, 1); emit(EV_ABS, ABS_X, 7000); emit(EV_ABS, ABS_Y, 10000); syn(); usleep(100000);
	emit(EV_KEY, BTN_TOUCH, 1); emit(EV_ABS, ABS_PRESSURE, 1200); syn(); usleep(50000);
	for (int i = 0; i < 30; i++) { emit(EV_ABS, ABS_X, 7000 + i * 50); emit(EV_ABS, ABS_PRESSURE, 800 + i * 30); syn(); usleep(15000); }
	emit(EV_KEY, BTN_TOUCH, 0); emit(EV_ABS, ABS_PRESSURE, 0); syn(); usleep(50000);
	emit(EV_KEY, BTN_TOOL_PEN, 0); syn(); usleep(300000);
	ioctl(fd, UI_DEV_DESTROY);
	return 0;
}
