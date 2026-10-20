// carbonian-type: type stdin on a virtual keyboard (uinput), US layout, for unattended tests.
// A newline is Enter; "\p" on a line of its own waits 4 s (the greeter checking a password).
#include <fcntl.h>
#include <linux/uinput.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

static int fd;

static void emit(int type, int code, int val) {
	struct input_event e = {0};
	e.type = type; e.code = code; e.value = val;
	write(fd, &e, sizeof e);
}

static void tap(int key, int shift) {
	if (shift) { emit(EV_KEY, KEY_LEFTSHIFT, 1); emit(EV_SYN, SYN_REPORT, 0); }
	emit(EV_KEY, key, 1); emit(EV_SYN, SYN_REPORT, 0);
	emit(EV_KEY, key, 0); emit(EV_SYN, SYN_REPORT, 0);
	if (shift) { emit(EV_KEY, KEY_LEFTSHIFT, 0); emit(EV_SYN, SYN_REPORT, 0); }
	usleep(40000);
}

static const int letters[] = {KEY_A, KEY_B, KEY_C, KEY_D, KEY_E, KEY_F, KEY_G, KEY_H, KEY_I, KEY_J,
	KEY_K, KEY_L, KEY_M, KEY_N, KEY_O, KEY_P, KEY_Q, KEY_R, KEY_S, KEY_T, KEY_U, KEY_V, KEY_W,
	KEY_X, KEY_Y, KEY_Z};
static const char *plain = "1234567890-=[];'`\x5c,./ ";
static const char *shifted = "!@#$%^&*()_+{}:\"~|<>? ";
static const int symkeys[] = {KEY_1, KEY_2, KEY_3, KEY_4, KEY_5, KEY_6, KEY_7, KEY_8, KEY_9, KEY_0,
	KEY_MINUS, KEY_EQUAL, KEY_LEFTBRACE, KEY_RIGHTBRACE, KEY_SEMICOLON, KEY_APOSTROPHE, KEY_GRAVE,
	KEY_BACKSLASH, KEY_COMMA, KEY_DOT, KEY_SLASH, KEY_SPACE};

static int type_char(char c) {
	const char *p;
	if (c >= 'a' && c <= 'z') { tap(letters[c - 'a'], 0); return 0; }
	if (c >= 'A' && c <= 'Z') { tap(letters[c - 'A'], 1); return 0; }
	if ((p = strchr(plain, c)) && c) { tap(symkeys[p - plain], 0); return 0; }
	if ((p = strchr(shifted, c)) && c) { tap(symkeys[p - shifted], 1); return 0; }
	return -1;
}

int main(void) {
	fd = open("/dev/uinput", O_WRONLY | O_NONBLOCK);
	if (fd < 0) { perror("/dev/uinput"); return 1; }
	ioctl(fd, UI_SET_EVBIT, EV_KEY);
	for (int k = 1; k < 128; k++) ioctl(fd, UI_SET_KEYBIT, k);
	struct uinput_setup us = {0};
	us.id.bustype = BUS_VIRTUAL;
	strcpy(us.name, "carbonian-type");
	ioctl(fd, UI_DEV_SETUP, &us);
	ioctl(fd, UI_DEV_CREATE);
	sleep(2);   // the compositor needs a moment to take the new keyboard
	char line[512];
	int bad = 0;
	while (fgets(line, sizeof line, stdin)) {
		size_t n = strcspn(line, "\n");
		line[n] = 0;
		if (!strcmp(line, "\x5cp")) { sleep(4); continue; }
		for (size_t i = 0; i < n; i++) if (type_char(line[i])) bad++;
		tap(KEY_ENTER, 0);
		usleep(600000);
	}
	sleep(1);
	ioctl(fd, UI_DEV_DESTROY);
	close(fd);
	if (bad) fprintf(stderr, "carbonian-type: %d characters not on a US keyboard, skipped\n", bad);
	return 0;
}
